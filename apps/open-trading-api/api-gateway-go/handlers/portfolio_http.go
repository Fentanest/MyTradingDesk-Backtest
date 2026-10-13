package handlers

// HTTP assembly for Track-P portfolio data.
//
// U2 conclusion: the three GETs live on the no-token page projection and only
// snapshot capture remains operator+challenge protected. Capture and automation
// both use daily_full, whose refresh must start and finish after 16:10 ET;
// fast_balance never runs kt00015. Reusing an operator identity for automation
// or a pre-finality cache for a snapshot is rejected.

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	pricingmodel "github.com/koreainvestment/open-trading-api/api-gateway-go/pricing"
)

const portfolioFinalityWait = 10 * time.Minute

type portfolioCaptureRecord struct {
	Broker      string    `json:"broker"`
	AccountRef  string    `json:"account_ref"`
	Scope       string    `json:"scope"`
	LogicalDate string    `json:"logical_date"`
	AsOf        time.Time `json:"as_of"`
	Idempotent  bool      `json:"idempotent"`
}

type portfolioCaptureResponse struct {
	NewScopes          int                           `json:"new_scopes"`
	ReusedScopes       int                           `json:"reused_scopes"`
	CompleteAccounts   int                           `json:"complete_accounts"`
	UnrecordedAccounts int                           `json:"unrecorded_accounts"`
	Plan               portfoliomodel.EvaluationPlan `json:"plan"`
	Snapshots          []portfolioCaptureRecord      `json:"snapshots"`
	Errors             []portfoliomodel.AccountError `json:"errors"`
	RequestID          string                        `json:"request_id"`
	Deduped            bool                          `json:"deduplicated"`
}

// PortfolioGenerationBundle is the complete in-memory side of one durable
// account-reference generation. A request receives one bundle under a read
// lease; publishing waits for every older request before replacing all fields.
type PortfolioGenerationBundle struct {
	Generation      portfoliomodel.RotationGeneration
	DataRoot        string
	Service         *portfoliomodel.Service
	Snapshots       *portfoliomodel.Store
	Overview        *portfoliomodel.OverviewStore
	Refresh         *portfoliomodel.RefreshCoordinator
	PricingContract *pricingmodel.Contract
	PricingSettings *pricingmodel.Store
	KnownAccounts   map[string]string
	AutomationStore *portfolioAutomationStore
	AuditRoot       string
	Operator        *OperatorControl
}

// PortfolioGenerationHandle is the W-IJ request contract. Callers must invoke
// the release function returned by Acquire after their last store read.
type PortfolioGenerationHandle struct {
	Generation      portfoliomodel.RotationGeneration
	DataRoot        string
	Service         *portfoliomodel.Service
	Snapshots       *portfoliomodel.Store
	Overview        *portfoliomodel.OverviewStore
	Refresh         *portfoliomodel.RefreshCoordinator
	PricingContract *pricingmodel.Contract
	PricingSettings *pricingmodel.Store
	KnownAccounts   map[string]string
	AutomationStore *portfolioAutomationStore
	AuditRoot       string
	Operator        *OperatorControl
}

type PortfolioGeneration struct {
	lease               sync.RWMutex
	mu                  sync.Mutex
	active              *PortfolioGenerationBundle
	candidate           *PortfolioGenerationBundle
	rotation            *portfoliomodel.AccountRefRotation
	rotationRefs        map[string]string
	rotationDraining    bool
	beforeCandidateCopy func()
	afterForwardExport  func()
	deps                *Deps
}

type portfolioRotationMutation struct {
	Surface string          `json:"surface"`
	Payload json.RawMessage `json:"payload"`
}

func NewPortfolioGeneration(deps *Deps, bundle PortfolioGenerationBundle) (*PortfolioGeneration, error) {
	if err := validatePortfolioGenerationBundle(&bundle); err != nil {
		return nil, err
	}
	g := &PortfolioGeneration{active: &bundle, deps: deps}
	g.installLegacyPointers(&bundle)
	return g, nil
}

func validatePortfolioGenerationBundle(bundle *PortfolioGenerationBundle) error {
	if bundle == nil || bundle.Service == nil || bundle.Snapshots == nil || bundle.Overview == nil || bundle.Refresh == nil || bundle.PricingContract == nil || bundle.PricingSettings == nil || bundle.AutomationStore == nil {
		return fmt.Errorf("portfolio generation bundle is incomplete")
	}
	if strings.TrimSpace(bundle.DataRoot) == "" || strings.TrimSpace(bundle.AuditRoot) == "" || strings.TrimSpace(bundle.Generation.ID) == "" || strings.TrimSpace(bundle.Generation.KeySelector) == "" || !strings.HasPrefix(bundle.Generation.KeyFingerprint, "sha256:") || !strings.HasPrefix(bundle.Generation.SourceManifestHash, "sha256:") {
		return fmt.Errorf("portfolio generation identity is invalid")
	}
	return nil
}

func samePortfolioGenerationIdentity(left, right portfoliomodel.RotationGeneration) bool {
	return left.ID == right.ID && left.KeySelector == right.KeySelector && left.KeyFingerprint == right.KeyFingerprint && left.SourceManifestHash == right.SourceManifestHash
}

func cloneKnownAccounts(accounts map[string]string) map[string]string {
	out := make(map[string]string, len(accounts))
	for ref, broker := range accounts {
		out[ref] = broker
	}
	return out
}

