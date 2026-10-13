package handlers

// Independent frozen-candidate review: synthetic source and loopback calendar only.
import (
	"context"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	p "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
	"os"
	"path/filepath"
	"testing"
	"time"
)

type reviewN13Source struct {
	automationFixtureSource
	store     *p.Store
	before    p.CaptureDayState
	beforeErr error
}

func (s *reviewN13Source) Fetch(ctx context.Context, req p.Request) (p.SourceAccount, error) {
	s.before, s.beforeErr = s.store.ReadCaptureDay("2026-07-15")
	return s.automationFixtureSource.Fetch(ctx, req)
}
func TestReviewN13RegisteredSlotsDurableBeforeFirstFetch(t *testing.T) {
	now := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	server := newPortfolioAutomationTossServer(t, false)
	defer server.Close()
	root := t.TempDir()
	store := p.NewStore(root)
	source := &reviewN13Source{store: store}
	svc := p.NewService([]p.Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	overview := p.NewOverviewStore(root)
	deps := &Deps{DataRoot: root, Toss: toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL}), PortfolioSnapshots: store, PortfolioOverview: overview, PortfolioRefresh: p.NewRefreshCoordinator(svc, overview, func() time.Time { return now })}
	if err := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now}).RunOnce(context.Background()); err != nil {
		t.Fatal(err)
	}
	after, err := store.ReadCaptureDay("2026-07-15")
	if err != nil || after.Status != "complete" || source.callCount() != 1 {
		t.Fatalf("positive control: after=%+v err=%v calls=%d", after, err, source.callCount())
	}
	t.Logf("after complete=true calls=1; before expected=%+v err=%v", source.before.Expected, source.beforeErr)
	if source.beforeErr != nil || len(source.before.Expected) != 1 || source.before.Expected[0].Broker != "fixture" || source.before.Expected[0].AccountRef != "" {
		t.Fatal("registered slot was not durable before the first account fetch")
	}
}
func TestReviewN13KnownKRWDuplicatePreservesVerifiedEmptyUSD(t *testing.T) {
	h := p.Holding{Market: "kr", Symbol: "005930", Currency: "KRW", Quantity: 1, AveragePrice: 10, CurrentPrice: 11}
	a := p.Account{NativeCoverage: n13SourceCoverage(), Holdings: []p.Holding{h, h}}
	out := p.NativeTotals([]p.Account{a}, false, time.Date(2026, 9, 13, 0, 0, 0, 0, time.UTC))
	if out[0].PurchaseAmount.Status != "partial" {
		t.Fatal("duplicate KRW must be partial", out)
	}
	t.Logf("KRW status=%s USD status=%s USD amount=%v", out[0].PurchaseAmount.Status, out[1].PurchaseAmount.Status, out[1].PurchaseAmount.Amount)
	if out[1].PurchaseAmount.Status != "available" || out[1].PurchaseAmount.Amount == nil || *out[1].PurchaseAmount.Amount != "0" {
		t.Fatal("known KRW-only duplicate contaminated verified empty USD")
	}
}
func TestReviewN13CurrencyCompletenessControls(t *testing.T) {
	at := time.Date(2026, 9, 13, 0, 0, 0, 0, time.UTC)
	a := p.Account{NativeCoverage: n13SourceCoverage(), Holdings: []p.Holding{{Market: "kr", Symbol: "005930", Currency: "KRW", Quantity: 1, AveragePrice: 10, CurrentPrice: 11}}}
	out := p.NativeTotals([]p.Account{a}, false, at)
	if out[0].PurchaseAmount.Amount == nil || *out[0].PurchaseAmount.Amount != "10" || out[1].PurchaseAmount.Amount == nil || *out[1].PurchaseAmount.Amount != "0" {
		t.Fatal(out)
	}
	a.Holdings[0].Currency = "UNKNOWN"
	out = p.NativeTotals([]p.Account{a}, false, at)
	if out[0].PurchaseAmount.Status != "partial" || out[1].PurchaseAmount.Status != "partial" {
		t.Fatal("unknown currency must close both", out)
	}
	out = p.NativeTotals(nil, true, at)
	if out[0].PurchaseAmount.Amount != nil || out[1].PurchaseAmount.Amount != nil {
		t.Fatal("unknown account must close both", out)
	}
}

func TestN13U1RegistrationFailurePreventsCollection(t *testing.T) {
	now := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	for _, mode := range []string{"changed", "write_failure"} {
		root := t.TempDir()
		store := p.NewStore(root)
		source := &automationFixtureSource{}
		if mode == "changed" {
			if err := store.PrepareCaptureDay("2026-07-15", []string{"other"}, now); err != nil {
				t.Fatal(err)
			}
		} else {
			dir := filepath.Join(root, "portfolio", "automation")
			if err := os.MkdirAll(dir, 0750); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(dir, "days"), []byte("blocked-directory"), 0600); err != nil {
				t.Fatal(err)
			}
		}
		svc := p.NewService([]p.Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
		deps := &Deps{DataRoot: root, PortfolioSnapshots: store, PortfolioRefresh: p.NewRefreshCoordinator(svc, p.NewOverviewStore(root), func() time.Time { return now })}
		err := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now}).RunOnce(context.Background())
		if err == nil || source.callCount() != 0 {
			t.Fatalf("%s err=%v sourceCalls=%d", mode, err, source.callCount())
		}
		if mode == "changed" && err.Error() != "registration_changed" {
			t.Fatal(err)
		}
	}
}

func TestN13U8DuplicateKnownCurrencySymmetryAndMixedAmounts(t *testing.T) {
	at := time.Date(2026, 9, 13, 0, 0, 0, 0, time.UTC)
	kr := p.Holding{Market: "kr", Symbol: "005930", Currency: "KRW", Quantity: 2, AveragePrice: 10, CurrentPrice: 11}
	us := p.Holding{Market: "us", Symbol: "AAPL", Currency: "USD", Quantity: 3, AveragePrice: 20, CurrentPrice: 21}
	for _, rows := range [][]p.Holding{{kr, kr, us}, {us, us, kr}} {
		out := p.NativeTotals([]p.Account{{NativeCoverage: n13SourceCoverage(), Holdings: rows}}, false, at)
		bad, good, amount := 0, 1, "60"
		if rows[0].Currency == "USD" {
			bad, good, amount = 1, 0, "20"
		}
		if out[bad].PurchaseAmount.Amount != nil || out[bad].EvaluationAmount.Amount != nil || out[good].PurchaseAmount.Amount == nil || *out[good].PurchaseAmount.Amount != amount || out[good].EvaluationAmount.Status != "available" {
			t.Fatal(out)
		}
	}
}
