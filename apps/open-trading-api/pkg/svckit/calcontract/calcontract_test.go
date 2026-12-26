package calcontract

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
)

const testWriteRevision = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"

func testSources() map[string][]byte {
	kr := map[string]any{
		"boundaries": map[string]int{
			"open": 32400, "close": 54000, "ext_end": 55800,
			"after_start": 55800, "after_end": 57600,
			"nopen": 32400, "nclose": 54000,
		},
		"official_windows": map[string]any{
			"krx": []any{
				map[string]any{"code": "open", "activity": "order_entry_and_single_price_auction", "end_boundary": "close"},
			},
		},
		"windows": []any{
			map[string]any{"start_min": 0, "end_min": 60},
			map[string]any{"start_min": 60, "end_min": 120},
			map[string]any{"start_min": 120, "end_min": 180},
			map[string]any{"start_min": 180, "end_min": 240},
			map[string]any{"start_min": 240, "end_min": 300},
		},
		"effective_selector": map[string]any{
			"rules":            []any{map[string]any{"effective_from": "2026-09-14"}},
			"legacy_overrides": map[string]any{"krx_window": map[string]any{"code": "old_aftermarket"}},
		},
	}
	us := map[string]any{
		"boundaries":       map[string]int{},
		"official_windows": map[string]any{},
		"windows": []any{
			map[string]any{"start_min": 570, "end_min": 960},
		},
		"effective_selector": map[string]any{"rules": []any{}, "legacy_overrides": map[string]any{}},
	}
	krRaw, _ := json.Marshal(kr)
	usRaw, _ := json.Marshal(us)
	return map[string][]byte{"kr.json": krRaw, "us.json": usRaw}
}

func testContractObject() map[string]any {
	sources := testSources()
	return map[string]any{
		"version": 1,
		"boundary_proof_compatibility": map[string]any{
			"write_sha256": testWriteRevision,
			"read_sha256":  []string{testWriteRevision},
		},
		"sources": map[string]any{
			"kr": map[string]any{"file": "kr.json", "sha256": hashutil.SHA256Hex(sources["kr.json"])},
			"us": map[string]any{"file": "us.json", "sha256": hashutil.SHA256Hex(sources["us.json"])},
		},
		"candle_slot_windows": map[string]any{
			"krx": []any{
				map[string]any{"code": "regular", "start_boundary": "open", "end_boundary": "close", "emission": "Continuous"},
				map[string]any{"code": "ext", "start_boundary": "close", "end_boundary": "ext_end", "emission": "Continuous"},
				map[string]any{"code": "krx_aftermarket", "start_boundary": "after_start", "end_boundary": "after_end", "emission": "None"},
			},
			"nxt": []any{
				map[string]any{"code": "main", "start_boundary": "nopen", "end_boundary": "nclose", "emission": "Continuous"},
			},
			"us": []any{
				map[string]any{"code": "regular", "start_boundary": "window:0:start", "end_boundary": "window:0:end", "emission": "Continuous"},
			},
		},
	}
}

func testContractRaw(t *testing.T, mutate func(map[string]any)) []byte {
	t.Helper()
	obj := testContractObject()
	if mutate != nil {
		mutate(obj)
	}
	raw, err := json.Marshal(obj)
	if err != nil {
		t.Fatal(err)
	}
	return raw
}

func testReadSource(files map[string][]byte) func(string) ([]byte, error) {
	return func(name string) ([]byte, error) {
		raw, ok := files[name]
		if !ok {
			return nil, os.ErrNotExist
		}
		return raw, nil
	}
}

func mustContract(t *testing.T) SlotContract {
	t.Helper()
	raw := testContractRaw(t, nil)
	c, err := ParseSlotContract(raw, testReadSource(testSources()))
	if err != nil {
		t.Fatal(err)
	}
	return c
}

