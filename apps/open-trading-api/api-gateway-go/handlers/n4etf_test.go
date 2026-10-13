package handlers

// Synthetic boundary fixtures below prove preservation and blocking, not tax law.
// Official examples are separately replayed with pinned checked-in source hashes.
import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kiwoom"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

func TestN4ETFProjectionGatePriorityAndRawIndependence(t *testing.T) {
	for _, venue := range []string{"J", "UN"} {
		for _, scenario := range []string{"fresh", "price_missing", "quote_stale", "unclassified", "domestic_foreign_asset"} {
			t.Run(venue+"/"+scenario, func(t *testing.T) {
				holding := portfoliomodel.Holding{Market: "kr", Symbol: "069500", Name: "비과세처럼 보이는 합성 ETF", ListingBoard: "KOSPI", InstrumentType: "ETF", Currency: "KRW", Quantity: 10, AveragePrice: 10000, PurchaseAmount: 100000, EvaluationAmount: 110000}
				if scenario == "unclassified" {
					holding.ListingBoard = ""
				}
				if scenario == "domestic_foreign_asset" {
					holding.Name = "합성 미국 지수 ETF"
				}
				deps, source, accountRef := pricingFixtureDepsWithHoldings(t, []portfoliomodel.Holding{holding})
				app := fiber.New()
				RegisterPortfolioPublic(app.Group("/api/portfolio"), deps)
				cache, err := deps.PortfolioOverview.Read(portfoliomodel.RefreshFastBalance)
				if err != nil {
					t.Fatal(err)
				}
				cache.Overview.Accounts[0].BrokerCommissionRates = []portfoliomodel.BrokerCommissionRate{{Market: "KR", Rate: "0.0003", ObservedAt: time.Now().UTC()}}
				cache.Overview.Accounts[0].Transactions = []portfoliomodel.Transaction{{ID: "synthetic-A", Symbol: holding.Symbol, TaxBasisEvidence: portfoliomodel.PreserveRawTaxEvidence("kiwoom", "kt00015", "txon_base_pric", map[string]any{"txon_base_pric": "-001.2300"}, time.Now().UTC())}}
				cache.Mode = portfoliomodel.RefreshDailyFull
				cache.CompletedAt = cache.CompletedAt.Add(time.Nanosecond)
				if err := deps.PortfolioOverview.Write(cache); err != nil {
					t.Fatal(err)
				}
				revision, _ := deps.PricingSettings.Revision(accountRef)
				for rawChange := 0; rawChange < 2; rawChange++ {
					// Latest reads coordinator memory. Restart from the offline
					// daily_full file, then prove the handler's actual input changed.
					deps.PortfolioRefresh = portfoliomodel.NewRefreshCoordinator(deps.Portfolio, deps.PortfolioOverview, time.Now)
					actual, found := deps.PortfolioRefresh.Latest()
					if !found || actual.Mode != portfoliomodel.RefreshDailyFull || len(actual.Overview.Accounts) != 1 {
						t.Fatalf("handler did not acquire daily_full cache: %#v", actual)
					}
					account := actual.Overview.Accounts[0]
					if account.AccountRef != accountRef || !reflect.DeepEqual(account.BrokerCommissionRates, cache.Overview.Accounts[0].BrokerCommissionRates) || !reflect.DeepEqual(account.Transactions, cache.Overview.Accounts[0].Transactions) {
						t.Fatalf("handler cache does not contain changed evidence: %#v", account)
					}
					wantRaw := "-001.2300"
					if rawChange == 1 {
						wantRaw = "0"
					}
					if len(account.BrokerCommissionRates) != 1 || account.BrokerCommissionRates[0].Rate != "0.0003" || len(account.Transactions) != 1 || account.Transactions[0].TaxBasisEvidence.RawValue == nil || *account.Transactions[0].TaxBasisEvidence.RawValue != wantRaw {
						t.Fatalf("synthetic observation was not installed: %#v", account)
					}
					quotedAt := time.Now().UTC()
					if scenario == "quote_stale" {
						quotedAt = quotedAt.Add(-time.Hour)
					}
					prices := []any{}
					if scenario != "price_missing" {
						prices = append(prices, map[string]any{"market": "kr", "symbol": holding.Symbol, "price": "11000", "quoted_at": quotedAt.Format(time.RFC3339Nano)})
					}
					request, _ := json.Marshal(map[string]any{"account_ref": accountRef, "venue_axis": venue, "prices": prices, "pricing_revision_seen": "previous-policy"})
					response, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/portfolio/projection", strings.NewReader(string(request))))
					if err != nil {
						t.Fatal(err)
					}
					body, _ := io.ReadAll(response.Body)
					response.Body.Close()
					if response.StatusCode != 200 {
						t.Fatalf("status=%d body=%s", response.StatusCode, body)
					}
					var envelope struct {
						Data projectionResponse `json:"data"`
					}
					if err := json.Unmarshal(body, &envelope); err != nil {
						t.Fatal(err)
					}
					want := "etf_tax_evidence_unavailable"
					switch scenario {
					case "price_missing", "quote_stale":
						want = scenario
					case "unclassified":
						want = "instrument_unclassified"
					}
					if len(envelope.Data.Projections) != 1 {
						t.Fatalf("rows=%s", body)
					}
					row := envelope.Data.Projections[0]
					if row.Status != "unavailable" || row.Reason != want || row.ProjectedAfterCostReturnPct != nil || row.Components == nil || len(row.Components) != 0 || envelope.Data.PricingRevision != revision {
						t.Fatalf("BLOCK/priority/revision=%s", body)
					}
					// A different raw value/time cannot alter policy revision or establish tax eligibility.
					cache.Overview.Accounts[0].Transactions[0].TaxBasisEvidence = portfoliomodel.PreserveRawTaxEvidence("kiwoom", "kt00015", "txon_base_pric", map[string]any{"txon_base_pric": "0"}, time.Now().UTC().Add(time.Second))
					if err := deps.PortfolioOverview.Write(cache); err != nil {
						t.Fatal(err)
					}
				}
				page := portfolioPageFromCache(deps.PortfolioSnapshots, cache, true, nil, time.Now().UTC())
				pageJSON, _ := json.Marshal(page)
				for _, forbidden := range []string{"tax_basis_evidence", "txon_base_pric", "transactions", "raw_value"} {
					if strings.Contains(string(pageJSON), forbidden) {
						t.Fatalf("public page leaked %s: %s", forbidden, pageJSON)
					}
				}
				if source.calls.Load() != 1 {
					t.Fatalf("pricing fetched broker: %d", source.calls.Load())
				}
			})
		}
	}
}

