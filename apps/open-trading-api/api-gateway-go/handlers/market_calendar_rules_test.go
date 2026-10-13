package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func cal0RuleFixture(t *testing.T, stage string) (*MarketCalendarService, string) {
	t.Helper()
	root := t.TempDir()
	fixture := filepath.Join(slotContractDir(), "fixtures/cal0-weekday")
	rawDir := filepath.Join(root, "nxt-archiver/calendar-raw")
	if err := os.MkdirAll(rawDir, 0755); err != nil {
		t.Fatal(err)
	}
	copyFile := func(source, target string) {
		raw, err := os.ReadFile(source)
		if err != nil {
			t.Fatal(err)
		}
		if err = os.WriteFile(target, raw, 0600); err != nil {
			t.Fatal(err)
		}
	}
	for _, dir := range []string{filepath.Join(slotContractDir(), "fixtures/nxt-calendar/calendar-raw"), filepath.Join(fixture, "calendar-raw")} {
		entries, err := os.ReadDir(dir)
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range entries {
			copyFile(filepath.Join(dir, e.Name()), filepath.Join(rawDir, e.Name()))
		}
	}
	copyFile(filepath.Join(fixture, "calendar-rule-projection.json"), filepath.Join(root, "nxt-archiver/calendar-rule-projection.json"))
	service := &MarketCalendarService{root: filepath.Join(root, "shared/market-calendar")}
	if err := os.MkdirAll(service.root, 0755); err != nil {
		t.Fatal(err)
	}
	copyFile(filepath.Join(fixture, "go-live-"+stage+".json"), filepath.Join(service.root, "market-ledger.json"))
	return service, root
}

func TestCAL0GoLiveBeforeAfterRepair(t *testing.T) {
	for _, stage := range []string{"before", "after"} {
		t.Run(stage, func(t *testing.T) {
			service, _ := cal0RuleFixture(t, stage)
			entry, err := service.MarketLiveEntry("kr", "krx", "20260923")
			if err != nil || entry.State != calendarRuleOpen || entry.Basis != "rule_projected" {
				t.Fatalf("entry=%+v err=%v", entry, err)
			}
			for _, tc := range []struct{ clock, phase string }{{"10:00:00", "regular:main"}, {"17:00:00", "krx_aftermarket:after"}} {
				now, _ := time.Parse(time.RFC3339, "2026-09-23T"+tc.clock+"+09:00")
				p := ProjectMarketSession(service, "kr", now)
				if p.Venues["krx"].State != "KnownOpen" || p.Venues["krx"].Basis != "rule_projected" {
					t.Fatalf("%+v", p)
				}
				authority := &OrderAuthority{Calendar: service, Now: func() time.Time { return now }}
				session := authority.Session("kr", now)
				if session.Venues["krx"].Phase+":"+session.Venues["nxt"].Phase != tc.phase {
					t.Fatalf("%s: %+v", stage, session)
				}
			}
			if stage == "after" {
				date, err := service.MarketDateEntry("kr", "krx", "20260923")
				if err != nil || date.State != calendarConfirmedOpen || date.BoundaryOverrides != nil {
					t.Fatalf("date=%+v err=%v", date, err)
				}
				if _, err = service.MarketBoundaryEntry("kr", "krx", "20260923"); err == nil || !strings.Contains(err.Error(), "boundary_history_unverified") {
					t.Fatalf("historical boundary: %v", err)
				}
			}
		})
	}
}

func cal0EditRule(t *testing.T, root string, change func(map[string]any)) {
	t.Helper()
	path := filepath.Join(root, "nxt-archiver/calendar-rule-projection.json")
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var doc map[string]any
	if err = json.Unmarshal(raw, &doc); err != nil {
		t.Fatal(err)
	}
	change(doc)
	delete(doc, "projection_revision")
	doc["projection_revision"], err = ruleJSONHash(doc)
	if err != nil {
		t.Fatal(err)
	}
	raw, err = json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(path, raw, 0600); err != nil {
		t.Fatal(err)
	}
}