func TestParseSlotContractValid(t *testing.T) {
	raw := testContractRaw(t, nil)
	c, err := ParseSlotContract(raw, testReadSource(testSources()))
	if err != nil {
		t.Fatal(err)
	}
	if c.Version != 1 || c.Hash != hashutil.SHA256Hex(raw) || c.Hash == "" {
		t.Fatalf("contract identity: version=%d hash=%q", c.Version, c.Hash)
	}
	if c.DomesticEffectiveFrom != "20260914" {
		t.Fatalf("DomesticEffectiveFrom = %q", c.DomesticEffectiveFrom)
	}
	if len(c.Windows) != 3 || len(c.Windows["krx"]) != 3 || len(c.Windows["nxt"]) != 1 || len(c.Windows["us"]) != 1 {
		t.Fatalf("windows = %#v", c.Windows)
	}
	if len(c.LegacyKRXWindows) != 3 || c.LegacyKRXWindows[2].Code != "old_aftermarket" {
		t.Fatalf("legacy windows = %#v", c.LegacyKRXWindows)
	}
	if len(c.BoundaryProofCompatibility.ReadSHA256) != 2 {
		t.Fatalf("read revisions = %#v", c.BoundaryProofCompatibility.ReadSHA256)
	}
	if c.BoundaryProofCompatibility.ReadSHA256[0] >= c.BoundaryProofCompatibility.ReadSHA256[1] {
		t.Fatalf("read revisions not sorted: %#v", c.BoundaryProofCompatibility.ReadSHA256)
	}
	if !strings.Contains(strings.Join(c.BoundaryProofCompatibility.ReadSHA256, ","), testWriteRevision) ||
		!strings.Contains(strings.Join(c.BoundaryProofCompatibility.ReadSHA256, ","), c.Hash) {
		t.Fatalf("read revisions missing compatible hashes: %#v", c.BoundaryProofCompatibility.ReadSHA256)
	}
}

func TestParseSlotContractRejectsInvalidContracts(t *testing.T) {
	base := testSources()
	rawSources := func() map[string][]byte {
		out := map[string][]byte{}
		for k, v := range base {
			out[k] = append([]byte(nil), v...)
		}
		return out
	}
	for _, tc := range []struct {
		name   string
		mutate func(map[string]any)
		files  func(map[string][]byte)
		want   string
	}{
		{
			name:   "unsupported version",
			mutate: func(o map[string]any) { o["version"] = 2 },
			want:   "unsupported slot contract",
		},
		{
			name: "invalid compatibility revision",
			mutate: func(o map[string]any) {
				o["boundary_proof_compatibility"] = map[string]any{"write_sha256": testWriteRevision, "read_sha256": []string{"short"}}
			},
			want: "invalid boundary proof compatibility",
		},
		{
			name: "write revision not compatible",
			mutate: func(o map[string]any) {
				o["boundary_proof_compatibility"] = map[string]any{
					"write_sha256": strings.Repeat("b", 64),
					"read_sha256":  []string{testWriteRevision},
				}
			},
			want: "invalid boundary proof compatibility",
		},
		{
			name: "invalid source path",
			mutate: func(o map[string]any) {
				src := o["sources"].(map[string]any)["kr"].(map[string]any)
				src["file"] = "../kr.json"
			},
			want: "invalid source path",
		},
		{
			name: "missing source",
			files: func(m map[string][]byte) {
				delete(m, "kr.json")
			},
			want: os.ErrNotExist.Error(),
		},
		{
			name: "source hash mismatch",
			files: func(m map[string][]byte) {
				m["kr.json"] = append(m["kr.json"], ' ')
			},
			want: "contract_mismatch",
		},
		{
			name: "missing slot axis",
			mutate: func(o map[string]any) {
				delete(o["candle_slot_windows"].(map[string]any), "nxt")
			},
			want: "missing slot axis",
		},
		{
			name: "duplicate window code",
			mutate: func(o map[string]any) {
				krx := o["candle_slot_windows"].(map[string]any)["krx"].([]any)
				krx = append(krx, map[string]any{"code": "regular", "start_boundary": "open", "end_boundary": "close", "emission": "Continuous"})
				o["candle_slot_windows"].(map[string]any)["krx"] = krx
			},
			want: "duplicate window code",
		},
		{
			name: "unknown emission",
			mutate: func(o map[string]any) {
				krx := o["candle_slot_windows"].(map[string]any)["krx"].([]any)
				krx[0].(map[string]any)["emission"] = "Bogus"
			},
			want: "unknown emission",
		},
		{
			name: "auction bucket mismatch",
			mutate: func(o map[string]any) {
				krx := o["candle_slot_windows"].(map[string]any)["krx"].([]any)
				krx[0] = map[string]any{
					"code": "auction", "start_boundary": "open", "end_boundary": "close",
					"emission": "SinglePrintAtBoundary", "boundary": "close",
					"source_window_ref": "open", "auction_print_bucket": "09:00:00",
				}
			},
			want: "auction bucket mismatch",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := rawSources()
			if tc.files != nil {
				tc.files(files)
			}
			raw := testContractRaw(t, tc.mutate)
			if tc.name == "invalid source path" {
				// The mutated contract keeps the original source hash.
			}
			if _, err := ParseSlotContract(raw, testReadSource(files)); err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("err = %v, want %q", err, tc.want)
			}
		})
	}
}

