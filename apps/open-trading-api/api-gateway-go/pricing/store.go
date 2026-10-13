package pricing

// Account overlays are sparse and atomic. Defaults are never copied into the
// writable store: restore means deleting a patch. The account-ref HMAC key is
// pinned by a domain-separated fingerprint at settings/pricing-key-fingerprint.json;
// a mismatch leaves reads available but locks every write. Dual-key lineage
// migration was rejected from N4 because snapshots and TWR need the same move.
// N4-ETF includes its fixed tax gate policy in pricing revisions, independently
// of the HMAC fingerprint. Raw observations are not pricing policy inputs.
// U3/quantity-average semantics also bind revisions; reusing pre-change positive
// projections after policy replacement is rejected.

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	keyFingerprintFilename = "pricing-key-fingerprint.json"
	keyFingerprintDomain   = "mytradingdesk/pricing/account-ref-key/v1"
	taxGatePolicyRevision  = "kr-etf-component-block/v1"
)

var (
	accountRefPattern         = regexp.MustCompile(`^acct_[A-Za-z0-9_-]{24}$`)
	orderedRulePatchPath      = regexp.MustCompile(`^/rules/([0-9]+)/(when/notional_lte|charge/(fixed|notional_rate))$`)
	ErrKeyFingerprintMismatch = errors.New("pricing account key fingerprint mismatch")
)

type GenerationAdmission interface {
	AdmitGeneration(generationID string, fn func() error) error
	AdmitGenerationMutation(generationID, surface, oldRef string, payload json.RawMessage, fn func() error) error
}

type generationMutation struct {
	Action  string            `json:"action"`
	Broker  string            `json:"broker"`
	RowID   string            `json:"row_id,omitempty"`
	Patch   map[string]string `json:"patch,omitempty"`
	Profile *PricingProfile   `json:"pricing_profile,omitempty"`
}

func ValidAccountRef(value string) bool { return accountRefPattern.MatchString(value) }

func ValidRowID(value string) bool { return rowIDPattern.MatchString(value) }

type PricingProfile struct {
	AccountType string `json:"account_type"`
	Source      string `json:"source"`
}

type Override struct {
	RowID string            `json:"row_id"`
	Patch map[string]string `json:"patch"`
}

type Overlay struct {
	SchemaVersion  int             `json:"schema_version"`
	AccountRef     string          `json:"account_ref"`
	Broker         string          `json:"broker"`
	PricingProfile *PricingProfile `json:"pricing_profile,omitempty"`
	Overrides      []Override      `json:"overrides"`
}

type keyFingerprintMetadata struct {
	SchemaVersion int    `json:"schema_version"`
	Domain        string `json:"domain"`
	Fingerprint   string `json:"fingerprint"`
	CreatedAt     string `json:"created_at"`
	GenerationID  string `json:"generation_id,omitempty"`
	KeySelector   string `json:"key_selector,omitempty"`
}

type Store struct {
	root          string
	contract      *Contract
	now           func() time.Time
	fingerprint   string
	generationID  string
	keySelector   string
	writesLocked  bool
	mu            sync.Mutex
	knownAccounts map[string]string
	admission     GenerationAdmission
}

func NewStore(dataRoot string, contract *Contract, accountRefKey []byte, now func() time.Time) (*Store, error) {
	return NewStoreForGeneration(dataRoot, contract, accountRefKey, "", "", now)
}

// NewStoreForGeneration binds the pricing selector metadata to one portfolio
// generation. The selector is an opaque key identifier, never key material.
func NewStoreForGeneration(dataRoot string, contract *Contract, accountRefKey []byte, generationID, keySelector string, now func() time.Time) (*Store, error) {
	if contract == nil {
		return nil, fmt.Errorf("pricing contract is required")
	}
	if len(accountRefKey) < 32 {
		return nil, fmt.Errorf("portfolio account HMAC key is unavailable")
	}
	if now == nil {
		now = time.Now
	}
	store := &Store{
		root: filepath.Join(dataRoot, "settings"), contract: contract, now: now,
		fingerprint: pricingKeyFingerprint(accountRefKey), generationID: strings.TrimSpace(generationID),
		keySelector: strings.TrimSpace(keySelector), knownAccounts: map[string]string{},
	}
	if (store.generationID == "") != (store.keySelector == "") {
		return nil, fmt.Errorf("pricing generation id and key selector must be provided together")
	}
	if err := store.loadOrCreateFingerprint(); err != nil {
		return nil, err
	}
	return store, nil
}