func TestCAL0GoLiveRuleBoundaries(t *testing.T) {
	for _, close := range []string{"13:00:00", "16:30:00"} {
		t.Run(close, func(t *testing.T) {
			service, root := cal0RuleFixture(t, "after")
			cal0EditRule(t, root, func(doc map[string]any) {
				for _, value := range doc["entries"].([]any) {
					row := value.(map[string]any)
					if row["venue"] != "krx" || row["date"] != "20260923" {
						continue
					}
					raw, _ := json.Marshal(row)
					var e marketCalendarLedgerEntry
					json.Unmarshal(raw, &e)
					c, err := loadSlotContract()
					if err != nil {
						t.Fatal(err)
					}
					end, _ := time.Parse("15:04:05", close)
					auction := end.Add(-10 * time.Minute).Format("15:04:05")
					b := &boundaryOverrides{Timezone: "Asia/Seoul", ContractSHA256: c.hash, Windows: []boundaryWindow{
						{WindowCode: "regular", Start: "09:00:00", End: auction},
						{WindowCode: "closing_auction", Start: auction, End: close},
					}}
					b.ProofID = boundaryProofID("kr", "krx", e.Date, b, e.Proof.SourceRefs, e.Proof.SourceRowHashes)
					e.BoundaryOverrides = b
					raw, _ = json.Marshal(e)
					json.Unmarshal(raw, &row)
					proof := row["proof"].(map[string]any)
					proof["proof_id"] = ""
					proof["proof_id"], _ = ruleJSONHash(proof)
					for k, v := range row {
						value.(map[string]any)[k] = v
					}
				}
			})
			e, err := service.MarketLiveEntry("kr", "krx", "20260923")
			if err != nil || e.BoundaryOverrides == nil || e.Basis != "rule_projected" {
				t.Fatalf("%+v %v", e, err)
			}
			end, _ := time.Parse(time.RFC3339, "2026-09-23T"+close+"+09:00")
			before := ProjectMarketSession(service, "kr", end.Add(-time.Second))
			after := ProjectMarketSession(service, "kr", end)
			if before.Venues["krx"].Phase != "closing_auction" || after.Venues["krx"].Phase == "closing_auction" {
				t.Fatalf("before=%+v after=%+v", before, after)
			}
		})
	}
}

func TestCAL0GoLiveRejectsDamagedRule(t *testing.T) {
	for _, damage := range []string{"revision", "raw", "proof", "boundary", "duplicate"} {
		t.Run(damage, func(t *testing.T) {
			service, root := cal0RuleFixture(t, "after")
			switch damage {
			case "revision":
				path := filepath.Join(root, "nxt-archiver/calendar-rule-projection.json")
				if err := os.WriteFile(path, []byte(`{"schema_version":1,"projection_revision":"bad"}`), 0600); err != nil {
					t.Fatal(err)
				}
			case "raw":
				path := filepath.Join(root, "nxt-archiver/calendar-raw/145ca9a93a9eb7cfc1822dfcabce4f84dc487f7107ea5d4c9f94de3eb07df7aa.json")
				if err := os.WriteFile(path, []byte("corrupt"), 0600); err != nil {
					t.Fatal(err)
				}
			default:
				cal0EditRule(t, root, func(doc map[string]any) {
					rows := doc["entries"].([]any)
					row := rows[0].(map[string]any)
					if damage == "duplicate" {
						doc["entries"] = append(rows, row)
					}
					if damage == "proof" {
						row["proof"].(map[string]any)["proof_id"] = "bad"
					}
					if damage == "boundary" {
						row["boundary_overrides"] = map[string]any{"timezone": "UTC"}
					}
				})
			}
			if _, err := service.MarketLiveEntry("kr", "krx", "20260923"); err == nil {
				t.Fatal("corrupt rule admitted")
			}
			if _, err := service.MarketDateEntry("kr", "krx", "20260923"); err != nil {
				t.Fatal(err)
			}
		})
	}
}
