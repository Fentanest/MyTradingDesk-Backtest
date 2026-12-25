package handlers

// N1 D-1 double-prime: the N2 declaration owns window codes, not order-entry
// activity. Dual readers ship before writers. A hash mismatch or absent NXT
// cutover is unavailable; falling back to ordinary hours/KRX was rejected.
import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
)

var MARKET_LEDGER_READ_VERSIONS = []int{1, 2, 3}
var PROVIDER_CACHE_READ_VERSIONS = []int{1, 2}

const MARKET_LEDGER_WRITE_VERSION = 3 // Rust owns the writer.
const PROVIDER_CACHE_WRITE_VERSION = 2
const maxMarketLedgerBytes = 53149560

func calendarVersion(versions []int, v int) bool {
	for _, allowed := range versions {
		if v == allowed {
			return true
		}
	}
	return false
}
func calendarHash(raw []byte) string { return hashutil.SHA256Hex(raw) }

type boundaryWindow struct {
	WindowCode string `json:"window_code"`
	Start      string `json:"start"`
	End        string `json:"end"`
}
type boundaryOverrides struct {
	SuppressedWindows []string         `json:"suppressed_windows,omitempty"`
	Timezone          string           `json:"timezone"`
	Windows           []boundaryWindow `json:"windows"`
	ContractSHA256    string           `json:"candle_slot_contract_sha256"`
	ProofID           string           `json:"boundary_proof_id"`
}
type slotWindow struct {
	Code            string `json:"code"`
	StartBoundary   string `json:"start_boundary"`
	EndBoundary     string `json:"end_boundary"`
	Emission        string `json:"emission"`
	Boundary        string `json:"boundary"`
	SourceWindowRef string `json:"source_window_ref"`
	MergeTarget     string `json:"merge_target"`
	AuctionBucket   string `json:"auction_print_bucket"`
	DayOffset       int    `json:"day_offset"`
}
type slotContract struct {
	Version                    int `json:"version"`
	BoundaryProofCompatibility struct {
		WriteSHA256 string   `json:"write_sha256"`
		ReadSHA256  []string `json:"read_sha256"`
	} `json:"boundary_proof_compatibility"`
	Sources map[string]struct {
		File   string `json:"file"`
		SHA256 string `json:"sha256"`
	} `json:"sources"`
	Windows               map[string][]slotWindow `json:"candle_slot_windows"`
	hash                  string
	domesticEffectiveFrom string
	legacyKRXWindows      []slotWindow
}
type slotSource struct {
	Boundaries map[string]int `json:"boundaries"`
	Official   map[string][]struct {
		Code     string `json:"code"`
		Activity string `json:"activity"`
		End      string `json:"end_boundary"`
	} `json:"official_windows"`
	Windows []struct {
		Start int `json:"start_min"`
		End   int `json:"end_min"`
	} `json:"windows"`
	EffectiveSelector struct {
		Rules []struct {
			EffectiveFrom string `json:"effective_from"`
		} `json:"rules"`
		LegacyOverrides struct {
			KRXWindow struct {
				Code string `json:"code"`
			} `json:"krx_window"`
		} `json:"legacy_overrides"`
	} `json:"effective_selector"`
}

func slotContractDir() string {
	if dir := os.Getenv("CANDLE_SLOT_CONTRACT_DIR"); dir != "" {
		return dir
	}
	for _, dir := range []string{"/app/contracts", "../contracts", "../../contracts"} {
		if _, e := os.Stat(filepath.Join(dir, "candle-slot-contract.json")); e == nil {
			return dir
		}
	}
	return "/app/contracts"
}
func loadSlotContract() (slotContract, error) { return readSlotContract(slotContractDir()) }

type slotContractDep struct {
	path string
	size int64
	mod  int64
}

type slotContractCacheEntry struct {
	deps     []slotContractDep
	contract slotContract
}