func pricingKeyFingerprint(key []byte) string {
	digest := sha256.New()
	_, _ = digest.Write([]byte(keyFingerprintDomain))
	_, _ = digest.Write([]byte{0})
	_, _ = digest.Write(key)
	return "sha256:" + hex.EncodeToString(digest.Sum(nil))
}

func KeyFingerprint(key []byte) string { return pricingKeyFingerprint(key) }

// KeyFingerprint returns the domain-separated, prefixed selector fingerprint.
func (store *Store) KeyFingerprint() string { return store.fingerprint }

func (store *Store) BindGenerationAdmission(admission GenerationAdmission, generationID string) {
	store.mu.Lock()
	defer store.mu.Unlock()
	store.admission, store.generationID = admission, strings.TrimSpace(generationID)
}

func (store *Store) loadOrCreateFingerprint() error {
	store.mu.Lock()
	defer store.mu.Unlock()
	path := filepath.Join(store.root, keyFingerprintFilename)
	payload, err := os.ReadFile(path)
	if os.IsNotExist(err) {
		metadata := keyFingerprintMetadata{
			SchemaVersion: SchemaVersion, Domain: keyFingerprintDomain, Fingerprint: store.fingerprint,
			CreatedAt: store.now().UTC().Format(time.RFC3339Nano), GenerationID: store.generationID,
			KeySelector: store.keySelector,
		}
		return writeJSONAtomically(filepath.Dir(path), filepath.Base(path), metadata)
	}
	if err != nil {
		return err
	}
	var metadata keyFingerprintMetadata
	decoder := json.NewDecoder(bytes.NewReader(payload))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&metadata); err != nil {
		return fmt.Errorf("pricing key fingerprint metadata: %w", err)
	}
	if !strings.HasPrefix(metadata.Fingerprint, "sha256:") && len(metadata.Fingerprint) == 64 {
		if _, decodeErr := hex.DecodeString(metadata.Fingerprint); decodeErr == nil {
			metadata.Fingerprint = "sha256:" + metadata.Fingerprint
			if metadata.Fingerprint == store.fingerprint {
				if err := writeJSONAtomically(filepath.Dir(path), filepath.Base(path), metadata); err != nil {
					return err
				}
			}
		}
	}
	if metadata.SchemaVersion != SchemaVersion || metadata.Domain != keyFingerprintDomain || !strings.HasPrefix(metadata.Fingerprint, "sha256:") || metadata.CreatedAt == "" {
		return fmt.Errorf("pricing key fingerprint metadata is invalid")
	}
	store.writesLocked = metadata.Fingerprint != store.fingerprint ||
		(store.generationID != "" && (metadata.GenerationID != store.generationID || metadata.KeySelector != store.keySelector))
	return nil
}

func (store *Store) WritesLocked() bool {
	store.mu.Lock()
	defer store.mu.Unlock()
	return store.writesLocked
}

func (store *Store) SetKnownAccounts(accounts map[string]string) {
	if store.admission != nil {
		_ = store.admission.AdmitGeneration(store.generationID, func() error {
			store.SetKnownAccountsPinned(accounts)
			return nil
		})
		return
	}
	store.SetKnownAccountsPinned(accounts)
}

func (store *Store) SetKnownAccountsPinned(accounts map[string]string) {
	store.mu.Lock()
	defer store.mu.Unlock()
	store.knownAccounts = make(map[string]string, len(accounts))
	for accountRef, broker := range accounts {
		if accountRefPattern.MatchString(accountRef) {
			store.knownAccounts[accountRef] = strings.ToLower(strings.TrimSpace(broker))
		}
	}
}