func n4AssertEvidence(t *testing.T, e *portfoliomodel.RawTaxEvidence, provider, selector, field string, row map[string]any, received time.Time) {
	t.Helper()
	if e == nil {
		t.Fatal("missing evidence")
	}
	wantPresence := "missing"
	var wantRaw *string
	if v, ok := row[field]; ok {
		if v == nil {
			wantPresence = "null"
		} else if raw, ok := v.(string); ok {
			wantPresence = "string"
			wantRaw = &raw
		} else {
			wantPresence = "invalid_type"
		}
	}
	if e.Provider != provider || e.Selector != selector || e.Field != field || e.Presence != wantPresence || !reflect.DeepEqual(e.RawValue, wantRaw) || !e.ObservedAt.Equal(received) || e.ObservedAt.Location() != time.UTC || e.BasisAt != nil || e.UnitStatus != "unknown" {
		t.Fatalf("evidence=%#v want=%s %#v", e, wantPresence, wantRaw)
	}
	payload, _ := json.Marshal(e)
	if strings.Contains(string(payload), "secret-invalid") {
		t.Fatalf("invalid JSON leaked: %s", payload)
	}
}
func TestN4ETFProductAndLedgerSyntheticPreservation(t *testing.T) {
	received := time.Date(2026, 9, 9, 10, 0, 0, 123456789, time.FixedZone("KST", 9*3600))
	inputs := []struct {
		name    string
		present bool
		value   any
	}{{"missing", false, nil}, {"null", true, nil}, {"empty", true, ""}, {"space", true, " "}, {"zero", true, "0"}, {"precision", true, "-001.2300"}, {"unknown", true, "?unknown"}, {"conflict", true, "비과세/보유기간과세"}, {"number", true, 1.23}, {"bool", true, false}, {"object", true, map[string]any{"secret-invalid": "x"}}, {"array", true, []any{"secret-invalid"}}}
	for _, input := range inputs {
		t.Run(input.name, func(t *testing.T) {
			for _, op := range []string{"snapshot", "instrument_detail", "nav"} {
				row := map[string]any{"hname": "synthetic ETF", "nav": "1.00"}
				if input.present {
					row["taxgubun"] = input.value
				}
				client := &replayLSProductClient{doc: map[string]any{"t1901OutBlock": row}}
				adapter := &productMarketDataAdapter{ls: client, now: func() time.Time { return received }}
				result, err := adapter.Fetch(context.Background(), ProductMarketDataRequest{Broker: "ls", Product: "etf", Operation: op, Symbol: "069500", Profile: "prod"})
				if err != nil {
					t.Fatal(err)
				}
				if client.calls != 1 || client.selector != "t1901" || result.Source.Provider != "ls" || result.Source.Selector != "t1901" || result.Payload.Fund == nil {
					t.Fatalf("adapter expanded/missed: %#v calls=%d", result, client.calls)
				}
				n4AssertEvidence(t, result.Payload.Fund.TaxEvidence, "ls", "t1901", "taxgubun", row, received)
				if op == "instrument_detail" && result.Payload.Instrument == nil {
					t.Fatal("LS detail lost Instrument")
				}
			}
			doc := map[string]any{"stk_nm": "synthetic ETF"}
			if input.present {
				doc["etftxon_type"] = input.value
			}
			client := &replayKiwoomProductClient{doc: doc}
			adapter := &productMarketDataAdapter{kiwoom: client, now: func() time.Time { return received }}
			result, err := adapter.Fetch(context.Background(), ProductMarketDataRequest{Broker: "kiwoom", Product: "etf", Operation: "instrument_detail", Symbol: "069500", Profile: "prod"})
			if err != nil {
				t.Fatal(err)
			}
			if client.calls != 1 || client.selector != "ka40002" || result.Payload.Fund == nil {
				t.Fatal("ka40002 call drift")
			}
			n4AssertEvidence(t, result.Payload.Fund.TaxEvidence, "kiwoom", "ka40002", "etftxon_type", doc, received)
			row := map[string]any{"trde_no": "synthetic-A", "stk_cd": "A069500", "trde_dt": "20260901", "proc_tm": "08:00:01", "trde_ocr_tp": "9"}
			if input.present {
				row["txon_base_pric"] = input.value
			}
			transactions, flows := kiwoomNormalizeTransactionsAt(map[string]any{"trst_ovrl_trde_prps_array": []any{row}}, received)
			if len(transactions) != 1 || len(flows) != 0 || transactions[0].ID != "synthetic-A" || transactions[0].Symbol != "069500" || transactions[0].OccurredAt.UTC().Format(time.RFC3339) != "2026-08-31T23:00:01Z" {
				t.Fatalf("transaction context=%#v", transactions)
			}
			n4AssertEvidence(t, transactions[0].TaxBasisEvidence, "kiwoom", "kt00015", "txon_base_pric", row, received)
		})
	}
	// Fields on other selectors/products cannot acquire ETF tax meaning.
	for _, tc := range []struct{ broker, product, op, block string }{{"kiwoom", "etf", "snapshot", ""}, {"kiwoom", "etf", "nav", ""}, {"ls", "etn", "snapshot", "t1101OutBlock"}, {"ls", "elw", "snapshot", "t1101OutBlock"}} {
		request := ProductMarketDataRequest{Broker: tc.broker, Product: tc.product, Operation: tc.op}
		doc := map[string]any{"taxgubun": "0", "etftxon_type": "비과세", tc.block: map[string]any{"taxgubun": "0"}}
		payload, err := normalizeProductMarketPayloadAt(request, doc, received)
		if err != nil {
			t.Fatal(err)
		}
		if payload.Fund != nil && payload.Fund.TaxEvidence != nil {
			t.Fatalf("tax evidence propagated: %#v", tc)
		}
	}
}