var (
	slotContractCacheMu sync.Mutex
	slotContractCache   = map[string]slotContractCacheEntry{}
)

func slotContractDepFor(path string) (slotContractDep, bool) {
	info, e := os.Stat(path)
	if e != nil {
		return slotContractDep{}, false
	}
	return slotContractDep{path: path, size: info.Size(), mod: info.ModTime().UnixNano()}, true
}

func cloneSlotContract(c slotContract) slotContract {
	out := c
	out.BoundaryProofCompatibility.ReadSHA256 = append([]string(nil), c.BoundaryProofCompatibility.ReadSHA256...)
	out.Windows = make(map[string][]slotWindow, len(c.Windows))
	for k, v := range c.Windows {
		out.Windows[k] = append([]slotWindow(nil), v...)
	}
	out.Sources = make(map[string]struct {
		File   string `json:"file"`
		SHA256 string `json:"sha256"`
	}, len(c.Sources))
	for k, v := range c.Sources {
		out.Sources[k] = v
	}
	out.legacyKRXWindows = append([]slotWindow(nil), c.legacyKRXWindows...)
	return out
}

// readSlotContract caches successful parses keyed by the contract file and its
// source files (path, size, mtime), so /health/ready stops re-reading and
// re-hashing them on every call while any file change is an immediate miss.
func readSlotContract(dir string) (slotContract, error) {
	key := filepath.Clean(dir)
	slotContractCacheMu.Lock()
	if entry, ok := slotContractCache[key]; ok {
		fresh := true
		for _, dep := range entry.deps {
			if now, ok := slotContractDepFor(dep.path); !ok || now != dep {
				fresh = false
				break
			}
		}
		if fresh {
			c := cloneSlotContract(entry.contract)
			slotContractCacheMu.Unlock()
			return c, nil
		}
	}
	slotContractCacheMu.Unlock()

	var deps []slotContractDep
	if dep, ok := slotContractDepFor(filepath.Join(dir, "candle-slot-contract.json")); ok {
		deps = append(deps, dep)
	}
	c, err := readSlotContractUncached(dir)
	if err != nil {
		return c, err
	}
	for _, source := range c.Sources {
		dep, ok := slotContractDepFor(filepath.Join(dir, source.File))
		if !ok {
			return c, nil
		}
		deps = append(deps, dep)
	}
	slotContractCacheMu.Lock()
	slotContractCache[key] = slotContractCacheEntry{deps: deps, contract: cloneSlotContract(c)}
	slotContractCacheMu.Unlock()
	return c, nil
}