func (store *Store) AccountKnown(accountRef, broker string) bool {
	store.mu.Lock()
	defer store.mu.Unlock()
	return accountRefPattern.MatchString(accountRef) && store.knownAccounts[accountRef] == strings.ToLower(strings.TrimSpace(broker))
}

func (store *Store) Read(accountRef string) (Overlay, []string, error) {
	if !accountRefPattern.MatchString(accountRef) {
		return Overlay{}, nil, fmt.Errorf("invalid opaque account ref")
	}
	store.mu.Lock()
	defer store.mu.Unlock()
	overlay, err := store.readUnlocked(accountRef)
	if err != nil {
		return Overlay{}, nil, err
	}
	valid, warnings := store.validOverrides(overlay)
	overlay.Overrides = valid
	return overlay, warnings, nil
}

func (store *Store) SavePatch(accountRef, broker, rowID string, patch map[string]string) (Overlay, error) {
	if store.admission != nil {
		var overlay Overlay
		// Reject malformed user input before it becomes an authoritative WAL
		// record. The pinned apply repeats validation because known-account state
		// may change while waiting for generation admission.
		if err := store.validateSavePatch(accountRef, broker, rowID, patch); err != nil {
			return Overlay{}, err
		}
		payload, err := json.Marshal(generationMutation{Action: "save_patch", Broker: broker, RowID: rowID, Patch: patch})
		if err != nil {
			return Overlay{}, err
		}
		err = store.admission.AdmitGenerationMutation(store.generationID, "pricing.settings", accountRef, payload, func() error {
			var err error
			overlay, err = store.SavePatchPinned(accountRef, broker, rowID, patch)
			return err
		})
		return overlay, err
	}
	return store.SavePatchPinned(accountRef, broker, rowID, patch)
}

func (store *Store) validateSavePatch(accountRef, broker, rowID string, patch map[string]string) error {
	store.mu.Lock()
	defer store.mu.Unlock()
	if err := store.validateWrite(accountRef, broker); err != nil {
		return err
	}
	return store.validatePatch(broker, rowID, patch)
}

func (store *Store) SavePatchPinned(accountRef, broker, rowID string, patch map[string]string) (Overlay, error) {
	store.mu.Lock()
	defer store.mu.Unlock()
	if err := store.validateWrite(accountRef, broker); err != nil {
		return Overlay{}, err
	}
	if err := store.validatePatch(broker, rowID, patch); err != nil {
		return Overlay{}, err
	}
	overlay, err := store.readUnlocked(accountRef)
	if err != nil {
		return Overlay{}, err
	}
	overlay.SchemaVersion = SchemaVersion
	overlay.AccountRef = accountRef
	overlay.Broker = strings.ToLower(strings.TrimSpace(broker))
	byRow := make(map[string]Override, len(overlay.Overrides)+1)
	for _, existing := range overlay.Overrides {
		byRow[existing.RowID] = existing
	}
	merged := byRow[rowID].Patch
	if merged == nil {
		merged = map[string]string{}
	}
	for path, value := range patch {
		merged[path] = value
	}
	byRow[rowID] = Override{RowID: rowID, Patch: merged}
	overlay.Overrides = sortedOverrides(byRow)
	if err := store.writeUnlocked(overlay); err != nil {
		return Overlay{}, err
	}
	return overlay, nil
}

func (store *Store) RestoreRow(accountRef, broker, rowID string) (Overlay, error) {
	if store.admission != nil {
		var overlay Overlay
		payload, err := json.Marshal(generationMutation{Action: "restore_row", Broker: broker, RowID: rowID})
		if err != nil {
			return Overlay{}, err
		}
		err = store.admission.AdmitGenerationMutation(store.generationID, "pricing.settings", accountRef, payload, func() error {
			var err error
			overlay, err = store.RestoreRowPinned(accountRef, broker, rowID)
			return err
		})
		return overlay, err
	}
	return store.RestoreRowPinned(accountRef, broker, rowID)
}