func (g *PortfolioGeneration) Acquire(ctx context.Context) (*PortfolioGenerationHandle, func(), error) {
	if g == nil {
		return nil, nil, fmt.Errorf("portfolio generation runtime unavailable")
	}
	select {
	case <-ctx.Done():
		return nil, nil, ctx.Err()
	default:
	}
	g.lease.RLock()
	select {
	case <-ctx.Done():
		g.lease.RUnlock()
		return nil, nil, ctx.Err()
	default:
	}
	g.mu.Lock()
	bundle := g.active
	if err := validatePortfolioGenerationBundle(bundle); err != nil {
		g.mu.Unlock()
		g.lease.RUnlock()
		return nil, nil, err
	}
	knownAccounts := cloneKnownAccounts(bundle.KnownAccounts)
	if cache, ok := bundle.Refresh.Latest(); ok {
		knownAccounts = make(map[string]string, len(cache.Overview.Accounts))
		for _, account := range cache.Overview.Accounts {
			knownAccounts[account.AccountRef] = account.Broker
		}
		bundle.KnownAccounts = cloneKnownAccounts(knownAccounts)
	}
	handle := &PortfolioGenerationHandle{
		Generation: bundle.Generation, DataRoot: bundle.DataRoot, Service: bundle.Service, Snapshots: bundle.Snapshots,
		Overview: bundle.Overview, Refresh: bundle.Refresh, PricingContract: bundle.PricingContract,
		PricingSettings: bundle.PricingSettings, KnownAccounts: knownAccounts,
		AutomationStore: bundle.AutomationStore, AuditRoot: bundle.AuditRoot, Operator: bundle.Operator,
	}
	g.mu.Unlock()
	var once sync.Once
	return handle, func() { once.Do(g.lease.RUnlock) }, nil
}

func (g *PortfolioGeneration) AdmitGeneration(generationID string, fn func() error) error {
	if g == nil || fn == nil {
		return fmt.Errorf("portfolio generation runtime unavailable")
	}
	// The admission mutex is also held by publication. A direct store writer
	// therefore cannot cross the swap, while a request already owning the read
	// lease can call a store writer without attempting a recursive RWMutex lock.
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.active == nil || g.active.Generation.ID != generationID {
		return fmt.Errorf("portfolio generation changed")
	}
	if g.rotation != nil {
		state := g.rotation.State()
		switch state.Phase {
		case portfoliomodel.RotationPrepared, portfoliomodel.RotationCopying:
			return fmt.Errorf("portfolio generation mutation requires authoritative WAL payload")
		case portfoliomodel.RotationCatchingUp, portfoliomodel.RotationReady:
			return fmt.Errorf("portfolio rotation admission is closed")
		case portfoliomodel.RotationPublished, portfoliomodel.RotationRetiring:
			if !samePortfolioGenerationIdentity(g.active.Generation, state.Candidate) {
				return fmt.Errorf("portfolio rotation publication is incomplete")
			}
		}
	}
	return fn()
}