func TestReadSlotContractReadsFilesWithoutCache(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "candle-slot-contract.json"), testContractRaw(t, nil), 0644); err != nil {
		t.Fatal(err)
	}
	for name, raw := range testSources() {
		if err := os.WriteFile(filepath.Join(dir, name), raw, 0644); err != nil {
			t.Fatal(err)
		}
	}
	c, err := ReadSlotContract(dir)
	if err != nil {
		t.Fatal(err)
	}
	if c.Version != 1 || c.Hash == "" || len(c.Windows) != 3 {
		t.Fatalf("unexpected contract: %#v", c)
	}
	// A changed source must be observed on the next call, not cached.
	kr, _ := os.ReadFile(filepath.Join(dir, "kr.json"))
	if err := os.WriteFile(filepath.Join(dir, "kr.json"), append(kr, ' '), 0644); err != nil {
		t.Fatal(err)
	}
	if _, err := ReadSlotContract(dir); err == nil || err.Error() != "contract_mismatch" {
		t.Fatalf("err = %v, want contract_mismatch", err)
	}
	if _, err := ReadSlotContract(filepath.Join(dir, "missing")); err == nil {
		t.Fatal("missing contract directory accepted")
	}
}

func TestSlotContractCloneDeepCopies(t *testing.T) {
	c := mustContract(t)
	clone := c.Clone()
	clone.BoundaryProofCompatibility.ReadSHA256[0] = "mutated"
	clone.Windows["krx"][0].Code = "mutated"
	clone.Sources["kr"] = SlotSourceFile{File: "mutated", SHA256: "mutated"}
	clone.LegacyKRXWindows[0].Code = "mutated"
	if c.BoundaryProofCompatibility.ReadSHA256[0] == "mutated" ||
		c.Windows["krx"][0].Code == "mutated" ||
		c.Sources["kr"].File == "mutated" ||
		c.LegacyKRXWindows[0].Code == "mutated" {
		t.Fatal("Clone aliased original contract")
	}
}

func TestBoundaryClock(t *testing.T) {
	for _, tc := range []struct {
		in   string
		want int
		ok   bool
	}{
		{"00:00:00", 0, true},
		{"09:30:00", 34200, true},
		{"15:30:01", 55801, true},
		{"24:00:00", 86400, true},
		{"24:00:01", 0, false},
		{"24:01:00", 0, false},
		{"23:60:00", 0, false},
		{"23:59:60", 0, false},
		{"9:30:00", 0, false},
		{"09:30", 0, false},
		{"aa:00:00", 0, false},
	} {
		got, err := BoundaryClock(tc.in)
		if (err == nil) != tc.ok || (tc.ok && got != tc.want) {
			t.Fatalf("BoundaryClock(%q) = (%d, %v), want (%d, ok=%v)", tc.in, got, err, tc.want, tc.ok)
		}
	}
}