func (store *Store) RestoreRowPinned(accountRef, broker, rowID string) (Overlay, error) {
	store.mu.Lock()
	defer store.mu.Unlock()
	if err := store.validateWrite(accountRef, broker); err != nil {
		return Overlay{}, err
	}
	if !rowIDPattern.MatchString(rowID) {
		return Overlay{}, fmt.Errorf("invalid row_id")
	}
	overlay, err := store.readUnlocked(accountRef)
	if err != nil {
		return Overlay{}, err
	}
	filtered := overlay.Overrides[:0]
	for _, existing := range overlay.Overrides {
		if existing.RowID != rowID {
			filtered = append(filtered, existing)
		}
	}
	overlay.Overrides = filtered
	if err := store.writeUnlocked(overlay); err != nil {
		return Overlay{}, err
	}
	return overlay, nil
}

func (store *Store) RestoreAll(accountRef, broker string) (Overlay, error) {
	if store.admission != nil {
		var overlay Overlay
		payload, err := json.Marshal(generationMutation{Action: "restore_all", Broker: broker})
		if err != nil {
			return Overlay{}, err
		}
		err = store.admission.AdmitGenerationMutation(store.generationID, "pricing.settings", accountRef, payload, func() error {
			var err error
			overlay, err = store.RestoreAllPinned(accountRef, broker)
			return err
		})
		return overlay, err
	}
	return store.RestoreAllPinned(accountRef, broker)
}

func (store *Store) RestoreAllPinned(accountRef, broker string) (Overlay, error) {
	store.mu.Lock()
	defer store.mu.Unlock()
	if err := store.validateWrite(accountRef, broker); err != nil {
		return Overlay{}, err
	}
	overlay, err := store.readUnlocked(accountRef)
	if err != nil {
		return Overlay{}, err
	}
	overlay.Overrides = []Override{}
	if err := store.writeUnlocked(overlay); err != nil {
		return Overlay{}, err
	}
	return overlay, nil
}

func (store *Store) SaveProfile(accountRef, broker string, profile PricingProfile) (Overlay, error) {
	if store.admission != nil {
		var overlay Overlay
		payload, err := json.Marshal(generationMutation{Action: "save_profile", Broker: broker, Profile: &profile})
		if err != nil {
			return Overlay{}, err
		}
		err = store.admission.AdmitGenerationMutation(store.generationID, "pricing.settings", accountRef, payload, func() error {
			var err error
			overlay, err = store.SaveProfilePinned(accountRef, broker, profile)
			return err
		})
		return overlay, err
	}
	return store.SaveProfilePinned(accountRef, broker, profile)
}

// ApplyGenerationMutation replays one pricing operation using the ref selected
// by the authoritative rotation WAL.
func (store *Store) ApplyGenerationMutation(accountRef string, payload json.RawMessage) error {
	var mutation generationMutation
	if err := json.Unmarshal(payload, &mutation); err != nil {
		return err
	}
	switch mutation.Action {
	case "save_patch":
		_, err := store.SavePatchPinned(accountRef, mutation.Broker, mutation.RowID, mutation.Patch)
		return err
	case "restore_row":
		_, err := store.RestoreRowPinned(accountRef, mutation.Broker, mutation.RowID)
		return err
	case "restore_all":
		_, err := store.RestoreAllPinned(accountRef, mutation.Broker)
		return err
	case "save_profile":
		if mutation.Profile == nil {
			return fmt.Errorf("pricing generation profile is missing")
		}
		_, err := store.SaveProfilePinned(accountRef, mutation.Broker, *mutation.Profile)
		return err
	default:
		return fmt.Errorf("unsupported pricing generation mutation")
	}
}