func readSlotContractUncached(dir string) (slotContract, error) {
	var c slotContract
	raw, e := os.ReadFile(filepath.Join(dir, "candle-slot-contract.json"))
	if e != nil {
		return c, e
	}
	if e = json.Unmarshal(raw, &c); e != nil {
		return c, e
	}
	c.hash = calendarHash(raw)
	if c.Version != 1 {
		return c, fmt.Errorf("unsupported slot contract")
	}
	compatible := map[string]bool{c.hash: true}
	for _, revision := range c.BoundaryProofCompatibility.ReadSHA256 {
		if len(revision) != 64 {
			return c, fmt.Errorf("invalid boundary proof compatibility")
		}
		for _, digit := range revision {
			if !strings.ContainsRune("0123456789abcdefABCDEF", digit) {
				return c, fmt.Errorf("invalid boundary proof compatibility")
			}
		}
		compatible[revision] = true
	}
	writeRevision := c.BoundaryProofCompatibility.WriteSHA256
	if len(writeRevision) != 64 || !compatible[writeRevision] {
		return c, fmt.Errorf("invalid boundary proof compatibility")
	}
	for _, digit := range writeRevision {
		if !strings.ContainsRune("0123456789abcdefABCDEF", digit) {
			return c, fmt.Errorf("invalid boundary proof compatibility")
		}
	}
	c.BoundaryProofCompatibility.ReadSHA256 = c.BoundaryProofCompatibility.ReadSHA256[:0]
	for revision := range compatible {
		c.BoundaryProofCompatibility.ReadSHA256 = append(c.BoundaryProofCompatibility.ReadSHA256, revision)
	}
	sort.Strings(c.BoundaryProofCompatibility.ReadSHA256)
	sources := map[string]slotSource{}
	for key, source := range c.Sources {
		if filepath.Base(source.File) != source.File {
			return c, fmt.Errorf("invalid source path")
		}
		raw, e := os.ReadFile(filepath.Join(dir, source.File))
		if e != nil {
			return c, e
		}
		if calendarHash(raw) != source.SHA256 {
			return c, fmt.Errorf("contract_mismatch")
		}
		var s slotSource
		if e = json.Unmarshal(raw, &s); e != nil {
			return c, e
		}
		sources[key] = s
	}
	if len(c.Windows) != 3 || c.Windows["krx"] == nil || c.Windows["nxt"] == nil || c.Windows["us"] == nil {
		return c, fmt.Errorf("missing slot axis")
	}
	domestic := sources["kr"]
	if len(domestic.EffectiveSelector.Rules) != 1 {
		return c, fmt.Errorf("unsupported domestic effective rules")
	}
	c.domesticEffectiveFrom = strings.ReplaceAll(domestic.EffectiveSelector.Rules[0].EffectiveFrom, "-", "")
	if len(c.domesticEffectiveFrom) != 8 {
		return c, fmt.Errorf("invalid domestic effective date")
	}
	if _, e := time.Parse("20060102", c.domesticEffectiveFrom); e != nil {
		return c, fmt.Errorf("invalid domestic effective date")
	}
	legacyCode := domestic.EffectiveSelector.LegacyOverrides.KRXWindow.Code
	if legacyCode == "" {
		return c, fmt.Errorf("missing legacy KRX window code")
	}
	c.legacyKRXWindows = append([]slotWindow(nil), c.Windows["krx"]...)
	foundCurrentAftermarket := false
	for i := range c.legacyKRXWindows {
		if c.legacyKRXWindows[i].Code == "krx_aftermarket" {
			c.legacyKRXWindows[i].Code = legacyCode
			foundCurrentAftermarket = true
		}
	}
	if !foundCurrentAftermarket {
		return c, fmt.Errorf("missing current KRX aftermarket window")
	}
	for axis, windows := range c.Windows {
		source := sources["kr"]
		if axis == "us" {
			source = sources["us"]
		}
		boundary := func(w slotWindow, name string) (int, error) {
			if axis != "us" {
				n, ok := source.Boundaries[name]
				if !ok {
					return 0, fmt.Errorf("unknown boundary")
				}
				return n, nil
			}
			p := strings.Split(name, ":")
			if len(p) != 3 || p[0] != "window" {
				return 0, fmt.Errorf("US boundary ref")
			}
			i, e := strconv.Atoi(p[1])
			if e != nil || i < 0 || i >= len(source.Windows) {
				return 0, fmt.Errorf("US boundary index")
			}
			n := source.Windows[i].Start
			if p[2] == "end" {
				n = source.Windows[i].End
			} else if p[2] != "start" {
				return 0, fmt.Errorf("US boundary edge")
			}
			return n*60 + w.DayOffset*86400, nil
		}
		codes := map[string]bool{}
		merged := map[string]bool{}
		intervals := map[string][2]int{}
		for _, w := range windows {
			if codes[w.Code] || w.Code == "" {
				return c, fmt.Errorf("duplicate window code")
			}
			codes[w.Code] = true
			start, e := boundary(w, w.StartBoundary)
			if e != nil {
				return c, e
			}
			end, e := boundary(w, w.EndBoundary)
			if e != nil {
				return c, e
			}
			if start >= end {
				return c, fmt.Errorf("invalid interval")
			}
			switch w.Emission {
			case "Continuous", "None":
			case "SinglePrintAtBoundary":
				point, e := boundary(w, w.Boundary)
				if e != nil {
					return c, e
				}
				found := false
				for _, a := range source.Official[axis] {
					if a.Code == w.SourceWindowRef && a.Activity == "order_entry_and_single_price_auction" && a.End == w.Boundary {
						found = true
					}
				}
				if !found {
					return c, fmt.Errorf("invalid auction source")
				}
				if w.MergeTarget != "" {
					found = false
					for _, t := range windows {
						if t.Code == w.MergeTarget && t.Emission == "Continuous" && t.StartBoundary == w.Boundary {
							found = true
						}
					}
					if !found {
						return c, fmt.Errorf("invalid merge target")
					}
					merged[w.Code] = true
				} else {
					bucket, e := boundaryClock(w.AuctionBucket)
					if e != nil || bucket != point {
						return c, fmt.Errorf("auction bucket mismatch")
					}
				}
				start = point
				end = point + 1
			default:
				return c, fmt.Errorf("unknown emission")
			}
			intervals[w.Code] = [2]int{start, end}
		}
		for _, step := range []int{60, 180, 300, 900, 1800} {
			labels := map[int]bool{}
			floor := func(n int) int {
				if n < 0 {
					return (n - step + 1) / step
				}
				return n / step
			}
			for _, w := range windows {
				if w.Emission == "None" || merged[w.Code] {
					continue
				}
				v := intervals[w.Code]
				for label := floor(v[0]); label <= floor(v[1]-1); label++ {
					if labels[label] {
						return c, fmt.Errorf("duplicate generated slot %s/%d/%d", axis, step, label)
					}
					labels[label] = true
				}
			}
		}
	}
	return c, nil
}
func boundaryClock(s string) (int, error) {
	if len(s) != 8 || s[2] != ':' || s[5] != ':' {
		return 0, fmt.Errorf("HH:MM:SS required")
	}
	for i, b := range []byte(s) {
		if i != 2 && i != 5 && (b < '0' || b > '9') {
			return 0, fmt.Errorf("clock digit")
		}
	}
	h, _ := strconv.Atoi(s[:2])
	m, _ := strconv.Atoi(s[3:5])
	sec, _ := strconv.Atoi(s[6:])
	if h > 24 || m > 59 || sec > 59 || h == 24 && (m != 0 || sec != 0) {
		return 0, fmt.Errorf("invalid clock")
	}
	return h*3600 + m*60 + sec, nil
}
func boundaryProofID(market, venue, date string, b *boundaryOverrides, refs, hashes []string) string {
	windows := append([]boundaryWindow(nil), b.Windows...)
	sort.Slice(windows, func(i, j int) bool {
		a, z := windows[i], windows[j]
		if a.WindowCode != z.WindowCode {
			return a.WindowCode < z.WindowCode
		}
		if a.Start != z.Start {
			return a.Start < z.Start
		}
		return a.End < z.End
	})
	var encoded strings.Builder
	for _, w := range windows {
		fmt.Fprintf(&encoded, "%s:%s-%s;", w.WindowCode, w.Start, w.End)
	}
	pairs := [][2]string{}
	for i, r := range refs {
		if i >= len(hashes) {
			return ""
		}
		pairs = append(pairs, [2]string{r, hashes[i]})
	}
	sort.Slice(pairs, func(i, j int) bool {
		if pairs[i][0] != pairs[j][0] {
			return pairs[i][0] < pairs[j][0]
		}
		return pairs[i][1] < pairs[j][1]
	})
	var proof strings.Builder
	for _, p := range pairs {
		fmt.Fprintf(&proof, "%s=%s;", p[0], p[1])
	}
	version, windowText := "1", encoded.String()
	if len(b.SuppressedWindows) > 0 {
		suppressed := append([]string(nil), b.SuppressedWindows...)
		sort.Strings(suppressed)
		version = "2"
		windowText += "|suppressed:" + strings.Join(suppressed, ",")
	}
	return calendarHash([]byte(strings.Join([]string{"boundary-proof", version, market, venue, date, b.Timezone, b.ContractSHA256, windowText, proof.String()}, "\x00")))
}
func (c slotContract) validate(e marketCalendarLedgerEntry) error {
	b := e.BoundaryOverrides
	if b == nil {
		return nil
	}
	if e.State != calendarConfirmedOpen && e.State != calendarRuleOpen || !(e.Market == "kr" && (e.Venue == "krx" || e.Venue == "nxt") || e.Market == "us" && e.Venue == "regular") {
		return fmt.Errorf("invalid boundary axis/state")
	}
	compatible := b.ContractSHA256 == c.hash
	for _, revision := range c.BoundaryProofCompatibility.ReadSHA256 {
		compatible = compatible || b.ContractSHA256 == revision
	}
	if !compatible {
		return fmt.Errorf("contract_mismatch")
	}
	axis := e.Venue
	zone := "Asia/Seoul"
	if e.Market == "us" && e.Venue == "regular" {
		axis = "us"
		zone = "America/New_York"
	}
	allowed := c.Windows[axis]
	compactDate := strings.ReplaceAll(e.Date, "-", "")
	if axis == "krx" && compactDate < c.domesticEffectiveFrom {
		allowed = c.legacyKRXWindows
	}
	if b.Timezone != zone || len(b.Windows) == 0 || len(b.Windows) > len(allowed) {
		return fmt.Errorf("invalid boundary timezone/windows")
	}
	suppressed := map[string]bool{}
	for _, code := range b.SuppressedWindows {
		valid := false
		for _, a := range allowed {
			if a.Code == code && a.Emission == "None" {
				valid = true
			}
		}
		if !valid || suppressed[code] {
			return fmt.Errorf("invalid suppressed order window")
		}
		suppressed[code] = true
	}
	previous := -1
	seen := map[string]bool{}
	for _, w := range b.Windows {
		valid := false
		for _, a := range allowed {
			if a.Code == w.WindowCode && a.Emission != "None" {
				valid = true
			}
		}
		start, e := boundaryClock(w.Start)
		if e != nil {
			return e
		}
		end, e := boundaryClock(w.End)
		if e != nil {
			return e
		}
		if suppressed[w.WindowCode] || !valid || seen[w.WindowCode] || start >= end || start < previous {
			return fmt.Errorf("overlapping/unsorted/invalid boundary windows")
		}
		seen[w.WindowCode] = true
		previous = end
	}
	if len(e.Proof.SourceRefs) == 0 || len(e.Proof.SourceRefs) != len(e.Proof.SourceRowHashes) {
		return fmt.Errorf("missing boundary sources")
	}
	for i, r := range e.Proof.SourceRefs {
		if r == "" || len(e.Proof.SourceRowHashes[i]) != 64 {
			return fmt.Errorf("missing boundary source hash")
		}
	}
	if boundaryProofID(e.Market, e.Venue, e.Date, b, e.Proof.SourceRefs, e.Proof.SourceRowHashes) != b.ProofID {
		return fmt.Errorf("boundary_proof_mismatch")
	}
	return nil
}