func TestN4ETFOfficialRawExamplesAndSourceHashes(t *testing.T) {
	payload, err := os.ReadFile("testdata/n4etf/official-responses.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Kind   string `json:"kind"`
		Frames []struct {
			Provider string         `json:"provider"`
			Selector string         `json:"selector"`
			Source   string         `json:"source"`
			SHA      string         `json:"source_sha256"`
			Location string         `json:"location"`
			Response map[string]any `json:"response"`
		} `json:"frames"`
	}
	if err := json.Unmarshal(payload, &fixture); err != nil {
		t.Fatal(err)
	}
	if fixture.Kind != "offline_unmodified_official_response_examples" || len(fixture.Frames) != 3 {
		t.Fatal("fixture provenance missing")
	}
	received := time.Date(2026, 9, 9, 1, 0, 0, 0, time.UTC)
	for _, frame := range fixture.Frames {
		t.Run(frame.Selector, func(t *testing.T) {
			source, err := os.ReadFile(filepath.Join("../../../..", frame.Source))
			if err != nil {
				t.Fatal(err)
			}
			digest := sha256.Sum256(source)
			if hex.EncodeToString(digest[:]) != frame.SHA || frame.Location == "" {
				t.Fatal("original source hash/location mismatch")
			}
			if frame.Selector == "kt00015" {
				transactions, _ := kiwoomNormalizeTransactionsAt(frame.Response, received)
				rows := firstArrayObjectsByKeys(frame.Response, "trst_ovrl_trde_prps_array")
				if len(rows) == 0 || len(transactions) != len(rows) {
					t.Fatal("original ledger rows missing")
				}
				for i, row := range rows {
					n4AssertEvidence(t, transactions[i].TaxBasisEvidence, "kiwoom", "kt00015", "txon_base_pric", row, received)
				}
				return
			}
			ops := []string{"instrument_detail"}
			if frame.Provider == "ls" {
				ops = []string{"snapshot", "instrument_detail", "nav"}
			}
			for _, op := range ops {
				result, err := normalizeProductMarketPayloadAt(ProductMarketDataRequest{Broker: frame.Provider, Product: "etf", Operation: op}, frame.Response, received)
				if err != nil {
					t.Fatal(err)
				}
				field := "etftxon_type"
				row := frame.Response
				if frame.Provider == "ls" {
					field = "taxgubun"
					row = asMap(row["t1901OutBlock"])
				}
				n4AssertEvidence(t, result.Fund.TaxEvidence, frame.Provider, frame.Selector, field, row, received)
			}
			t.Logf("source=%s sha=%s location=%s", frame.Source, frame.SHA, frame.Location)
		})
	}
}