func (store *Store) SaveProfilePinned(accountRef, broker string, profile PricingProfile) (Overlay, error) {
	store.mu.Lock()
	defer store.mu.Unlock()
	if err := store.validateWrite(accountRef, broker); err != nil {
		return Overlay{}, err
	}
	if profile.Source != "user_asserted" || (profile.AccountType != "bankis_direct" && profile.AccountType != "unknown") {
		return Overlay{}, fmt.Errorf("invalid pricing_profile")
	}
	overlay, err := store.readUnlocked(accountRef)
	if err != nil {
		return Overlay{}, err
	}
	overlay.PricingProfile = &profile
	if err := store.writeUnlocked(overlay); err != nil {
		return Overlay{}, err
	}
	return overlay, nil
}

func (store *Store) Revision(accountRef string) (string, error) {
	overlay, _, err := store.Read(accountRef)
	if err != nil {
		return "", err
	}
	payload, err := canonicalOverlay(overlay)
	if err != nil {
		return "", err
	}
	return pricingPolicyRevision(store.contract.CanonicalJSON(), payload, taxGatePolicyRevision), nil
}

func pricingPolicyRevision(contract, overlay []byte, taxPolicy string) string {
	digest := sha256.New()
	_, _ = digest.Write(contract)
	_, _ = digest.Write([]byte{0})
	_, _ = digest.Write(overlay)
	_, _ = digest.Write([]byte("\x00tax_gate_policy_revision\x00"))
	_, _ = digest.Write([]byte(taxPolicy))
	_, _ = digest.Write([]byte("\x00portfolio_projection_policy\x00n13-single-venue-quantity-average-v1"))
	return hex.EncodeToString(digest.Sum(nil))
}

func (store *Store) ResolvedContract(accountRef string) (*Contract, []string, error) {
	overlay, warnings, err := store.Read(accountRef)
	if err != nil {
		return nil, nil, err
	}
	merged := *store.contract
	merged.Components = append([]ComponentDescriptor(nil), store.contract.Components...)
	merged.MarketCharges = append([]MarketChargeRow(nil), store.contract.MarketCharges...)
	merged.BrokerPricing = append([]BrokerPricingRow(nil), store.contract.BrokerPricing...)
	merged.BrokerCostSource = append([]BrokerCostSourceRow(nil), store.contract.BrokerCostSource...)
	merged.FXPricing = append([]FXPricingRow(nil), store.contract.FXPricing...)
	for _, override := range overlay.Overrides {
		if applyOverride(&merged, override) {
			continue
		}
		warnings = append(warnings, "orphan_override:"+override.RowID)
	}
	if overlay.PricingProfile != nil && overlay.PricingProfile.AccountType == "bankis_direct" && overlay.PricingProfile.Source == "user_asserted" {
		for index := range merged.BrokerPricing {
			row := &merged.BrokerPricing[index]
			if row.Broker == "kis" && row.AccountType == "bankis_direct" && chargeFormPresent(row.ChargeFields) {
				row.Resolution = "user_asserted"
				row.ResolverEligible = true
			}
		}
	}
	return &merged, warnings, nil
}

func chargeFormPresent(fields ChargeFields) bool {
	return fields.NotionalRate != nil || fields.PerShare != nil || fields.Fixed != nil || len(fields.Rules) > 0
}

func (store *Store) validateWrite(accountRef, broker string) error {
	if store.writesLocked {
		return ErrKeyFingerprintMismatch
	}
	if !accountRefPattern.MatchString(accountRef) {
		return fmt.Errorf("invalid opaque account ref")
	}
	normalizedBroker := strings.ToLower(strings.TrimSpace(broker))
	if store.knownAccounts[accountRef] != normalizedBroker {
		return fmt.Errorf("account is not present in the latest successful overview")
	}
	return nil
}

var directPatchPaths = map[string]bool{
	"/notional_rate": true, "/per_share": true, "/cap": true, "/fixed": true,
	"/min": true, "/max": true, "/rounding_increment": true, "/rounding_mode": true,
}