type nxtCutover struct {
	Watermark       string   `json:"watermark"`
	VerifiedAt      string   `json:"verified_at"`
	WalkIDs         []string `json:"walk_ids"`
	SchemaVersion   int      `json:"schema_version"`
	ContractSHA256  string   `json:"candle_slot_contract_sha256"`
	ReaderRevisions struct {
		Rust string `json:"rust"`
		Go   string `json:"go"`
	} `json:"reader_revisions"`
}

func readNxtCutover(root string) (*nxtCutover, error) {
	raw, e := os.ReadFile(filepath.Join(root, "nxt-cutover.json"))
	if e != nil {
		return nil, e
	}
	var c nxtCutover
	if e = json.Unmarshal(raw, &c); e != nil {
		return nil, e
	}
	rev := os.Getenv("IMAGE_REVISION")
	contract, contractErr := loadSlotContract()
	if _, e = time.Parse("20060102", c.Watermark); e != nil || c.Watermark < "20250304" || rev == "" || rev == "unversioned" || c.SchemaVersion != 3 || contractErr != nil || len(c.ContractSHA256) != 64 || c.ContractSHA256 != contract.hash || c.ReaderRevisions.Rust != rev || c.ReaderRevisions.Go != rev || len(c.WalkIDs) == 0 || c.VerifiedAt == "" {
		return nil, fmt.Errorf("nxt_calendar_unready")
	}
	return &c, nil
}

