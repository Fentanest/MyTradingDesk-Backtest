package portfolio

// Actual on-disk triplet recovery; no broker/source and no operational paths.
import (
	"errors"
	"math"
	"os"
	"sync"
	"testing"
)

func n13Triplet() []Snapshot {
	v := twrSnapshot("2026-09-02", 100)
	out := []Snapshot{}
	for _, scope := range SnapshotScopes {
		x := v
		x.Scope = scope
		out = append(out, x)
	}
	return out
}
func TestN13U1IntentBeforeScopesAndRecovery(t *testing.T) {
	for _, phase := range []string{"intent", "scope:global", "scope:kr-regular", "scope:us-regular", "complete"} {
		t.Run(phase, func(t *testing.T) {
			root := t.TempDir()
			s := NewStore(root)
			rows := n13Triplet()
			s.captureFailpoint = func(at string) error {
				if at == phase {
					return errors.New("injected")
				}
				return nil
			}
			if _, e := s.CaptureTriplet(rows); e == nil {
				t.Fatal("failpoint not reached")
			}
			i, e := readCapture(s.capturePath(rows[0].Broker, rows[0].AccountRef, rows[0].LogicalDate))
			if e != nil || len(i.Snapshots) != 3 {
				t.Fatal(i, e)
			}
			restarted := NewStore(root)
			out, e := restarted.ResumeTriplet(rows[0].Broker, rows[0].AccountRef, rows[0].LogicalDate)
			if e != nil || len(out.Snapshots) != 3 {
				t.Fatal(out, e)
			}
			for _, v := range out.Snapshots {
				if v.NAVKRW != 100 {
					t.Fatal("recovery replaced original", v)
				}
			}
			rows[0].NAVKRW = 200
			if _, e = restarted.CaptureTriplet(rows); e == nil {
				t.Fatal("new input accepted")
			}
		})
	}
}
func TestN13U1LegacyIncompleteAndIntentCorruption(t *testing.T) {
	rows := n13Triplet()
	s := NewStore(t.TempDir())
	if _, _, e := s.Write(rows[0]); e != nil {
		t.Fatal(e)
	}
	if _, e := s.CaptureTriplet(rows); e == nil || e.Error() != "legacy_coverage_unverified" {
		t.Fatal(e)
	}
	s = NewStore(t.TempDir())
	if _, e := s.CaptureTriplet(rows); e != nil {
		t.Fatal(e)
	}
	p := s.capturePath(rows[0].Broker, rows[0].AccountRef, rows[0].LogicalDate)
	if e := os.WriteFile(p, []byte(`{"schema_version":1,"input_generation":"changed","snapshots":[]}`), 0640); e != nil {
		t.Fatal(e)
	}
	if _, e := s.ResumeTriplet(rows[0].Broker, rows[0].AccountRef, rows[0].LogicalDate); e == nil {
		t.Fatal("corrupt intent accepted")
	}
}
func TestN13U1IndependentStoreInstancesSerialize(t *testing.T) {
	root := t.TempDir()
	rows := n13Triplet()
	var wg sync.WaitGroup
	for range 8 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if r, e := NewStore(root).CaptureTriplet(rows); e != nil || len(r.Snapshots) != 3 {
				t.Errorf("%+v %v", r, e)
			}
		}()
	}
	wg.Wait()
}
func TestN13U1SourceCompleteDoesNotPermitPartialTriplet(t *testing.T) {
	v := Overview{Accounts: []Account{{Broker: "fixture", AccountRef: "acct_abcdefghijklmnopqrstuvwx", ValuationStatus: "complete", Cash: []CashBalance{{Currency: "KRW", Amount: 100}, {Currency: "USD", Amount: -1}}}}}
	rows, errs := BuildSnapshots(v, EvaluationPlan{Eligible: true, Status: "final", LogicalDate: "2026-09-02"}, ExchangeRate{MidRate: 1})
	if len(rows) != 0 || len(errs) == 0 {
		t.Fatalf("partial scope promoted %d %+v", len(rows), errs)
	}
	v.Accounts[0].Cash[1].Amount = math.MaxFloat64
	rows, errs = BuildSnapshots(v, EvaluationPlan{Eligible: true, Status: "final", LogicalDate: "2026-09-02"}, ExchangeRate{MidRate: 1400})
	if len(rows) != 0 || len(errs) == 0 {
		t.Fatal("overflow triplet promoted")
	}
}
