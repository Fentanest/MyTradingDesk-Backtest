package handlers

// Cross-language fixtures come from the real page owner and HTTP projection
// owner at an explicit clock. Golden renewal is an explicit logged command;
// ordinary validation never writes a fixture and keeps exact bytes mandatory.
import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	p "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func n13Stage3Golden(t *testing.T, name string, value any) {
	t.Helper()
	raw, e := json.MarshalIndent(value, "", "  ")
	if e != nil {
		t.Fatal(e)
	}
	raw = append(raw, '\n')
	path := filepath.Join("..", "..", "..", "..", "tests", "fixtures", "n13-stage3", name)
	expected, e := os.ReadFile(path)
	if e != nil || !bytes.Equal(raw, expected) {
		t.Logf("N13_GOLDEN_%s=%s", name, base64.StdEncoding.EncodeToString(raw))
		t.Fatalf("golden mismatch %s: %v", name, e)
	}
}
func n13GoldenCache(t *testing.T) (*Deps, p.OverviewCache, time.Time) {
	t.Helper()
	deps, _, _ := pricingFixtureDeps(t)
	cache, _ := deps.PortfolioRefresh.Latest()
	at := time.Date(2026, 9, 2, 20, 11, 0, 0, time.UTC)
	a := cache.Overview.Accounts[0]
	a.Broker = "kis"
	a.BrokerLabel = "한국투자"
	a.AsOf = at
	a.NativeCoverage = n13SourceCoverage()
	a.Cash = []p.CashBalance{{Currency: "KRW", Amount: 100}, {Currency: "USD", Amount: 25}}
	a.FlowCoverage = &p.FlowCoverage{Status: "unsupported"}
	a.ReturnAdjustment = "unadjusted"
	reference := "100.01"
	a.Holdings = []p.Holding{{Market: "us", Symbol: "AAPL", Name: "Apple", Exchange: "NAS", ListingBoard: "NASDAQ", InstrumentType: "stock", Currency: "USD", Quantity: 3, AveragePrice: 33.33, CurrentPrice: 33.333, PurchaseAmount: 100.01, EvaluationAmount: 99.999, ProfitLoss: .009, BrokerPurchaseAmount: &reference, BrokerProjectedCost: "0.02", BrokerProjectionPrice: "33.333", BrokerProjectionQuantity: "3", BrokerProjectionObservedAt: at, BrokerProjectionMode: "opaque_total"}}
	cache.Overview = p.Overview{SchemaVersion: 2, AsOf: at, Accounts: []p.Account{a}, Errors: []p.AccountError{}}
	cache.StartedAt = at
	cache.CompletedAt = at
	cache.NextRefreshAt = at.Add(time.Minute)
	if e := deps.PortfolioOverview.Write(cache); e != nil {
		t.Fatal(e)
	}
	deps.PortfolioRefresh = p.NewRefreshCoordinator(nil, deps.PortfolioOverview, nil)
	syncPricingKnownAccounts(deps)
	return deps, cache, at
}
func TestN13U8PageV3Golden(t *testing.T) {
	deps, cache, at := n13GoldenCache(t)
	page := portfolioPageFromCache(deps.PortfolioSnapshots, cache, true, nil, at)
	n13Stage3Golden(t, "page-v3.json", page)
}
func TestN13U8ProjectionV2GoldenActualHTTP(t *testing.T) {
	deps, cache, at := n13GoldenCache(t)
	ref := cache.Overview.Accounts[0].AccountRef
	quotedAt := at.Format(time.RFC3339Nano)
	request := projectionRequest{HoldingGeneration: portfolioOverviewGeneration(cache.Overview), VenueAxis: "UN", Accounts: []projectionAccountRequest{{ref, []projectionPriceRequest{{Market: "us", Symbol: "AAPL", Price: "33.333", QuotedAt: &quotedAt}}}}}
	raw, _ := json.Marshal(request)
	app := fiber.New()
	app.Post("/api/portfolio/projection", func(c *fiber.Ctx) error { return projectPortfolioCostsAt(c, deps, at) })
	r := httptest.NewRequest(http.MethodPost, "/api/portfolio/projection", bytes.NewReader(raw))
	r.Header.Set("Content-Type", "application/json")
	response, e := app.Test(r)
	if e != nil {
		t.Fatal(e)
	}
	defer response.Body.Close()
	var envelope struct {
		Data projectionResponse `json:"data"`
	}
	if e = json.NewDecoder(response.Body).Decode(&envelope); e != nil || response.StatusCode != 200 {
		t.Fatal(e, response.StatusCode)
	}
	n13Stage3Golden(t, "projection-v2.json", envelope.Data)
}