// Health readiness reuses one validated calendar generation per data root.
// Building a fresh service here replayed the whole calendar on every probe.
var readinessCalendarServices sync.Map

// Official readiness caches the parsed projection only. Status decisions that
// depend on now are rendered on every call from that parsed input.
type officialReadinessFacts struct {
	calendar      *officialCalendar
	status        string
	generation    any
	coverage      officialObject
	reviewPending any
	reader        string
	deprecated    bool
	err           string
}

func (f *officialReadinessFacts) render(now time.Time) officialObject {
	if f.err != "" {
		return officialObject{"reader": f.reader, "deprecated": f.deprecated, "status": "input_unavailable", "reason": f.err}
	}
	today := now.In(kstZone).Format("20060102")
	return officialObject{"reader": f.reader, "deprecated": f.deprecated, "status": f.status,
		"generation_sha256": f.generation, "coverage": f.coverage, "review_pending": f.reviewPending,
		"krx": f.calendar.decision("krx", today, now), "nxt": f.calendar.decision("nxt", today, now)}
}

var officialReadinessCache struct {
	mu       sync.Mutex
	key      string
	facts    *officialReadinessFacts
	building bool
}

func calendarReaderReadinessFor(d *Deps) map[string]any {
	c, e := loadSlotContract()
	if e != nil {
		return map[string]any{"status": "unavailable", "reason": e.Error()}
	}
	root := defaultDataRootValue(os.Getenv("DATA_ROOT"))
	if d != nil && strings.TrimSpace(d.DataRoot) != "" {
		root = d.DataRoot
	}
	now := time.Now()
	nxt := map[string]any{"status": "unavailable", "reason": "nxt_calendar_unready"}
	if cutover, err := readNxtCutover(filepath.Join(root, "shared/market-calendar")); err == nil {
		nxt = map[string]any{"status": "ready", "watermark": cutover.Watermark}
	}
	service := readinessCalendarService(d, root)
	g, failure, state := service.readinessState()
	out := map[string]any{"status": "healthy", "reader_revision": os.Getenv("IMAGE_REVISION"), "market_ledger_read_versions": MARKET_LEDGER_READ_VERSIONS, "market_ledger_write_version": MARKET_LEDGER_WRITE_VERSION, "provider_cache_read_versions": PROVIDER_CACHE_READ_VERSIONS, "provider_cache_write_version": PROVIDER_CACHE_WRITE_VERSION, "candle_slot_contract_sha256": c.hash, "boundary_proof_write_sha256": c.BoundaryProofCompatibility.WriteSHA256, "boundary_proof_read_sha256": c.BoundaryProofCompatibility.ReadSHA256, "nxt_calendar": nxt, "official_schema_sha256": officialSchemaHash(), "schedule_contract_sha256": officialScheduleHash(), "official_calendar": cachedOfficialReadiness(root, now)}
	switch state {
	case readinessFailed:
		out["status"] = "degraded"
		out["calendar_generation"] = "failed"
		out["generation_error"] = failure.reason
		out["import_calendar"] = service.failureDiagnostics(failure, now)
	case readinessReady:
		out["calendar_generation"] = "ready"
		out["calendar_generation_id"] = g.id
		out["import_calendar"] = g.importReadiness.output(now)
	default:
		out["calendar_generation"] = "building"
		out["import_calendar"] = map[string]any{"status": "building", "reason": "calendar_generation_building"}
	}
	return out
}