func (store *Store) validatePatch(broker, rowID string, patch map[string]string) error {
	if !rowIDPattern.MatchString(rowID) || len(patch) == 0 {
		return fmt.Errorf("invalid row patch")
	}
	row, ok := store.editableRow(strings.ToLower(strings.TrimSpace(broker)), rowID)
	if !ok {
		return fmt.Errorf("row is not editable for this broker")
	}
	for path, value := range patch {
		if directPatchPaths[path] {
			if path == "/rounding_mode" {
				if value != "down" && value != "up" && value != "half_up" {
					return fmt.Errorf("invalid rounding_mode patch")
				}
				continue
			}
			if _, err := parseNonNegativeDecimal(value); err != nil {
				return fmt.Errorf("invalid decimal patch %s", path)
			}
			continue
		}
		match := orderedRulePatchPath.FindStringSubmatch(path)
		if match == nil {
			return fmt.Errorf("patch path %q is not allowed", path)
		}
		index, _ := strconv.Atoi(match[1])
		if index >= len(row.Rules) || !rulePathExists(row.Rules[index], match[2]) {
			return fmt.Errorf("ordered-rule patch path %q does not exist", path)
		}
		if _, err := parseNonNegativeDecimal(value); err != nil {
			return fmt.Errorf("invalid ordered-rule decimal patch")
		}
	}
	return nil
}

func (store *Store) editableRow(broker, rowID string) (ChargeFields, bool) {
	for _, row := range store.contract.BrokerPricing {
		if row.RowID == rowID && row.Broker == broker {
			return row.ChargeFields, true
		}
	}
	for _, row := range store.contract.FXPricing {
		if row.RowID == rowID && row.Broker == broker {
			return row.ChargeFields, true
		}
	}
	return ChargeFields{}, false
}

func rulePathExists(rule ConditionalRule, suffix string) bool {
	switch suffix {
	case "when/notional_lte":
		return rule.When != nil
	case "charge/fixed":
		return rule.Charge.Fixed != nil
	case "charge/notional_rate":
		return rule.Charge.NotionalRate != nil
	default:
		return false
	}
}

func (store *Store) readUnlocked(accountRef string) (Overlay, error) {
	path := store.overlayPath(accountRef)
	payload, err := os.ReadFile(path)
	if os.IsNotExist(err) {
		return Overlay{SchemaVersion: SchemaVersion, AccountRef: accountRef, Overrides: []Override{}}, nil
	}
	if err != nil {
		return Overlay{}, err
	}
	var overlay Overlay
	decoder := json.NewDecoder(bytes.NewReader(payload))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&overlay); err != nil {
		return Overlay{}, fmt.Errorf("pricing overlay decode: %w", err)
	}
	if overlay.SchemaVersion != SchemaVersion || overlay.AccountRef != accountRef || !accountRefPattern.MatchString(overlay.AccountRef) {
		return Overlay{}, fmt.Errorf("pricing overlay identity/schema mismatch")
	}
	if overlay.Overrides == nil {
		overlay.Overrides = []Override{}
	}
	return overlay, nil
}

func (store *Store) validOverrides(overlay Overlay) ([]Override, []string) {
	valid := []Override{}
	warnings := []string{}
	seen := map[string]struct{}{}
	for _, override := range overlay.Overrides {
		if _, duplicate := seen[override.RowID]; duplicate {
			warnings = append(warnings, "duplicate_override:"+override.RowID)
			continue
		}
		seen[override.RowID] = struct{}{}
		if err := store.validatePatch(overlay.Broker, override.RowID, override.Patch); err != nil {
			warnings = append(warnings, "orphan_override:"+override.RowID)
			continue
		}
		valid = append(valid, override)
	}
	sort.Slice(valid, func(i, j int) bool { return valid[i].RowID < valid[j].RowID })
	return valid, warnings
}

func (store *Store) writeUnlocked(overlay Overlay) error {
	overlay.SchemaVersion = SchemaVersion
	if overlay.Overrides == nil {
		overlay.Overrides = []Override{}
	}
	sort.Slice(overlay.Overrides, func(i, j int) bool { return overlay.Overrides[i].RowID < overlay.Overrides[j].RowID })
	directory := filepath.Dir(store.overlayPath(overlay.AccountRef))
	return writeJSONAtomically(directory, filepath.Base(store.overlayPath(overlay.AccountRef)), overlay)
}