func TestBoundaryProofIDVersionsAndOrdering(t *testing.T) {
	b := &BoundaryOverrides{
		Timezone:       "Asia/Seoul",
		ContractSHA256: testWriteRevision,
		Windows: []BoundaryWindow{
			{WindowCode: "regular", Start: "09:00:00", End: "15:20:00"},
			{WindowCode: "ext", Start: "15:30:00", End: "15:40:00"},
		},
	}
	refs := []string{"ref-b", "ref-a"}
	hashes := []string{strings.Repeat("b", 64), strings.Repeat("a", 64)}
	v1 := BoundaryProofID("kr", "krx", "20260914", b, refs, hashes)
	if len(v1) != 64 {
		t.Fatalf("v1 proof = %q", v1)
	}
	reordered := &BoundaryOverrides{
		Timezone:       b.Timezone,
		ContractSHA256: b.ContractSHA256,
		Windows:        []BoundaryWindow{b.Windows[1], b.Windows[0]},
	}
	if got := BoundaryProofID("kr", "krx", "20260914", reordered, []string{"ref-a", "ref-b"}, []string{hashes[1], hashes[0]}); got != v1 {
		t.Fatalf("ordering changed proof: %q != %q", got, v1)
	}
	v2Overrides := &BoundaryOverrides{
		Timezone:          b.Timezone,
		ContractSHA256:    b.ContractSHA256,
		Windows:           b.Windows,
		SuppressedWindows: []string{"zz", "aa"},
	}
	v2 := BoundaryProofID("kr", "krx", "20260914", v2Overrides, refs, hashes)
	v2Reordered := &BoundaryOverrides{
		Timezone:          b.Timezone,
		ContractSHA256:    b.ContractSHA256,
		Windows:           b.Windows,
		SuppressedWindows: []string{"aa", "zz"},
	}
	if v2 == v1 || v2 != BoundaryProofID("kr", "krx", "20260914", v2Reordered, refs, hashes) {
		t.Fatal("v2 proof mismatch or suppression ordering was not normalized")
	}
	if got := BoundaryProofID("kr", "krx", "20260914", b, refs, hashes[:1]); got != "" {
		t.Fatalf("mismatched refs/hashes proof = %q, want empty", got)
	}
}

func boundaryEntry(c SlotContract, date, venue, state string, overrides *BoundaryOverrides) BoundaryEntry {
	e := BoundaryEntry{
		Market:            "kr",
		Venue:             venue,
		Date:              date,
		State:             state,
		BoundaryOverrides: overrides,
		SourceRefs:        []string{"fixture"},
		SourceRowHashes:   []string{strings.Repeat("0", 64)},
	}
	if overrides != nil {
		if overrides.ProofID == "" {
			overrides.ProofID = BoundaryProofID(e.Market, e.Venue, e.Date, overrides, e.SourceRefs, e.SourceRowHashes)
		}
	}
	return e
}