func (g *PortfolioGeneration) CheckGeneration(generationID string) error {
	if g == nil {
		return fmt.Errorf("portfolio generation runtime unavailable")
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.active == nil || g.active.Generation.ID != generationID {
		return fmt.Errorf("portfolio generation changed")
	}
	state := portfoliomodel.RotationState{}
	if g.rotation != nil {
		state = g.rotation.State()
	}
	if state.Phase == portfoliomodel.RotationCatchingUp || state.Phase == portfoliomodel.RotationReady {
		return fmt.Errorf("portfolio rotation admission is closed")
	}
	if (state.Phase == portfoliomodel.RotationPublished || state.Phase == portfoliomodel.RotationRetiring) && !samePortfolioGenerationIdentity(g.active.Generation, state.Candidate) {
		return fmt.Errorf("portfolio rotation publication is incomplete")
	}
	return nil
}

func rotationRefMappings(mappings []portfoliomodel.AccountRefMapping) (map[string]string, error) {
	refs := make(map[string]string, len(mappings))
	for _, mapping := range mappings {
		if mapping.OldRef == "" || mapping.NewRef == "" || refs[mapping.OldRef] != "" {
			return nil, fmt.Errorf("portfolio rotation mapping is invalid")
		}
		refs[mapping.OldRef] = mapping.NewRef
	}
	return refs, nil
}

// PrepareRotation binds the durable rotation before copying the active root.
// It opens Copying while holding the admission mutex, so every successful write
// from the first copied byte onward is WAL-first and replayed into the candidate.
func (g *PortfolioGeneration) PrepareRotation(rotation *portfoliomodel.AccountRefRotation, candidateRoot string, candidateGeneration portfoliomodel.RotationGeneration, mappings []portfoliomodel.AccountRefMapping, newKey []byte) (PortfolioGenerationBundle, error) {
	if g == nil || rotation == nil {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio rotation runtime unavailable")
	}
	refs, err := rotationRefMappings(mappings)
	if err != nil {
		return PortfolioGenerationBundle{}, err
	}
	g.mu.Lock()
	state := rotation.State()
	if g.active == nil || !samePortfolioGenerationIdentity(g.active.Generation, state.Old) || !samePortfolioGenerationIdentity(candidateGeneration, state.Candidate) || (state.Phase != portfoliomodel.RotationPrepared && state.Phase != portfoliomodel.RotationCopying) || (g.rotation != nil && g.rotation != rotation) {
		g.mu.Unlock()
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio rotation bundle identity mismatch")
	}
	g.rotation, g.candidate, g.rotationRefs = rotation, nil, refs
	sourceRoot, auditRoot := g.active.DataRoot, g.active.AuditRoot
	if state.Phase == portfoliomodel.RotationPrepared {
		if err := rotation.Advance(); err != nil {
			g.mu.Unlock()
			return PortfolioGenerationBundle{}, err
		}
	}
	g.mu.Unlock()

	if g.beforeCandidateCopy != nil {
		g.beforeCandidateCopy()
	}
	bundle, err := preparePortfolioGenerationBundleFromRoots(g.deps, sourceRoot, auditRoot, candidateRoot, candidateGeneration, mappings, newKey)
	if err != nil {
		return PortfolioGenerationBundle{}, err
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.rotation != rotation || g.active == nil || !samePortfolioGenerationIdentity(g.active.Generation, state.Old) {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio rotation binding changed during candidate copy")
	}
	g.candidate = &bundle
	if err := rotation.ReplayCandidate(func(ref string, raw json.RawMessage) error {
		return g.applyRotationMutation(g.candidate, ref, raw)
	}); err != nil {
		return PortfolioGenerationBundle{}, err
	}
	g.candidate.Generation = rotation.State().Candidate
	return *g.candidate, nil
}

// BeginRotation restores a copied candidate after restart. Fresh rotations must
// use PrepareRotation so binding always precedes the source copy. CatchingUp,
// Ready and pointer-published recovery restore the manager-side request drain.
func (g *PortfolioGeneration) BeginRotation(rotation *portfoliomodel.AccountRefRotation, candidate PortfolioGenerationBundle, mappings []portfoliomodel.AccountRefMapping) error {
	if g == nil || rotation == nil {
		return fmt.Errorf("portfolio rotation runtime unavailable")
	}
	if err := validatePortfolioGenerationBundle(&candidate); err != nil {
		return err
	}
	state := rotation.State()
	needsDrain := state.Phase == portfoliomodel.RotationCatchingUp || state.Phase == portfoliomodel.RotationReady || state.Phase == portfoliomodel.RotationPublished
	if needsDrain {
		g.lease.Lock()
	}
	unlockDrain := needsDrain
	defer func() {
		if unlockDrain {
			g.lease.Unlock()
		}
	}()
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.active == nil || !samePortfolioGenerationIdentity(g.active.Generation, state.Old) || !samePortfolioGenerationIdentity(candidate.Generation, state.Candidate) || (state.Phase != portfoliomodel.RotationCopying && state.Phase != portfoliomodel.RotationCatchingUp && state.Phase != portfoliomodel.RotationReady && state.Phase != portfoliomodel.RotationPublished) {
		return fmt.Errorf("portfolio rotation bundle identity mismatch")
	}
	refs, err := rotationRefMappings(mappings)
	if err != nil {
		return err
	}
	g.rotation, g.candidate, g.rotationRefs = rotation, &candidate, refs
	g.rotationDraining = needsDrain
	unlockDrain = false
	return nil
}

func (g *PortfolioGeneration) AdmitGenerationMutation(generationID, surface, oldRef string, payload json.RawMessage, fn func() error) error {
	if g == nil || fn == nil || surface == "" || oldRef == "" || !json.Valid(payload) {
		return fmt.Errorf("portfolio generation mutation is invalid")
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.active == nil || g.active.Generation.ID != generationID {
		return fmt.Errorf("portfolio generation changed")
	}
	if g.rotation == nil {
		return fn()
	}
	state := g.rotation.State()
	if state.Phase != portfoliomodel.RotationPrepared && state.Phase != portfoliomodel.RotationCopying {
		if state.Phase == portfoliomodel.RotationPublished || state.Phase == portfoliomodel.RotationRetiring {
			if !samePortfolioGenerationIdentity(g.active.Generation, state.Candidate) {
				return fmt.Errorf("portfolio rotation publication is incomplete")
			}
			return fn()
		}
		return fmt.Errorf("portfolio rotation admission is closed")
	}
	newRef := oldRef
	if mapped := g.rotationRefs[oldRef]; mapped != "" {
		newRef = mapped
	} else if oldRef != "bundle" {
		return fmt.Errorf("portfolio rotation mutation ref is unmapped")
	}
	envelope, err := json.Marshal(portfolioRotationMutation{Surface: surface, Payload: append(json.RawMessage(nil), payload...)})
	if err != nil {
		return err
	}
	if _, err := g.rotation.AppendMutation(oldRef, newRef, envelope, func(string, json.RawMessage) error { return fn() }); err != nil {
		return err
	}
	if g.candidate == nil {
		return nil
	}
	return g.rotation.ReplayCandidate(func(ref string, raw json.RawMessage) error {
		return g.applyRotationMutation(g.candidate, ref, raw)
	})
}

func (g *PortfolioGeneration) applyRotationMutation(bundle *PortfolioGenerationBundle, accountRef string, raw json.RawMessage) error {
	if bundle == nil {
		return fmt.Errorf("portfolio rotation candidate bundle unavailable")
	}
	var mutation portfolioRotationMutation
	if json.Unmarshal(raw, &mutation) != nil || !json.Valid(mutation.Payload) {
		return fmt.Errorf("portfolio rotation WAL payload is invalid")
	}
	switch mutation.Surface {
	case "portfolio.snapshot":
		return bundle.Snapshots.ApplyGenerationMutation(accountRef, mutation.Payload)
	case "portfolio.capture_intent":
		return bundle.Snapshots.ApplyCaptureIntentMutation(accountRef, mutation.Payload)
	case "portfolio.capture_day":
		refs := map[string]string{}
		if bundle == g.candidate {
			refs = g.rotationRefs
		}
		return bundle.Snapshots.ApplyCaptureDayMutation(mutation.Payload, refs)
	case "portfolio.overview":
		var cache portfoliomodel.OverviewCache
		if err := json.Unmarshal(mutation.Payload, &cache); err != nil {
			return err
		}
		if bundle == g.candidate {
			for index := range cache.Overview.Accounts {
				mapped := g.rotationRefs[cache.Overview.Accounts[index].AccountRef]
				if mapped == "" {
					return fmt.Errorf("portfolio overview mutation ref is unmapped")
				}
				cache.Overview.Accounts[index].AccountRef = mapped
			}
		}
		if err := bundle.Overview.WritePinned(cache); err != nil {
			return err
		}
		bundle.Refresh.SeedCachePinned(cache)
		known := make(map[string]string, len(cache.Overview.Accounts))
		for _, account := range cache.Overview.Accounts {
			known[account.AccountRef] = account.Broker
		}
		bundle.KnownAccounts = cloneKnownAccounts(known)
		bundle.PricingSettings.SetKnownAccountsPinned(known)
		return nil
	case "pricing.settings":
		return bundle.PricingSettings.ApplyGenerationMutation(accountRef, mutation.Payload)
	case "portfolio.automation.state":
		var state portfolioAutomationState
		if err := json.Unmarshal(mutation.Payload, &state); err != nil {
			return err
		}
		return bundle.AutomationStore.writeStatePinned(state)
	case "portfolio.automation.ledger":
		return bundle.AutomationStore.applyLedgerMutation(mutation.Payload)
	default:
		return fmt.Errorf("unsupported portfolio rotation mutation surface %q", mutation.Surface)
	}
}

// AdvanceRotation owns the shared request drain. Callers must not advance the
// Copying boundary directly on AccountRefRotation.
func (g *PortfolioGeneration) AdvanceRotation(rotation *portfoliomodel.AccountRefRotation) error {
	if g == nil || rotation == nil {
		return fmt.Errorf("portfolio rotation runtime unavailable")
	}
	g.mu.Lock()
	if g.rotation != rotation {
		g.mu.Unlock()
		return fmt.Errorf("portfolio rotation is not bound to runtime bundle")
	}
	phase := rotation.State().Phase
	g.mu.Unlock()
	if phase == portfoliomodel.RotationCopying {
		g.lease.Lock()
		if err := rotation.Advance(); err != nil {
			g.lease.Unlock()
			return err
		}
		g.mu.Lock()
		g.rotationDraining = true
		g.mu.Unlock()
		return nil
	}
	return rotation.Advance()
}

func (g *PortfolioGeneration) ReplayRotation(rotation *portfoliomodel.AccountRefRotation) error {
	if g == nil || rotation == nil {
		return fmt.Errorf("portfolio rotation runtime unavailable")
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.rotation != rotation || g.active == nil || g.candidate == nil {
		return fmt.Errorf("portfolio rotation is not bound to runtime bundle")
	}
	if err := rotation.ReplayOld(func(ref string, raw json.RawMessage) error { return g.applyRotationMutation(g.active, ref, raw) }); err != nil {
		return err
	}
	return rotation.ReplayCandidate(func(ref string, raw json.RawMessage) error { return g.applyRotationMutation(g.candidate, ref, raw) })
}

// Publish swaps every in-memory consumer under one exclusive request lease.
// Durable pointer publication is performed by PublishRotation below.
func (g *PortfolioGeneration) Publish(bundle PortfolioGenerationBundle) error {
	if err := validatePortfolioGenerationBundle(&bundle); err != nil {
		return err
	}
	g.lease.Lock()
	defer g.lease.Unlock()
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.active != nil && g.active.Generation.ID == bundle.Generation.ID {
		return fmt.Errorf("portfolio generation is already active")
	}
	g.active = &bundle
	g.installLegacyPointers(&bundle)
	return nil
}

// PublishRotation first makes the candidate durable, then changes the runtime
// bundle while new requests remain blocked. It never accepts an old generation.
func (g *PortfolioGeneration) PublishRotation(rotation *portfoliomodel.AccountRefRotation, bundle PortfolioGenerationBundle) error {
	if rotation == nil || bundle.Generation.ID == "" {
		return fmt.Errorf("portfolio rotation publish input is invalid")
	}
	if err := validatePortfolioGenerationBundle(&bundle); err != nil {
		return err
	}
	g.mu.Lock()
	boundAndDrained := g.rotation == rotation && g.rotationDraining
	g.mu.Unlock()
	if !boundAndDrained {
		g.lease.Lock()
	}
	unlockOnError := true
	defer func() {
		if unlockOnError && !boundAndDrained {
			g.lease.Unlock()
		}
	}()
	g.mu.Lock()
	defer g.mu.Unlock()
	state := rotation.State()
	active := g.active
	if (state.Phase != portfoliomodel.RotationReady && state.Phase != portfoliomodel.RotationPublished) || !samePortfolioGenerationIdentity(state.Candidate, bundle.Generation) || active == nil || !samePortfolioGenerationIdentity(state.Old, active.Generation) {
		return fmt.Errorf("portfolio rotation candidate is not ready")
	}
	bundle.Generation = state.Candidate
	if state.Phase == portfoliomodel.RotationReady {
		if err := rotation.Advance(); err != nil {
			return err
		}
	}
	g.active = &bundle
	g.candidate = nil
	g.rotationRefs = nil
	g.rotationDraining = false
	g.installLegacyPointers(&bundle)
	unlockOnError = false
	g.lease.Unlock()
	return nil
}

// PublishForwardCompatibility exports the active root and publishes its pointer
// under one request drain. A writer can finish before the export starts or be
// rejected after the swap, but no acknowledged write can land in between them.
func (g *PortfolioGeneration) PublishForwardCompatibility(rotation *portfoliomodel.AccountRefRotation, candidateRoot string, generation portfoliomodel.RotationGeneration, mappings []portfoliomodel.AccountRefMapping, newKey []byte) (PortfolioGenerationBundle, error) {
	if rotation == nil {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward publication input is invalid")
	}
	g.lease.Lock()
	defer g.lease.Unlock()
	g.mu.Lock()
	defer g.mu.Unlock()
	state := rotation.State()
	if g.active == nil || generation.ID == state.Old.ID {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward generation is not compatible with the active bundle")
	}
	durable, durableErr := rotation.ActiveGeneration()
	pointerIsForward := durableErr == nil && samePortfolioGenerationIdentity(durable, generation) && durable.AppliedLSN == generation.AppliedLSN
	if samePortfolioGenerationIdentity(g.active.Generation, generation) && g.active.Generation.AppliedLSN == generation.AppliedLSN && pointerIsForward {
		if candidateRoot != g.active.DataRoot {
			return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward generation is not compatible with the active bundle")
		}
		err := rotation.PublishForwardCompatibility(generation)
		return *g.active, err
	}
	if candidateRoot == g.active.DataRoot {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward generation is not compatible with the active bundle")
	}
	normalForward := samePortfolioGenerationIdentity(g.active.Generation, state.Candidate) && g.active.Generation.AppliedLSN == state.Candidate.AppliedLSN
	pointerRecovery := pointerIsForward && g.active.Generation.SourceManifestHash == generation.SourceManifestHash && g.active.Generation.AppliedLSN == generation.AppliedLSN
	if !normalForward && !pointerRecovery {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward generation is not compatible with the active bundle")
	}
	bundle, err := preparePortfolioGenerationBundleFromRoots(g.deps, g.active.DataRoot, g.active.AuditRoot, candidateRoot, generation, mappings, newKey)
	if err != nil {
		return PortfolioGenerationBundle{}, err
	}
	if g.afterForwardExport != nil {
		g.afterForwardExport()
	}
	if err := validatePortfolioGenerationBundle(&bundle); err != nil {
		return PortfolioGenerationBundle{}, err
	}
	publishErr := rotation.PublishForwardCompatibility(bundle.Generation)
	durable, durableErr = rotation.ActiveGeneration()
	if durableErr != nil || !samePortfolioGenerationIdentity(durable, bundle.Generation) || durable.AppliedLSN != bundle.Generation.AppliedLSN {
		if publishErr != nil {
			return PortfolioGenerationBundle{}, publishErr
		}
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio forward pointer is unavailable")
	}
	// The pointer is the commit record. Even if state persistence failed, catch
	// the runtime bundle up before allowing requests to resume.
	bundle.Generation = durable
	g.active = &bundle
	g.installLegacyPointers(&bundle)
	return bundle, publishErr
}

func (g *PortfolioGeneration) installLegacyPointers(bundle *PortfolioGenerationBundle) {
	if g == nil || g.deps == nil || bundle == nil {
		return
	}
	g.deps.Portfolio = bundle.Service
	g.deps.PortfolioSnapshots = bundle.Snapshots
	g.deps.PortfolioOverview = bundle.Overview
	g.deps.PortfolioRefresh = bundle.Refresh
	g.deps.PricingContract = bundle.PricingContract
	g.deps.PricingSettings = bundle.PricingSettings
	bundle.Snapshots.BindGenerationAdmission(g, bundle.Generation.ID)
	bundle.Overview.BindGenerationAdmission(g, bundle.Generation.ID)
	bundle.Refresh.BindGenerationAdmission(g, bundle.Generation.ID)
	bundle.PricingSettings.BindGenerationAdmission(g, bundle.Generation.ID)
	bundle.AutomationStore.bindGenerationAdmission(g, bundle.Generation.ID)
}

func acquirePortfolioGeneration(ctx context.Context, deps *Deps) (*PortfolioGenerationHandle, func(), error) {
	if deps == nil {
		return nil, nil, fmt.Errorf("portfolio generation runtime unavailable")
	}
	if deps.PortfolioGeneration != nil {
		return deps.PortfolioGeneration.Acquire(ctx)
	}
	// Tests and narrow legacy constructors may still assemble Deps directly.
	bundle := &PortfolioGenerationHandle{
		DataRoot: deps.DataRoot, Service: deps.Portfolio, Snapshots: deps.PortfolioSnapshots, Overview: deps.PortfolioOverview,
		Refresh: deps.PortfolioRefresh, PricingContract: deps.PricingContract, PricingSettings: deps.PricingSettings,
		AutomationStore: newPortfolioAutomationStore(deps.DataRoot), AuditRoot: deps.DataRoot,
		Operator: deps.Operator,
	}
	return bundle, func() {}, nil
}

func generationID(fingerprint string) string {
	digest := sha256.Sum256([]byte(fingerprint))
	return "generation-" + hex.EncodeToString(digest[:8])
}

func ConfigurePortfolio(deps *Deps, keyFile string) error {
	if deps == nil {
		return fmt.Errorf("portfolio dependencies are nil")
	}
	key, err := readPortfolioHMACKey(keyFile)
	if err != nil {
		return err
	}
	snapshots := portfoliomodel.NewStore(deps.DataRoot)
	overview := portfoliomodel.NewOverviewStore(deps.DataRoot)
	service := portfoliomodel.NewService(newGatewayPortfolioSources(deps), key, nil)
	refresh := portfoliomodel.NewRefreshCoordinator(service, overview, nil)
	contract, err := pricingmodel.LoadFile(pricingContractPath())
	if err != nil {
		return fmt.Errorf("pricing contract unavailable: %w", err)
	}
	settings, err := pricingmodel.NewStore(deps.DataRoot, contract, key, nil)
	if err != nil {
		return fmt.Errorf("pricing settings unavailable: %w", err)
	}
	known := knownAccountsFromRefresh(refresh)
	settings.SetKnownAccounts(known)
	fingerprint := settings.KeyFingerprint()
	bundle := PortfolioGenerationBundle{
		Generation: portfoliomodel.RotationGeneration{ID: generationID(fingerprint), KeySelector: "startup", KeyFingerprint: fingerprint, SourceManifestHash: "sha256:" + strings.Repeat("0", 64)},
		DataRoot:   deps.DataRoot, Service: service, Snapshots: snapshots, Overview: overview, Refresh: refresh,
		PricingContract: contract, PricingSettings: settings, KnownAccounts: known,
		AutomationStore: newPortfolioAutomationStore(deps.DataRoot), AuditRoot: deps.DataRoot,
		Operator: deps.Operator,
	}
	generation, err := NewPortfolioGeneration(deps, bundle)
	if err != nil {
		return err
	}
	deps.PortfolioGeneration = generation
	deps.PortfolioAutomation = NewPortfolioAutomation(deps, nil)
	return nil
}

// PreparePortfolioGenerationBundle builds the nine N14-G store surfaces under
// an isolated candidate root. Identities and keys arrive in memory; this path
// never calls Service.Fetch or reads a key/account file.
func PreparePortfolioGenerationBundle(deps *Deps, candidateRoot string, generation portfoliomodel.RotationGeneration, mappings []portfoliomodel.AccountRefMapping, newKey []byte) (PortfolioGenerationBundle, error) {
	if deps == nil || deps.PricingContract == nil || len(newKey) < 32 {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio generation source bundle is unavailable")
	}
	sourceRoot := deps.DataRoot
	auditRoot := deps.DataRoot
	release := func() {}
	if deps.PortfolioGeneration != nil {
		handle, acquiredRelease, err := deps.PortfolioGeneration.Acquire(context.Background())
		if err != nil {
			return PortfolioGenerationBundle{}, err
		}
		sourceRoot, auditRoot, release = handle.DataRoot, handle.AuditRoot, acquiredRelease
	}
	defer release()
	return preparePortfolioGenerationBundleFromRoots(deps, sourceRoot, auditRoot, candidateRoot, generation, mappings, newKey)
}

func preparePortfolioGenerationBundleFromRoots(deps *Deps, sourceRoot, auditRoot, candidateRoot string, generation portfoliomodel.RotationGeneration, mappings []portfoliomodel.AccountRefMapping, newKey []byte) (PortfolioGenerationBundle, error) {
	if deps == nil || deps.PricingContract == nil || len(newKey) < 32 || strings.TrimSpace(sourceRoot) == "" || strings.TrimSpace(auditRoot) == "" {
		return PortfolioGenerationBundle{}, fmt.Errorf("portfolio generation source bundle is unavailable")
	}
	if _, err := portfoliomodel.PreparePortfolioGeneration(sourceRoot, candidateRoot, mappings, generation); err != nil {
		return PortfolioGenerationBundle{}, err
	}
	pricingMappings := make(map[string]string, len(mappings))
	for _, mapping := range mappings {
		pricingMappings[mapping.OldRef] = mapping.NewRef
	}
	fingerprint := pricingmodel.KeyFingerprint(newKey)
	if fingerprint != generation.KeyFingerprint {
		return PortfolioGenerationBundle{}, fmt.Errorf("candidate key fingerprint does not match generation")
	}
	if err := pricingmodel.PrepareGeneration(sourceRoot, candidateRoot, pricingMappings, generation.ID, generation.KeySelector, fingerprint, time.Now().UTC()); err != nil {
		return PortfolioGenerationBundle{}, err
	}
	if err := prepareAuditGeneration(auditRoot, candidateRoot); err != nil {
		return PortfolioGenerationBundle{}, err
	}
	snapshots := portfoliomodel.NewStore(candidateRoot)
	overview := portfoliomodel.NewOverviewStore(candidateRoot)
	service := portfoliomodel.NewService(newGatewayPortfolioSources(deps), newKey, nil)
	refresh := portfoliomodel.NewRefreshCoordinator(service, overview, nil)
	settings, err := pricingmodel.NewStoreForGeneration(candidateRoot, deps.PricingContract, newKey, generation.ID, generation.KeySelector, nil)
	if err != nil {
		return PortfolioGenerationBundle{}, err
	}
	known := knownAccountsFromRefresh(refresh)
	settings.SetKnownAccounts(known)
	return PortfolioGenerationBundle{
		Generation: generation, DataRoot: candidateRoot, Service: service, Snapshots: snapshots, Overview: overview, Refresh: refresh,
		PricingContract: deps.PricingContract, PricingSettings: settings, KnownAccounts: known,
		AutomationStore: newPortfolioAutomationStore(candidateRoot), AuditRoot: auditRoot, Operator: deps.Operator,
	}, nil
}

func pricingContractPath() string {
	if configured := strings.TrimSpace(os.Getenv("PRICING_CONTRACT_FILE")); configured != "" {
		return configured
	}
	for _, candidate := range []string{"/app/contracts/cost-pricing-defaults.json", "../contracts/cost-pricing-defaults.json", "contracts/cost-pricing-defaults.json"} {
		if _, err := os.Stat(candidate); err == nil {
			return candidate
		}
	}
	return "/app/contracts/cost-pricing-defaults.json"
}

func syncPricingKnownAccounts(deps *Deps) {
	if deps == nil || deps.PricingSettings == nil || deps.PortfolioRefresh == nil {
		return
	}
	cache, ok := deps.PortfolioRefresh.Latest()
	if !ok {
		return
	}
	accounts := make(map[string]string, len(cache.Overview.Accounts))
	for _, account := range cache.Overview.Accounts {
		accounts[account.AccountRef] = account.Broker
	}
	deps.PricingSettings.SetKnownAccounts(accounts)
}

func knownAccountsFromRefresh(refresh *portfoliomodel.RefreshCoordinator) map[string]string {
	accounts := map[string]string{}
	if refresh == nil {
		return accounts
	}
	cache, ok := refresh.Latest()
	if !ok {
		return accounts
	}
	for _, account := range cache.Overview.Accounts {
		accounts[account.AccountRef] = account.Broker
	}
	return accounts
}

func readPortfolioHMACKey(path string) ([]byte, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		return nil, fmt.Errorf("portfolio HMAC key must not be a symlink")
	}
	payload, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	key := []byte(strings.TrimSpace(string(payload)))
	if len(key) < 32 {
		return nil, fmt.Errorf("portfolio HMAC key must contain at least 32 bytes")
	}
	return key, nil
}

func RegisterPortfolio(group fiber.Router, deps *Deps) {
	registerPricingMutations(group, deps)
	group.Post("/snapshots/capture", func(c *fiber.Ctx) error {
		return capturePortfolioSnapshots(c, deps)
	})
}

func portfolioRequest(c *fiber.Ctx) (portfoliomodel.Request, error) {
	// The operator principal is server-authenticated. A caller-controlled
	// X-User-Id must not create extra KIS token-cache identities on this surface.
	request := portfoliomodel.Request{UserID: "portfolio-operator", DateFrom: c.Query("date_from"), DateTo: c.Query("date_to")}
	for _, value := range []string{request.DateFrom, request.DateTo} {
		if strings.TrimSpace(value) == "" {
			continue
		}
		raw := strings.ReplaceAll(strings.TrimSpace(value), "-", "")
		if len(raw) != 8 {
			return portfoliomodel.Request{}, fmt.Errorf("portfolio date must be YYYY-MM-DD")
		}
		if _, err := time.ParseInLocation("20060102", raw, kstZone); err != nil {
			return portfoliomodel.Request{}, fmt.Errorf("invalid portfolio date")
		}
	}
	if request.DateFrom != "" && request.DateTo != "" {
		from := strings.ReplaceAll(request.DateFrom, "-", "")
		to := strings.ReplaceAll(request.DateTo, "-", "")
		if from > to {
			return portfoliomodel.Request{}, fmt.Errorf("date_from must not exceed date_to")
		}
	}
	return request, nil
}

func capturePortfolioSnapshots(c *fiber.Ctx, deps *Deps) error {
	if deps == nil || deps.PortfolioRefresh == nil || deps.PortfolioSnapshots == nil {
		return errJSON(c, fiber.StatusServiceUnavailable, "portfolio snapshot runtime unavailable")
	}
	bundle, release, acquireErr := acquirePortfolioGeneration(c.UserContext(), deps)
	if acquireErr != nil || bundle.Refresh == nil || bundle.Snapshots == nil {
		return errJSON(c, fiber.StatusServiceUnavailable, "portfolio generation is unavailable")
	}
	defer release()
	var body operatorActionBody
	if err := c.BodyParser(&body); err != nil {
		return operatorError(c, fiber.StatusBadRequest, "invalid_portfolio_capture", "validation", "portfolio capture request is invalid", false)
	}
	binding := OperatorBinding{
		OperationClass: "portfolio_snapshot_capture",
		Scope:          OperatorScope{Asset: "portfolio-global"},
		IdempotencyKey: body.IdempotencyKey,
	}
	requestID, replay, ok := authorizeOperatorOperation(c, deps, binding, body.ChallengeID)
	if !ok {
		return nil
	}
	if replay != nil {
		return writeOperatorReplay(c, replay)
	}
	recordFailure := func(resultClass string) error {
		return deps.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass)
	}
	request, err := portfolioRequest(c)
	if err != nil {
		if ledgerErr := recordFailure("validation_failure"); ledgerErr != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
		}
		return operatorErrorWithRequest(c, fiber.StatusBadRequest, "invalid_portfolio_capture", "validation", err.Error(), false, requestID)
	}
	now := time.Now().UTC()
	logicalDate := portfoliomodel.SnapshotLogicalDateAt(now)
	ctx, cancel := context.WithTimeout(c.UserContext(), 25*time.Second)
	defer cancel()
	plan, exchangeRate, err := tossPortfolioEvaluation(ctx, deps, now, logicalDate)
	if err != nil {
		if ledgerErr := recordFailure("upstream_failure"); ledgerErr != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
		}
		return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "portfolio_calendar_unavailable", "upstream", "portfolio close evaluation is unavailable", true, requestID)
	}
	if !plan.Eligible {
		if ledgerErr := recordFailure("close_not_final"); ledgerErr != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
		}
		return c.Status(fiber.StatusConflict).JSON(fiber.Map{"status": "error", "message": "portfolio close is not final", "data": plan, "request_id": requestID})
	}
	cache, err := bundle.Refresh.RefreshPinned(ctx, portfoliomodel.RefreshDailyFull, request)
	if err != nil {
		var cooldown *portfoliomodel.CooldownError
		if !errors.As(err, &cooldown) {
			if ledgerErr := recordFailure("upstream_failure"); ledgerErr != nil {
				return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
			}
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "portfolio_read_unavailable", "upstream", "portfolio read is unavailable", true, requestID)
		}
	}
	finality := plan.Cutoff.Add(portfolioFinalityWait)
	if cache.StartedAt.Before(finality) || cache.CompletedAt.Before(finality) {
		if ledgerErr := recordFailure("upstream_failure"); ledgerErr != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
		}
		return operatorErrorWithRequest(c, fiber.StatusConflict, "portfolio_refresh_pre_finality", "freshness", "portfolio refresh must start and finish after market finality", true, requestID)
	}
	captured, captureErr := bundle.Snapshots.CaptureDay(cache, plan, exchangeRate, bundle.Refresh.RegisteredBrokers(), now)
	if captureErr != nil {
		if e := recordFailure("capture_write_failure"); e != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
		}
		return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "capture_write_failure", "storage", "portfolio capture unavailable", true, requestID)
	}
	response := portfolioCaptureResponse{Plan: plan, Snapshots: []portfolioCaptureRecord{}, Errors: captured.Errors, RequestID: requestID, Deduped: false, NewScopes: captured.NewScopes, ReusedScopes: captured.ReusedScopes, CompleteAccounts: captured.CompleteAccounts, UnrecordedAccounts: captured.UnrecordedAccounts}
	for _, triplet := range captured.Captures {
		for i, stored := range triplet.Snapshots {
			response.Snapshots = append(response.Snapshots, portfolioCaptureRecord{Broker: stored.Broker, AccountRef: stored.AccountRef, Scope: stored.Scope, LogicalDate: stored.LogicalDate, AsOf: stored.AsOf, Idempotent: triplet.Reused[i]})
		}
	}
	resultClass := "success"
	if captured.UnrecordedAccounts > 0 {
		resultClass = "partial"
	}
	if err := deps.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
		return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "portfolio result could not be durably recorded", true, requestID)
	}
	return c.JSON(successEnvelope("PORTFOLIO-SNAPSHOT-CAPTURE", response))
}