func readinessCalendarService(d *Deps, root string) *MarketCalendarService {
	if d != nil && d.MarketCalendar != nil {
		return d.MarketCalendar
	}
	if cached, ok := readinessCalendarServices.Load(root); ok {
		return cached.(*MarketCalendarService)
	}
	service := NewMarketCalendarService(&Deps{DataRoot: root})
	cached, _ := readinessCalendarServices.LoadOrStore(root, service)
	return cached.(*MarketCalendarService)
}

// cachedOfficialReadiness never blocks on a parse. A stale parsed result is
// used while a changed input reparses in the background; before the first
// parse it reports building.
func cachedOfficialReadiness(root string, now time.Time) officialObject {
	key := officialReadinessKey(root)
	c := &officialReadinessCache
	c.mu.Lock()
	if c.facts != nil && c.key == key {
		facts := c.facts
		c.mu.Unlock()
		return facts.render(now)
	}
	if c.building {
		facts := c.facts
		c.mu.Unlock()
		if facts != nil {
			return facts.render(now)
		}
		return officialObject{"status": "not_ready", "reason": "official_calendar_building"}
	}
	c.building = true
	c.mu.Unlock()
	go func() {
		facts := parseOfficialReadiness(root)
		c.mu.Lock()
		c.key, c.facts, c.building = key, facts, false
		c.mu.Unlock()
	}()
	return officialObject{"status": "not_ready", "reason": "official_calendar_building"}
}