func TestValidateBoundary(t *testing.T) {
	c := mustContract(t)
	overrides := func(date string, suppressed ...string) *BoundaryOverrides {
		return &BoundaryOverrides{
			SuppressedWindows: suppressed,
			Timezone:          "Asia/Seoul",
			Windows: []BoundaryWindow{
				{WindowCode: "regular", Start: "09:00:00", End: "15:00:00"},
			},
			ContractSHA256: c.Hash,
		}
	}
	if err := c.ValidateBoundary(boundaryEntry(c, "20260914", "krx", "confirmed_open", overrides("20260914", "krx_aftermarket"))); err != nil {
		t.Fatalf("valid boundary rejected: %v", err)
	}
	if err := c.ValidateBoundary(boundaryEntry(c, "20260914", "krx", "rule_projected_open", overrides("20260914", "krx_aftermarket"))); err != nil {
		t.Fatalf("rule_projected_open boundary rejected: %v", err)
	}
	// Legacy vocabulary applies only before the domestic effective date.
	if err := c.ValidateBoundary(boundaryEntry(c, "20260911", "krx", "confirmed_open", overrides("20260911", "old_aftermarket"))); err != nil {
		t.Fatalf("legacy boundary rejected: %v", err)
	}
	if err := c.ValidateBoundary(boundaryEntry(c, "20260911", "krx", "confirmed_open", overrides("20260911", "krx_aftermarket"))); err == nil {
		t.Fatal("pre-effective proof accepted current KRX vocabulary")
	}
	if err := c.ValidateBoundary(boundaryEntry(c, "20260914", "krx", "confirmed_open", overrides("20260914", "old_aftermarket"))); err == nil {
		t.Fatal("effective proof accepted legacy KRX vocabulary")
	}

	// Nil overrides are always allowed.
	if err := c.ValidateBoundary(boundaryEntry(c, "20260914", "krx", "confirmed_closed", nil)); err != nil {
		t.Fatalf("nil overrides rejected: %v", err)
	}
	for _, tc := range []struct {
		name  string
		entry BoundaryEntry
		want  string
	}{
		{
			name:  "bad state",
			entry: boundaryEntry(c, "20260914", "krx", "confirmed_closed", overrides("20260914")),
			want:  "invalid boundary axis/state",
		},
		{
			name: "bad venue timezone",
			entry: func() BoundaryEntry {
				e := boundaryEntry(c, "20260914", "krx", "confirmed_open", overrides("20260914"))
				e.Market, e.Venue = "us", "regular"
				return e
			}(),
			want: "invalid boundary timezone/windows",
		},
		{
			name: "contract mismatch",
			entry: func() BoundaryEntry {
				b := overrides("20260914")
				b.ContractSHA256 = "mismatch"
				e := boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
				e.BoundaryOverrides.ProofID = BoundaryProofID(e.Market, e.Venue, e.Date, b, e.SourceRefs, e.SourceRowHashes)
				return e
			}(),
			want: "contract_mismatch",
		},
		{
			name: "wrong timezone",
			entry: func() BoundaryEntry {
				b := overrides("20260914")
				b.Timezone = "UTC"
				b.ProofID = ""
				return boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
			}(),
			want: "invalid boundary timezone/windows",
		},
		{
			name: "overlap",
			entry: func() BoundaryEntry {
				b := &BoundaryOverrides{
					Timezone:       "Asia/Seoul",
					ContractSHA256: c.Hash,
					Windows: []BoundaryWindow{
						{WindowCode: "regular", Start: "09:00:00", End: "15:10:00"},
						{WindowCode: "ext", Start: "15:00:00", End: "15:20:00"},
					},
				}
				b.ProofID = ""
				return boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
			}(),
			want: "overlapping/unsorted/invalid boundary windows",
		},
		{
			name: "missing sources",
			entry: func() BoundaryEntry {
				b := overrides("20260914")
				b.ProofID = ""
				e := boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
				e.SourceRefs = nil
				return e
			}(),
			want: "missing boundary sources",
		},
		{
			name: "bad source hash",
			entry: func() BoundaryEntry {
				b := overrides("20260914")
				b.ProofID = ""
				e := boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
				e.SourceRowHashes = []string{"short"}
				return e
			}(),
			want: "missing boundary source hash",
		},
		{
			name: "proof mismatch",
			entry: func() BoundaryEntry {
				b := overrides("20260914")
				b.ProofID = ""
				e := boundaryEntry(c, "20260914", "krx", "confirmed_open", b)
				e.BoundaryOverrides.ProofID = strings.Repeat("f", 64)
				return e
			}(),
			want: "boundary_proof_mismatch",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			err := c.ValidateBoundary(tc.entry)
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("err = %v, want %q", err, tc.want)
			}
		})
	}
}

func TestValidateBoundaryFieldsAndDefaultDirAndNXTCutover(t *testing.T) {
	c := mustContract(t)
	if err := c.ValidateBoundaryFields("kr", "krx", "20260914", "confirmed_open", nil, nil, nil); err != nil {
		t.Fatalf("nil overrides should validate: %v", err)
	}

	customDir := t.TempDir()
	t.Setenv("CANDLE_SLOT_CONTRACT_DIR", customDir)
	if got := DefaultSlotContractDir(); got != customDir {
		t.Fatalf("DefaultSlotContractDir() = %q, want %q", got, customDir)
	}

	root := t.TempDir()
	t.Setenv("IMAGE_REVISION", "rev-123")
	hash := strings.Repeat("a", 64)
	validJSON := `{"watermark":"20260102","verified_at":"2026-01-02T00:00:00Z","walk_ids":["w1"],"schema_version":3,"candle_slot_contract_sha256":"` + hash + `","reader_revisions":{"rust":"rev-123","go":"rev-123"}}`
	if err := os.WriteFile(filepath.Join(root, "nxt-cutover.json"), []byte(validJSON), 0o600); err != nil {
		t.Fatal(err)
	}
	cutover, err := ReadNXTCutover(root, func() (string, error) { return hash, nil })
	if err != nil || cutover.Watermark != "20260102" {
		t.Fatalf("ReadNXTCutover valid: cutover=%+v err=%v", cutover, err)
	}
	if _, err := ReadNXTCutover(root, func() (string, error) { return strings.Repeat("b", 64), nil }); err == nil {
		t.Fatalf("expected error on contract hash mismatch")
	}
}