func tossPortfolioEvaluation(ctx context.Context, deps *Deps, now time.Time, logicalDate string) (portfoliomodel.EvaluationPlan, portfoliomodel.ExchangeRate, error) {
	if deps.Toss == nil || !deps.Toss.Available("prod") {
		return portfoliomodel.EvaluationPlan{}, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss market calendar and midRate are unavailable")
	}
	queryDate := url.QueryEscape(logicalDate)
	_, krRaw, err := deps.Toss.Call(ctx, "prod", http.MethodGet, "/api/v1/market-calendar/KR?date="+queryDate, nil, false)
	if err != nil {
		return portfoliomodel.EvaluationPlan{}, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss KR market calendar: %w", err)
	}
	_, usRaw, err := deps.Toss.Call(ctx, "prod", http.MethodGet, "/api/v1/market-calendar/US?date="+queryDate, nil, false)
	if err != nil {
		return portfoliomodel.EvaluationPlan{}, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss US market calendar: %w", err)
	}
	krClosed, krVerified := tossPortfolioCalendarClosed("kr", krRaw, logicalDate)
	usClosed, usVerified := tossPortfolioCalendarClosed("us", usRaw, logicalDate)
	if !krVerified || !usVerified {
		return portfoliomodel.EvaluationPlan{}, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss calendar date or session structure unavailable")
	}
	krCloses, _ := tossCalendarCloses("kr", krRaw, now)
	usCloses, _ := tossCalendarCloses("us", usRaw, now)
	krToday, usToday := !krClosed, !usClosed
	plan, err := portfoliomodel.PlanEvaluation(logicalDate, krToday || usToday, krCloses, usCloses)
	if err != nil {
		return portfoliomodel.EvaluationPlan{}, portfoliomodel.ExchangeRate{}, err
	}
	if plan.Reason == "both_markets_closed" {
		plan.Components = []portfoliomodel.Component{{Market: "kr", TradingDate: logicalDate, AsOf: now.UTC(), Status: "closed", Holiday: true}, {Market: "us", TradingDate: logicalDate, AsOf: now.UTC(), Status: "closed", Holiday: true}}
	}
	if !plan.Eligible {
		return plan, portfoliomodel.ExchangeRate{}, nil
	}
	cutoff := plan.Cutoff
	params := url.Values{}
	params.Set("dateTime", cutoff.Format(time.RFC3339))
	params.Set("baseCurrency", "USD")
	params.Set("quoteCurrency", "KRW")
	_, fxRaw, err := deps.Toss.Call(ctx, "prod", http.MethodGet, "/api/v1/exchange-rate?"+params.Encode(), nil, false)
	if err != nil {
		return plan, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss midRate: %w", err)
	}
	result := asMap(fxRaw["result"])
	validFrom, err := time.Parse(time.RFC3339, mapString(result, "validFrom"))
	if err != nil {
		return plan, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss midRate validFrom invalid")
	}
	validUntil, err := time.Parse(time.RFC3339, mapString(result, "validUntil"))
	if err != nil {
		return plan, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss midRate validUntil invalid")
	}
	rate := portfoliomodel.ExchangeRate{
		Source: "toss", Base: mapString(result, "baseCurrency"), Quote: mapString(result, "quoteCurrency"),
		MidRate: portfolioNumber(result["midRate"]), ObservedAt: now.UTC(), ValidFrom: validFrom, ValidUntil: validUntil, Fallback: false,
	}
	if rate.Base != "USD" || rate.Quote != "KRW" || rate.MidRate <= 0 {
		return plan, portfoliomodel.ExchangeRate{}, fmt.Errorf("Toss midRate payload unavailable")
	}
	return plan, rate, nil
}