func (store *Store) overlayPath(accountRef string) string {
	return filepath.Join(store.root, "accounts", accountRef, "cost-pricing-overrides.json")
}

func writeJSONAtomically(directory, filename string, value any) error {
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return err
	}
	payload, err := json.MarshalIndent(value, "", "  ")
	if err != nil {
		return err
	}
	payload = append(payload, '\n')
	temporary, err := os.CreateTemp(directory, ".pricing-*.tmp")
	if err != nil {
		return err
	}
	temporaryPath := temporary.Name()
	removeTemporary := true
	defer func() {
		_ = temporary.Close()
		if removeTemporary {
			_ = os.Remove(temporaryPath)
		}
	}()
	if err := temporary.Chmod(0o640); err != nil {
		return err
	}
	if _, err := temporary.Write(payload); err != nil {
		return err
	}
	if err := temporary.Sync(); err != nil {
		return err
	}
	if err := temporary.Close(); err != nil {
		return err
	}
	if err := os.Rename(temporaryPath, filepath.Join(directory, filename)); err != nil {
		return err
	}
	removeTemporary = false
	directoryHandle, err := os.Open(directory)
	if err != nil {
		return err
	}
	defer directoryHandle.Close()
	return directoryHandle.Sync()
}

func sortedOverrides(byRow map[string]Override) []Override {
	rows := make([]Override, 0, len(byRow))
	for _, override := range byRow {
		rows = append(rows, override)
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].RowID < rows[j].RowID })
	return rows
}

func canonicalOverlay(overlay Overlay) ([]byte, error) {
	// AccountRef and Broker select the file but do not change pricing. Hash only
	// effective overlay content so deleting the last patch restores the exact
	// default revision even though the sparse file itself remains.
	effective := struct {
		PricingProfile *PricingProfile `json:"pricing_profile,omitempty"`
		Overrides      []Override      `json:"overrides"`
	}{PricingProfile: overlay.PricingProfile, Overrides: append([]Override(nil), overlay.Overrides...)}
	sort.Slice(effective.Overrides, func(i, j int) bool { return effective.Overrides[i].RowID < effective.Overrides[j].RowID })
	return json.Marshal(effective)
}

func applyOverride(contract *Contract, override Override) bool {
	for index := range contract.BrokerPricing {
		if contract.BrokerPricing[index].RowID == override.RowID {
			applyChargePatch(&contract.BrokerPricing[index].ChargeFields, override.Patch)
			contract.BrokerPricing[index].Resolution = "user_asserted"
			contract.BrokerPricing[index].ResolverEligible = true
			return true
		}
	}
	for index := range contract.FXPricing {
		if contract.FXPricing[index].RowID == override.RowID {
			applyChargePatch(&contract.FXPricing[index].ChargeFields, override.Patch)
			contract.FXPricing[index].Resolution = "user_asserted"
			contract.FXPricing[index].ResolverEligible = true
			return true
		}
	}
	return false
}

func applyChargePatch(fields *ChargeFields, patch map[string]string) {
	for path, value := range patch {
		switch path {
		case "/notional_rate":
			fields.NotionalRate = stringPointer(value)
		case "/per_share":
			fields.PerShare = stringPointer(value)
		case "/cap":
			fields.Cap = stringPointer(value)
		case "/fixed":
			fields.Fixed = stringPointer(value)
		case "/min":
			fields.Min = stringPointer(value)
		case "/max":
			fields.Max = stringPointer(value)
		case "/rounding_increment":
			fields.RoundingIncrement = value
		case "/rounding_mode":
			fields.RoundingMode = value
		default:
			match := orderedRulePatchPath.FindStringSubmatch(path)
			if match == nil {
				continue
			}
			index, _ := strconv.Atoi(match[1])
			if index >= len(fields.Rules) {
				continue
			}
			switch match[2] {
			case "when/notional_lte":
				fields.Rules[index].When.NotionalLTE = value
			case "charge/fixed":
				fields.Rules[index].Charge.Fixed = stringPointer(value)
			case "charge/notional_rate":
				fields.Rules[index].Charge.NotionalRate = stringPointer(value)
			}
		}
	}
}