func TestN4ETFLedgerExistingCallAndDiskRoundTrip(t *testing.T) {
	// Only an in-process fake server is reachable; no live Kiwoom credentials.
	requests := 0
	received := time.Date(2026, 9, 9, 10, 0, 0, 123456789, time.FixedZone("KST", 9*3600))
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			fmt.Fprint(w, `{"return_code":0,"token":"synthetic-token","expires_in":3600}`)
		case "/api/dostk/acnt":
			requests++
			if r.Header.Get("api-id") != "kt00015" {
				t.Errorf("new selector %s", r.Header.Get("api-id"))
			}
			fmt.Fprint(w, `{"return_code":0,"trst_ovrl_trde_prps_array":[{"trde_no":"synthetic-1","stk_cd":"A069500","trde_dt":"20260901","proc_tm":"090001","trde_ocr_tp":"9","txon_base_pric":"-001.2300"}]}`)
		default:
			t.Errorf("new API %s", r.URL.Path)
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	client := kiwoom.NewClient(&config.Config{KiwoomProdApp: "synthetic", KiwoomProdSec: "synthetic", KiwoomProdURL: server.URL})
	source := gatewayPortfolioSource{provider: "kiwoom", deps: &Deps{Kiwoom: client}, now: func() time.Time { return received }}
	transactions, _, err := source.fetchKiwoomTransactions(context.Background(), "20260806", "20260909")
	if err != nil {
		t.Fatal(err)
	}
	if requests != 1 || len(transactions) != 1 {
		t.Fatalf("ledger calls=%d transactions=%d", requests, len(transactions))
	}
	root := t.TempDir()
	store := portfoliomodel.NewOverviewStore(root)
	now := received.UTC()
	cache := portfoliomodel.OverviewCache{SchemaVersion: portfoliomodel.SchemaVersion, Mode: portfoliomodel.RefreshDailyFull, StartedAt: now, CompletedAt: now, NextRefreshAt: now.Add(time.Hour), Overview: portfoliomodel.Overview{SchemaVersion: portfoliomodel.SchemaVersion, Accounts: []portfoliomodel.Account{{Broker: "kiwoom", AccountRef: "synthetic-account-A", Transactions: transactions}, {Broker: "kiwoom", AccountRef: "synthetic-account-B", Transactions: []portfoliomodel.Transaction{}}}}}
	if err := store.Write(cache); err != nil {
		t.Fatal(err)
	}
	loaded, err := portfoliomodel.NewOverviewStore(root).Read(portfoliomodel.RefreshDailyFull)
	beforeJSON, _ := json.Marshal(cache)
	afterJSON, _ := json.Marshal(loaded)
	// A JSON timezone offset need not retain time.Location's internal name.
	// Compare the persisted representation and absolute transaction instant.
	if err != nil || string(beforeJSON) != string(afterJSON) || !transactions[0].OccurredAt.Equal(loaded.Overview.Accounts[0].Transactions[0].OccurredAt) {
		t.Fatalf("daily round trip=%#v %v", loaded, err)
	}
	n4AssertEvidence(t, loaded.Overview.Accounts[0].Transactions[0].TaxBasisEvidence, "kiwoom", "kt00015", "txon_base_pric", map[string]any{"txon_base_pric": "-001.2300"}, received)
}
