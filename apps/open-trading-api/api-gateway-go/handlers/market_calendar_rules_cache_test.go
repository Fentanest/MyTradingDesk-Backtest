package handlers

import (
	"bytes"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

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

func TestCAL0GoRuleCacheInvalidation(t *testing.T) {
	for _, target := range []string{"projection", "raw"} {
		for _, change := range []string{"replace", "mtime", "size", "missing"} {
			t.Run(target+"/"+change, func(t *testing.T) {
				s, root := cal0RuleFixture(t, "after")
				good := func() {
					t.Helper()
					e, err := s.MarketLiveEntry("kr", "krx", "20260923")
					if err != nil || e.State != calendarRuleOpen || e.Basis != "rule_projected" {
						t.Fatalf("entry=%+v err=%v", e, err)
					}
				}
				good()
				generation := s.ruleCache
				if generation == nil {
					t.Fatal("no validated generation")
				}
				for i := 0; i < 3; i++ {
					good()
					if s.ruleCache != generation {
						t.Fatal("unchanged generation revalidated")
					}
				}
				path := filepath.Join(root, "nxt-archiver/calendar-rule-projection.json")
				if target == "raw" {
					path = filepath.Join(root, "nxt-archiver/calendar-raw/145ca9a93a9eb7cfc1822dfcabce4f84dc487f7107ea5d4c9f94de3eb07df7aa.json")
				}
				raw, err := os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				info, err := os.Stat(path)
				if err != nil {
					t.Fatal(err)
				}
				damaged := bytes.Repeat([]byte("x"), len(raw))
				switch change {
				case "replace":
					cal0ReplaceRuleFile(t, path, damaged, info.ModTime())
				case "mtime":
					if err = os.WriteFile(path, damaged, 0600); err != nil {
						t.Fatal(err)
					}
					stamp := info.ModTime().Add(time.Second)
					if err = os.Chtimes(path, stamp, stamp); err != nil {
						t.Fatal(err)
					}
				case "size":
					if err = os.WriteFile(path, []byte("bad"), 0600); err != nil {
						t.Fatal(err)
					}
					if err = os.Chtimes(path, info.ModTime(), info.ModTime()); err != nil {
						t.Fatal(err)
					}
				case "missing":
					if err = os.Remove(path); err != nil {
						t.Fatal(err)
					}
				}
				for i := 0; i < 2; i++ {
					e, err := s.MarketLiveEntry("kr", "krx", "20260923")
					if target == "projection" && change == "missing" {
						if err != nil || e.State != calendarConfirmedOpen || e.BoundaryOverrides != nil {
							t.Fatalf("optional projection: %+v %v", e, err)
						}
					} else if err == nil {
						t.Fatal("damaged generation admitted")
					}
					if s.ruleCache != nil {
						t.Fatal("invalid generation retained")
					}
					// F2: historical dates and boundaries remain independent of live rules.
					if e, err = s.MarketDateEntry("kr", "krx", "20260923"); err != nil || e.State != calendarConfirmedOpen {
						t.Fatalf("historical date: %+v %v", e, err)
					}
				}
				cal0ReplaceRuleFile(t, path, raw, info.ModTime())
				good()
				if s.ruleCache == generation {
					t.Fatal("replacement did not create a new generation")
				}
			})
		}
	}
}

func TestCAL0GoRuleCacheIsolationAndConcurrency(t *testing.T) {
	s, _ := cal0RuleFixture(t, "after")
	e, err := s.krxLiveRule("20260923")
	if err != nil || e == nil {
		t.Fatalf("%+v %v", e, err)
	}
	proof := e.Proof.ProofID
	e.Proof.ProofID = "caller mutation"
	e.Proof.SourceRefs[0] = "caller mutation"
	generation := s.ruleCache
	var wg sync.WaitGroup
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			e, err := s.krxLiveRule("20260923")
			if err != nil || e == nil || e.Proof.ProofID != proof || e.Proof.SourceRefs[0] == "caller mutation" {
				t.Errorf("cache not isolated: %+v %v", e, err)
			}
		}()
	}
	wg.Wait()
	if s.ruleCache != generation {
		t.Fatal("concurrent hits replaced generation")
	}
	if e, err = s.krxLiveRule("19990101"); err != nil || e != nil {
		t.Fatalf("absent date: %+v %v", e, err)
	}
}

func TestCAL0GoRuleCacheProjectionAppears(t *testing.T) {
	s, root := cal0RuleFixture(t, "after")
	path := filepath.Join(root, "nxt-archiver/calendar-rule-projection.json")
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if e, err := s.MarketLiveEntry("kr", "krx", "20260923"); err != nil || e.State != calendarConfirmedOpen {
		t.Fatalf("%+v %v", e, err)
	}
	if err = os.WriteFile(path, raw, 0600); err != nil {
		t.Fatal(err)
	}
	if e, err := s.MarketLiveEntry("kr", "krx", "20260923"); err != nil || e.State != calendarRuleOpen {
		t.Fatalf("%+v %v", e, err)
	}
}
