package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"testing"
	"time"
)

// Keep every part of the old cache signature unchanged while corrupting bytes.
// A short retry accommodates filesystems that round ctime more coarsely.
func overwriteLedgerCacheFileInPlace(t *testing.T, path string) (before, after *syscall.Stat_t) {
	t.Helper()
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	before, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		t.Skip("Linux Stat_t unavailable")
	}
	file, err := os.OpenFile(path, os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	for attempt := 0; attempt < 100; attempt++ {
		if _, err := file.WriteAt([]byte("!"), 0); err != nil {
			t.Fatal(err)
		}
		if err := os.Chtimes(path, info.ModTime(), info.ModTime()); err != nil {
			t.Fatal(err)
		}
		current, err := os.Stat(path)
		if err != nil {
			t.Fatal(err)
		}
		after, ok = current.Sys().(*syscall.Stat_t)
		if !ok {
			t.Skip("Linux Stat_t unavailable")
		}
		if !os.SameFile(info, current) || info.Size() != current.Size() || !info.ModTime().Equal(current.ModTime()) || info.Mode() != current.Mode() {
			t.Fatal("old file signature changed")
		}
		if before.Ctim != after.Ctim {
			return before, after
		}
		time.Sleep(time.Millisecond)
	}
	t.Skip("filesystem did not expose a ctime change")
	return nil, nil
}

type ledgerCacheFileInfoWithSys struct {
	os.FileInfo
	sys any
}

func (i ledgerCacheFileInfoWithSys) Sys() any { return i.sys }

func TestMarketLedgerCacheCTimePrecisionAndMissingStat(t *testing.T) {
	s, path := ledgerCacheFixture(t)
	if _, err := s.readMarketLedger(); err != nil {
		t.Fatal(err)
	}
	info := s.ledgerCache.files[path].info
	stat, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		t.Skip("Linux Stat_t unavailable")
	}
	if !s.ledgerCache.unchanged() {
		t.Fatal("unchanged generation missed")
	}
	if sameLedgerCTime(ledgerCacheFileInfoWithSys{FileInfo: info}, info) {
		t.Fatal("generation reused without Linux ctime")
	}
	if sameLedgerCTime(ledgerCacheFileInfoWithSys{FileInfo: info, sys: (*syscall.Stat_t)(nil)}, info) {
		t.Fatal("generation reused with nil Linux stat")
	}
	changedNano := *stat
	changedNano.Ctim.Nsec = (changedNano.Ctim.Nsec + 1) % 1_000_000_000
	if sameLedgerCTime(ledgerCacheFileInfoWithSys{FileInfo: info, sys: &changedNano}, info) {
		t.Fatal("generation reused when only ctime nanoseconds differed")
	}
}

func TestMarketLedgerCacheInPlaceLedgerCorruption(t *testing.T) {
	s, path := ledgerCacheFixture(t)
	if _, err := s.readMarketLedger(); err != nil {
		t.Fatal(err)
	}
	before, after := overwriteLedgerCacheFileInPlace(t, path)
	if before.Ctim.Sec == after.Ctim.Sec && before.Ctim.Nsec == after.Ctim.Nsec {
		t.Fatal("nanosecond ctime change was lost")
	}
	if _, err := s.readMarketLedger(); err == nil || s.ledgerCache != nil {
		t.Fatalf("corrupt ledger retained a successful generation: %v", err)
	}
}

func TestMarketLedgerCacheInPlaceReplayRawCorruption(t *testing.T) {
	var bundle struct {
		Files map[string]string `json:"files"`
		Cases []struct {
			Ledger json.RawMessage `json:"ledger"`
		} `json:"cases"`
	}
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "reader-parity.json"))
	if err != nil || json.Unmarshal(raw, &bundle) != nil {
		t.Fatalf("fixture: %v", err)
	}
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	for path, content := range bundle.Files {
		if err := writeCalendarBytesAtomic(filepath.Join(filepath.Dir(filepath.Dir(s.root)), path), []byte(content)); err != nil {
			t.Fatal(err)
		}
	}
	if err := writeCalendarBytesAtomic(filepath.Join(s.root, "market-ledger.json"), bundle.Cases[0].Ledger); err != nil {
		t.Fatal(err)
	}
	first, err := s.readMarketLedger()
	if err != nil || len(first.Entries) != 1 || first.Entries[0].State != calendarConfirmedClosed {
		t.Fatalf("initial replay: %+v %v", first, err)
	}
	generation := s.ledgerCache
	if len(first.Entries[0].Proof.RawResponseRefs) != 1 {
		t.Fatal("confirmed entry has no single replay raw reference")
	}
	dependency := filepath.Join(filepath.Dir(filepath.Dir(s.root)), first.Entries[0].Proof.RawResponseRefs[0])
	if _, ok := generation.files[dependency]; !ok {
		t.Fatal("replay raw dependency not recorded")
	}
	overwriteLedgerCacheFileInPlace(t, dependency)
	second, err := s.readMarketLedger()
	if err != nil {
		t.Fatal(err)
	}
	if s.ledgerCache == generation || len(second.Entries) != 1 || second.Entries[0].State == calendarConfirmedClosed {
		t.Fatalf("corrupt replay raw retained confirmed state: %+v", second)
	}
}