func stringPointer(value string) *string { return &value }

// PrepareGeneration rewrites only account-ref selectors in sparse overrides
// and creates generation-bound fingerprint metadata in an isolated root.
// Effective pricing content remains byte-semantically identical.
func PrepareGeneration(sourceRoot, candidateRoot string, mappings map[string]string, generationID, keySelector, fingerprint string, createdAt time.Time) error {
	sourceRoot, candidateRoot = filepath.Clean(sourceRoot), filepath.Clean(candidateRoot)
	if sourceRoot == "." || candidateRoot == "." || sourceRoot == candidateRoot || strings.TrimSpace(generationID) == "" || strings.TrimSpace(keySelector) == "" || !strings.HasPrefix(fingerprint, "sha256:") {
		return fmt.Errorf("invalid pricing generation input")
	}
	seen := map[string]bool{}
	for oldRef, newRef := range mappings {
		if !accountRefPattern.MatchString(oldRef) || !accountRefPattern.MatchString(newRef) || seen[newRef] {
			return fmt.Errorf("invalid pricing generation mapping")
		}
		seen[newRef] = true
	}
	accountsRoot := filepath.Join(sourceRoot, "settings", "accounts")
	if _, err := os.Stat(accountsRoot); err == nil {
		err = filepath.WalkDir(accountsRoot, func(path string, entry os.DirEntry, walkErr error) error {
			if walkErr != nil {
				return walkErr
			}
			if path == accountsRoot || entry.IsDir() {
				return nil
			}
			info, err := entry.Info()
			if err != nil {
				return err
			}
			if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 || entry.Name() != "cost-pricing-overrides.json" {
				return fmt.Errorf("unsupported pricing generation file: %s", path)
			}
			relative, err := filepath.Rel(accountsRoot, path)
			if err != nil {
				return err
			}
			parts := strings.Split(filepath.ToSlash(relative), "/")
			if len(parts) != 2 || !accountRefPattern.MatchString(parts[0]) {
				return fmt.Errorf("invalid pricing override path")
			}
			newRef, ok := mappings[parts[0]]
			if !ok {
				return fmt.Errorf("pricing override ref missing from source manifest")
			}
			raw, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			var overlay Overlay
			decoder := json.NewDecoder(bytes.NewReader(raw))
			decoder.DisallowUnknownFields()
			if decoder.Decode(&overlay) != nil || overlay.SchemaVersion != SchemaVersion || overlay.AccountRef != parts[0] {
				return fmt.Errorf("pricing overlay identity/schema mismatch")
			}
			overlay.AccountRef = newRef
			destination := filepath.Join(candidateRoot, "settings", "accounts", newRef, "cost-pricing-overrides.json")
			if existing, err := os.ReadFile(destination); err == nil {
				var other Overlay
				if json.Unmarshal(existing, &other) != nil {
					return fmt.Errorf("invalid candidate pricing override")
				}
				left, _ := canonicalOverlay(overlay)
				right, _ := canonicalOverlay(other)
				if !bytes.Equal(left, right) || other.Broker != overlay.Broker {
					return fmt.Errorf("conflicting pricing override alias")
				}
				return nil
			} else if !errors.Is(err, os.ErrNotExist) {
				return err
			}
			return writeJSONAtomically(filepath.Dir(destination), filepath.Base(destination), overlay)
		})
		if err != nil {
			return err
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	metadata := keyFingerprintMetadata{
		SchemaVersion: SchemaVersion, Domain: keyFingerprintDomain, Fingerprint: fingerprint,
		CreatedAt: createdAt.UTC().Format(time.RFC3339Nano), GenerationID: generationID, KeySelector: keySelector,
	}
	return writeJSONAtomically(filepath.Join(candidateRoot, "settings"), keyFingerprintFilename, metadata)
}