func parseOfficialReadiness(root string) *officialReadinessFacts {
	c, e := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if e != nil {
		return &officialReadinessFacts{reader: "legacy-c1", deprecated: true, err: e.Error()}
	}
	status := "binding_required"
	if b, e := readOfficialBinding(root, os.ReadFile); e == nil && b["producer_revision"] == c.doc["producer_revision"] {
		status = "ready"
	}
	return &officialReadinessFacts{calendar: c, status: status, generation: c.doc["generation_sha256"],
		coverage: c.coverage(), reviewPending: c.doc["review_pending"], reader: "legacy-c1", deprecated: true}
}

func officialReaderReadiness(root string) officialObject {
	return parseOfficialReadiness(root).render(time.Now())
}

// The key covers exactly the files read by readOfficialCalendar plus the
// status overlay. Identity changes (inode/ctime) catch atomic replacement.
func officialReadinessKey(root string) string {
	paths := []string{
		filepath.Join(root, "nxt-archiver/official-calendar.json"),
		filepath.Join(root, "nxt-archiver/official-calendar-status.json"),
		filepath.Join(root, "shared/market-calendar/nxt-cutover.json"),
	}
	for _, name := range []string{
		"candle-slot-contract.json",
		"domestic-session-contract.json",
		"official-calendar-v1.schema.json",
	} {
		paths = append(paths, filepath.Join(slotContractDir(), name))
	}
	for _, name := range []string{"catalog.json", "source-manifest.json"} {
		paths = append(paths, filepath.Join(slotContractDir(), "fixtures/official-calendar", name))
	}
	var b strings.Builder
	for _, path := range paths {
		info, err := os.Stat(path)
		if err != nil {
			b.WriteString(path)
			b.WriteString(":missing;")
			continue
		}
		var ctime int64
		if stat, ok := info.Sys().(*syscall.Stat_t); ok {
			ctime = stat.Ctim.Nano()
		}
		fmt.Fprintf(&b, "%s:%d:%d:%d:%d;", path, info.Size(), info.ModTime().UnixNano(), ctime, info.Mode())
	}
	return b.String()
}
