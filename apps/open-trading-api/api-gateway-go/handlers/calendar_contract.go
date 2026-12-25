package handlers

// N1 D-1 double-prime: the N2 declaration owns window codes, not order-entry
// activity. Dual readers ship before writers. A hash mismatch or absent NXT
// cutover is unavailable; falling back to ordinary hours/KRX was rejected.
import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/calcontract"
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

type boundaryWindow = calcontract.BoundaryWindow
type boundaryOverrides = calcontract.BoundaryOverrides
type slotWindow = calcontract.SlotWindow
type slotSource = calcontract.SlotSource

type slotContract struct {
	calcontract.SlotContract
	hash string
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
	return slotContract{SlotContract: c.SlotContract.Clone(), hash: c.hash}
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
	sc, e := calcontract.ReadSlotContract(dir)
	return slotContract{SlotContract: sc, hash: sc.Hash}, e
}
func boundaryClock(s string) (int, error) { return calcontract.BoundaryClock(s) }
func boundaryProofID(market, venue, date string, b *boundaryOverrides, refs, hashes []string) string {
	return calcontract.BoundaryProofID(market, venue, date, b, refs, hashes)
}
func (c slotContract) validate(e marketCalendarLedgerEntry) error {
	return c.SlotContract.ValidateBoundary(calcontract.BoundaryEntry{
		Market:            e.Market,
		Venue:             e.Venue,
		Date:              e.Date,
		State:             e.State,
		BoundaryOverrides: e.BoundaryOverrides,
		SourceRefs:        e.Proof.SourceRefs,
		SourceRowHashes:   e.Proof.SourceRowHashes,
	})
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
	if b, e := readOfficialBinding(root, os.ReadFile); e == nil && b["producer_revision"] == c.Doc["producer_revision"] {
		status = "ready"
	}
	return &officialReadinessFacts{calendar: c, status: status, generation: c.Doc["generation_sha256"],
		coverage: c.coverage(), reviewPending: c.Doc["review_pending"], reader: "legacy-c1", deprecated: true}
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