func ledgerCacheFixture(t *testing.T) (*MarketCalendarService, string) {
	t.Helper()
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	path := filepath.Join(s.root, "market-ledger.json")
	ledger := marketCalendarLedger{SchemaVersion: 1, Entries: []marketCalendarLedgerEntry{{Market: "kr", Venue: "krx", Date: "20260928", State: calendarConfirmedOpen, Proof: marketCalendarProof{ProofID: "proof", SourceRefs: []string{"source"}}}}}
	raw, err := json.Marshal(ledger)
	if err != nil {
		t.Fatal(err)
	}
	if err := writeCalendarBytesAtomic(path, raw); err != nil {
		t.Fatal(err)
	}
	return s, path
}

func TestMarketLedgerCacheSignatureFailureAndIsolation(t *testing.T) {
	s, path := ledgerCacheFixture(t)
	first, err := s.readMarketLedger()
	if err != nil || s.ledgerCache == nil {
		t.Fatalf("first read: %v", err)
	}
	generation := s.ledgerCache
	first.Entries[0].Proof.SourceRefs[0] = "caller mutation"
	first.Entries[0].State = calendarConfirmedClosed
	second, err := s.readMarketLedger()
	if err != nil || s.ledgerCache != generation || second.Entries[0].Proof.SourceRefs[0] != "source" || second.Entries[0].State != calendarConfirmedOpen {
		t.Fatalf("hit/isolation: %+v %v", second, err)
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	// Equal size and mtime still detect an atomic replacement by inode.
	cal0ReplaceRuleFile(t, path, []byte(strings.Replace(string(raw), "confirmed_open", "confirmed_bad ", 1)), info.ModTime())
	if _, err := s.readMarketLedger(); err != nil {
		t.Fatal(err)
	}
	if s.ledgerCache == generation {
		t.Fatal("atomic replacement retained generation")
	}
	if err := os.WriteFile(path, []byte("{"), 0o600); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 2; i++ {
		if _, err := s.readMarketLedger(); err == nil || s.ledgerCache != nil {
			t.Fatalf("failure cached on attempt %d: %v", i, err)
		}
	}
	if err := writeCalendarBytesAtomic(path, raw); err != nil {
		t.Fatal(err)
	}
	if _, err := s.readMarketLedger(); err != nil || s.ledgerCache == nil {
		t.Fatalf("recovery: %v", err)
	}
}

func TestMarketLedgerCacheReplayDependency(t *testing.T) {
	var bundle struct {
		Files map[string]string `json:"files"`
		Cases []struct {
			Ledger json.RawMessage `json:"ledger"`
		} `json:"cases"`
	}
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "reader-parity.json"))
	if err != nil || json.Unmarshal(raw, &bundle) != nil {
		t.Fatalf("fixture: %v", err)
	}
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	for path, content := range bundle.Files {
		if err := writeCalendarBytesAtomic(filepath.Join(filepath.Dir(filepath.Dir(s.root)), path), []byte(content)); err != nil {
			t.Fatal(err)
		}
	}
	if err := writeCalendarBytesAtomic(filepath.Join(s.root, "market-ledger.json"), bundle.Cases[0].Ledger); err != nil {
		t.Fatal(err)
	}
	if _, err := s.readMarketLedger(); err != nil {
		t.Fatal(err)
	}
	generation := s.ledgerCache
	for _, kind := range []string{"provider-cache", "provider-raw"} {
		var dependency string
		for path := range generation.files {
			if strings.Contains(path, kind) {
				dependency = path
				break
			}
		}
		if dependency == "" {
			t.Fatalf("%s replay dependency not recorded", kind)
		}
		original, err := os.ReadFile(dependency)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.Remove(dependency); err != nil {
			t.Fatal(err)
		}
		if _, err := s.readMarketLedger(); err != nil {
			t.Fatal(err) // Missing evidence may resolve to unverified.
		}
		if s.ledgerCache == generation {
			t.Fatalf("%s removal did not invalidate", kind)
		}
		if err := writeCalendarBytesAtomic(dependency, original); err != nil {
			t.Fatal(err)
		}
		if _, err := s.readMarketLedger(); err != nil {
			t.Fatal(err)
		}
		generation = s.ledgerCache
	}
}

func TestMarketLedgerCacheConcurrent(t *testing.T) {
	s, _ := ledgerCacheFixture(t)
	var wg sync.WaitGroup
	for i := 0; i < 32; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for j := 0; j < 8; j++ {
				ledger, err := s.readMarketLedger()
				if err != nil || len(ledger.Entries) != 1 {
					t.Errorf("concurrent read: %v", err)
					return
				}
				ledger.Entries[0].Proof.SourceRefs[0] = "changed"
			}
		}()
	}
	wg.Wait()
	ledger, err := s.readMarketLedger()
	if err != nil || ledger.Entries[0].Proof.SourceRefs[0] != "source" {
		t.Fatalf("cache mutated: %v %+v", err, ledger)
	}
}

// Same-size replacements preserve mtime deliberately: inode identity must also
// invalidate a warm cache. All writes are confined to the fixture's temp root.
func cal0ReplaceRuleFile(t *testing.T, path string, raw []byte, stamp time.Time) {
	t.Helper()
	next := path + ".next"
	if err := os.WriteFile(next, raw, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(next, stamp, stamp); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(next, path); err != nil {
		t.Fatal(err)
	}
}