func tossCalendarCloses(market string, raw map[string]any, now time.Time) ([]portfoliomodel.MarketClose, bool) {
	result := asMap(raw["result"])
	closes := []portfoliomodel.MarketClose{}
	todayTrading := false
	for _, key := range []string{"previousBusinessDay", "today"} {
		day := asMap(result[key])
		if day == nil {
			continue
		}
		var regular map[string]any
		if market == "kr" {
			regular = asMap(asMap(day["integrated"])["regularMarket"])
		} else {
			regular = asMap(day["regularMarket"])
		}
		if regular == nil {
			continue
		}
		closeAt, err := time.Parse(time.RFC3339, mapString(regular, "endTime"))
		if err != nil {
			continue
		}
		if key == "today" {
			todayTrading = true
		}
		closes = append(closes, portfoliomodel.MarketClose{
			Market: market, TradingDate: mapString(day, "date"), ScheduledClose: closeAt,
			AsOf: now.UTC(), Confirmed: !now.Before(closeAt.Add(portfolioFinalityWait)),
		})
	}
	return closes, todayTrading
}

// Official holidayToday examples: KR integrated:null, US all four named session
// keys explicitly null. A missing today/object/key never proves a holiday.
func tossPortfolioCalendarClosed(market string, raw map[string]any, date string) (bool, bool) {
	result, ok := raw["result"].(map[string]any)
	if !ok {
		return false, false
	}
	today, ok := result["today"].(map[string]any)
	if !ok || today["date"] != date {
		return false, false
	}
	if market == "kr" {
		integrated, present := today["integrated"]
		if !present {
			return false, false
		}
		if integrated == nil {
			return true, true
		}
		sessions, ok := integrated.(map[string]any)
		if !ok {
			return false, false
		}
		// An explicit, parseable regular close is enough for the existing active
		// fixture/consumer. A null regular leg needs all session keys to prove shape.
		if regular, ok := sessions["regularMarket"].(map[string]any); ok {
			_, e := time.Parse(time.RFC3339, mapString(regular, "endTime"))
			return false, e == nil
		}
		for _, key := range []string{"preMarket", "regularMarket", "afterMarket"} {
			if _, ok := sessions[key]; !ok {
				return false, false
			}
		}
		return false, false // A null-only integrated object is not documented holiday proof.
	}
	if regular, ok := today["regularMarket"].(map[string]any); ok {
		_, e := time.Parse(time.RFC3339, mapString(regular, "endTime"))
		return false, e == nil
	}
	closed := true
	for _, key := range []string{"dayMarket", "preMarket", "regularMarket", "afterMarket"} {
		v, ok := today[key]
		if !ok {
			return false, false
		}
		if v != nil {
			if _, ok := v.(map[string]any); !ok {
				return false, false
			}
			closed = false
		}
	}
	return closed, true
}
