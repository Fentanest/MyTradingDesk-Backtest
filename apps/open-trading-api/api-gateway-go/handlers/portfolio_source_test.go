package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
)

func TestKiwoomPortfolioCashUsesD2DepositAndNeverEstimatedAssets(t *testing.T) {
	balance := map[string]any{
		"acnt_evlt_remn_tot": map[string]any{
			"prsm_dpst_aset_amt": "9000000",
			"tot_evlt_amt":       "500000",
		},
	}
	_, summary := kiwoomNormalizeBalance(balance)
	if _, present := summary["deposit"]; present {
		t.Fatalf("kt00018 estimated assets leaked into cash: %#v", summary)
	}

	cash, state := kiwoomPortfolioKRWCash(map[string]any{
		"d2_entra":           "000000001250000",
		"prsm_dpst_aset_amt": "999999999999999",
	})
	if state != portfolioCashActual || cash != 1_250_000 {
		t.Fatalf("kt00001 cash = %v, %q", cash, state)
	}
	if cash, state = kiwoomPortfolioKRWCash(map[string]any{"d2_entra": "0"}); state != portfolioCashActual || cash != 0 {
		t.Fatalf("actual zero d2_entra rejected: %v, %q", cash, state)
	}
	for _, raw := range []map[string]any{{}, {"d2_entra": ""}, {"d2_entra": "not-a-number"}} {
		cash, state = kiwoomPortfolioKRWCash(raw)
		if state == portfolioCashActual || cash != 0 {
			t.Fatalf("missing/invalid d2_entra accepted: %#v -> %v, %q", raw, cash, state)
		}
	}
}

func TestKiwoomPortfolioLiabilityFieldsFailClosed(t *testing.T) {
	zero := map[string]any{
		"tot_loan_amt": "0", "tot_crd_loan_amt": "0", "tot_crd_ls_amt": "0",
		"ch_uncla_tot": "0", "int_npay_amt_tot": "0", "etc_loan_tot": "0",
		"loan_sum": "0", "ls_sum": "0", "loan_remn_evlt_amt": "0",
		"dpst_grntl_remn": "0", "sell_grntl_remn": "0",
	}
	if fields := kiwoomPortfolioLiabilities(zero, zero); len(fields) != 0 {
		t.Fatalf("zero liabilities rejected: %#v", fields)
	}
	for _, field := range []string{"tot_loan_amt", "ch_uncla_tot", "loan_sum", "ls_sum", "dpst_grntl_remn"} {
		balance := cloneAnyMap(zero)
		deposit := cloneAnyMap(zero)
		if field == "tot_loan_amt" {
			balance[field] = "1"
		} else {
			deposit[field] = "1"
		}
		if fields := kiwoomPortfolioLiabilities(balance, deposit); !reflect.DeepEqual(fields, []string{field}) {
			t.Fatalf("%s liability fields = %#v", field, fields)
		}
	}
}

func TestLSGrossPortfolioBalanceUsesSunamt1AndExcludesChargeOneValuation(t *testing.T) {
	gross := map[string]any{
		"t0424OutBlock": map[string]any{"sunamt": 9_999_999, "sunamt1": 800_000, "tappamt": 150_600},
		"t0424OutBlock1": []any{map[string]any{
			"expcode": "005930", "janqty": 2, "pamt": 60_000, "price": 75_300,
			"appamt": 150_600, "sinamt": 0, "sininter": 0,
		}},
	}
	netProjection := map[string]any{
		"t0424OutBlock": map[string]any{"sunamt": 950_283, "sunamt1": 800_000, "tappamt": 150_283},
		"t0424OutBlock1": []any{map[string]any{
			"expcode": "005930", "janqty": 2, "pamt": 60_000, "price": 75_300,
			"appamt": 150_283, "fee": 17, "tax": 300, "sinamt": 0, "sininter": 0,
		}},
	}
	holdings, summary := lsNormalizePortfolioBalance(gross, netProjection)
	if summary["deposit"] != int64(800_000) || summary["total_eval"] != int64(950_600) {
		t.Fatalf("LS gross NAV summary = %#v", summary)
	}
	if len(holdings) != 1 || holdings[0]["eval_amount"] != int64(150_600) {
		t.Fatalf("LS charge=1 valuation leaked into NAV: %#v", holdings)
	}
	if holdings[0]["projected_sale_cost"] != int64(317) {
		t.Fatalf("LS projection cost = %#v", holdings[0]["projected_sale_cost"])
	}
	for _, charge := range []string{"0", "1"} {
		request := lsPortfolioBalanceRequest("account", "password", charge)
		block := request["t0424InBlock"].(map[string]any)
		if block["charge"] != charge {
			t.Fatalf("LS request charge=%v, want %s", block["charge"], charge)
		}
	}
	_, missingSummary := lsNormalizePortfolioBalance(map[string]any{"t0424OutBlock": map[string]any{"sunamt": 999_999}}, nil)
	if _, present := missingSummary["deposit"]; present || missingSummary["cash_state"] != "missing" {
		t.Fatalf("missing sunamt1 became zero cash: %#v", missingSummary)
	}
	duplicateProjection := cloneAnyMap(netProjection)
	duplicateProjection["t0424OutBlock1"] = []any{
		netProjection["t0424OutBlock1"].([]any)[0],
		netProjection["t0424OutBlock1"].([]any)[0],
	}
	duplicateHoldings, _ := lsNormalizePortfolioBalance(gross, duplicateProjection)
	if _, present := duplicateHoldings[0]["projected_sale_cost"]; present {
		t.Fatalf("ambiguous LS projection was accepted: %#v", duplicateHoldings)
	}
}

func TestTossBuyingPowerIsLabeledPortfolioCash(t *testing.T) {
	account := basePortfolioAccount("toss", time.Date(2026, 9, 5, 0, 0, 0, 0, time.UTC))
	setPortfolioHoldingsCoverage(&account, "KRW", true)
	setPortfolioHoldingsCoverage(&account, "USD", true)
	applyTossPortfolioCashPolicy(&account, "KRW", 123456, nil)
	applyTossPortfolioCashPolicy(&account, "USD", 12.34, nil)
	finalizePortfolioNativeCoverage(&account)
	if len(account.Cash) != 2 || account.Cash[0].Amount != 123456 || account.Cash[1].Amount != 12.34 || account.NativeCoverage[0].CashBasis != "toss_krw_buying_power" || account.NativeCoverage[1].CashBasis != "toss_usd_buying_power" || account.NativeCoverage[0].CashStatus != "complete" || account.NativeCoverage[1].CashStatus != "complete" {
		t.Fatalf("Toss buying power not labeled: %#v", account)
	}
	if account.ValuationStatus != "complete" {
		t.Fatalf("Toss valuation status = %q", account.ValuationStatus)
	}
	missingUSD := basePortfolioAccount("toss", account.AsOf)
	setPortfolioHoldingsCoverage(&missingUSD, "KRW", true)
	setPortfolioHoldingsCoverage(&missingUSD, "USD", true)
	applyTossPortfolioCashPolicy(&missingUSD, "KRW", 123456, nil)
	applyTossPortfolioCashPolicy(&missingUSD, "USD", 0, fmt.Errorf("USD buying power request failed"))
	finalizePortfolioNativeCoverage(&missingUSD)
	if missingUSD.ValuationStatus != "partial" || len(missingUSD.Cash) != 1 || missingUSD.NativeCoverage[1].CashStatus != "unavailable" || !reflect.DeepEqual(missingUSD.Warnings, []string{"USD buying power unavailable: USD buying power request failed"}) {
		t.Fatalf("Toss USD cash gap was not partial: %#v", missingUSD)
	}
	failed := basePortfolioAccount("toss", account.AsOf)
	applyTossPortfolioCashPolicy(&failed, "KRW", 0, fmt.Errorf("KRW buying power request failed"))
	if failed.ValuationStatus != "partial" || len(failed.Cash) != 0 || len(failed.Warnings) != 1 {
		t.Fatalf("Toss failed cash lookup = %#v", failed)
	}
}

func TestPortfolioCatalogClassifiesOnlyExactStockETFETNPairs(t *testing.T) {
	fixtures := []struct {
		symbol     Symbol
		board      string
		instrument string
	}{
		{Symbol{Market: "KOSPI", ETFGubun: "0", SecurityGroup: "01"}, "KOSPI", "stock"},
		{Symbol{Market: "KOSDAQ", ETFGubun: "1", SecurityGroup: "08"}, "KOSDAQ", "ETF"},
		{Symbol{Market: "KOSPI", ETFGubun: "2", SecurityGroup: "15"}, "KOSPI", "ETN"},
		{Symbol{Market: "KOSPI", ETFGubun: "0", SecurityGroup: "06"}, "KOSPI", ""},
		{Symbol{Market: "KONEX", ETFGubun: "0", SecurityGroup: "01"}, "", ""},
	}
	for _, fixture := range fixtures {
		board, instrument := normalizePortfolioCatalogSymbol(fixture.symbol)
		if board != fixture.board || instrument != fixture.instrument {
			t.Fatalf("symbol=%#v -> %q/%q", fixture.symbol, board, instrument)
		}
	}
}

func TestPortfolioCatalogSpecialFiftyRemainUnavailable(t *testing.T) {
	payload, err := os.ReadFile("testdata/pricing-catalog-special-50.json")
	if err != nil {
		t.Fatal(err)
	}
	var symbols []Symbol
	if err := json.Unmarshal(payload, &symbols); err != nil {
		t.Fatal(err)
	}
	if len(symbols) != 50 {
		t.Fatalf("special fixture rows=%d", len(symbols))
	}
	for _, symbol := range symbols {
		board, instrument := normalizePortfolioCatalogSymbol(symbol)
		if board == "" || instrument != "" {
			t.Fatalf("special symbol was guessed or lost board: %#v -> %q/%q", symbol, board, instrument)
		}
	}
}

func TestTossBrokerProjectionUsesExactAmountAfterCostDifference(t *testing.T) {
	at := time.Date(2026, 9, 5, 1, 2, 3, 0, time.UTC)
	holding := portfolioTossHolding(map[string]any{
		"symbol": "AAPL", "name": "Apple", "marketCountry": "US", "currency": "USD",
		"quantity": "10", "lastPrice": "178.5", "averagePurchasePrice": "155.3",
		"marketValue": map[string]any{"purchaseAmount": "1553", "amount": "1785", "amountAfterCost": "1771.43"},
		"profitLoss":  map[string]any{"amount": "232"},
	}, at)
	if holding.BrokerProjectedCost != "13.57" || holding.BrokerProjectionPrice != "178.5" || holding.BrokerProjectionQuantity != "10" || holding.BrokerProjectionMode != "opaque_total" || !holding.BrokerProjectionObservedAt.Equal(at) {
		t.Fatalf("Toss projection=%#v", holding)
	}
}

func TestTossFastBalanceUsesOfficialBuyingPowerCash(t *testing.T) {
	var mu sync.Mutex
	paths := []string{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		mu.Lock()
		paths = append(paths, request.URL.Path)
		mu.Unlock()
		w.Header().Set("Content-Type", "application/json")
		switch request.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
		case "/api/v1/accounts":
			_, _ = w.Write([]byte(`{"result":[{"accountNo":"fixture-account","accountSeq":1,"accountType":"BROKERAGE"}]}`))
		case "/api/v1/holdings":
			_, _ = w.Write([]byte(`{"result":{"items":[{"symbol":"005930","name":"삼성전자","marketCountry":"KR","currency":"KRW","quantity":"10","lastPrice":"100000","averagePurchasePrice":"90000","marketValue":{"purchaseAmount":"900000","amount":"1000000","amountAfterCost":"997800"},"profitLoss":{"amount":"100000"}}]}}`))
		case "/api/v1/commissions":
			_, _ = w.Write([]byte(`{"result":[{"marketCountry":"KR","commissionRate":"0.00015","startDate":"2026-01-01","endDate":null},{"marketCountry":"US","commissionRate":"0.001","startDate":null,"endDate":null}]}`))
		case "/api/v1/buying-power":
			switch request.URL.Query().Get("currency") {
			case "KRW":
				_, _ = w.Write([]byte(`{"result":{"currency":"KRW","cashBuyingPower":"250000"}}`))
			case "USD":
				_, _ = w.Write([]byte(`{"result":{"currency":"USD","cashBuyingPower":"12.34"}}`))
			default:
				t.Errorf("wrong buying-power currency: %s", request.URL.RawQuery)
			}
		default:
			t.Fatalf("unexpected Toss fast_balance path: %s", request.URL.Path)
		}
	}))
	defer server.Close()
	cfg := &config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL}
	source := gatewayPortfolioSource{provider: "toss", deps: &Deps{Auth: auth.NewManager(cfg), Toss: toss.NewClient(cfg), DataRoot: t.TempDir()}}
	result, err := source.fetchToss(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if len(result.Account.Cash) != 2 || result.Account.Cash[0].Amount != 250000 || result.Account.Cash[1].Amount != 12.34 || result.Account.ValuationStatus != "complete" || len(result.Account.BrokerCommissionRates) != 2 {
		t.Fatalf("Toss account=%#v", result.Account)
	}
	mu.Lock()
	defer mu.Unlock()
	if !reflect.DeepEqual(paths, []string{"/oauth2/token", "/api/v1/accounts", "/api/v1/holdings", "/api/v1/commissions", "/api/v1/buying-power", "/api/v1/buying-power"}) {
		t.Fatalf("Toss fast_balance calls=%v", paths)
	}
}

func TestTossCashCoverageControlsSnapshotForEmptyAndSoldHoldings(t *testing.T) {
	for _, tc := range []struct {
		name       string
		holdings   string
		usdFailure bool
		usdAmount  string
		wantStatus string
	}{
		{name: "USD cash only lookup failed", holdings: `[]`, usdFailure: true, wantStatus: "partial"},
		{name: "US shares sold lookup failed", holdings: `[{"symbol":"FIXTURE","marketCountry":"US","currency":"USD","quantity":"0","lastPrice":"1","averagePurchasePrice":"1","marketValue":{"amount":"0"}}]`, usdFailure: true, wantStatus: "partial"},
		{name: "both currencies available without holdings", holdings: `[]`, wantStatus: "complete"},
		{name: "both currencies available after sale", holdings: `[{"symbol":"FIXTURE","marketCountry":"US","currency":"USD","quantity":"0","lastPrice":"1","averagePurchasePrice":"1","marketValue":{"amount":"0"}}]`, wantStatus: "complete"},
		{name: "actual zero USD cash", holdings: `[]`, usdAmount: "0", wantStatus: "complete"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			calls := []string{}
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
				w.Header().Set("Content-Type", "application/json")
				switch request.URL.Path {
				case "/oauth2/token":
					_, _ = w.Write([]byte(`{"access_token":"fixture","expires_in":3600}`))
				case "/api/v1/accounts":
					_, _ = w.Write([]byte(`{"result":[{"accountNo":"fixture","accountSeq":1,"accountType":"BROKERAGE"}]}`))
				case "/api/v1/holdings":
					_, _ = w.Write([]byte(`{"result":{"items":` + tc.holdings + `}}`))
				case "/api/v1/commissions":
					_, _ = w.Write([]byte(`{"result":[]}`))
				case "/api/v1/buying-power":
					currency := request.URL.Query().Get("currency")
					calls = append(calls, currency)
					if currency == "USD" && tc.usdFailure {
						w.WriteHeader(http.StatusServiceUnavailable)
						_, _ = w.Write([]byte(`{"message":"private upstream detail"}`))
					} else if currency == "KRW" {
						_, _ = w.Write([]byte(`{"result":{"currency":"KRW","cashBuyingPower":"250000"}}`))
					} else if currency == "USD" {
						amount := tc.usdAmount
						if amount == "" {
							amount = "100.25"
						}
						_, _ = w.Write([]byte(`{"result":{"currency":"USD","cashBuyingPower":"` + amount + `"}}`))
					} else {
						t.Errorf("unexpected currency %q", currency)
					}
				default:
					t.Errorf("unexpected path %q", request.URL.Path)
				}
			}))
			defer server.Close()
			cfg := &config.Config{TossProdAppKey: "fixture", TossProdSecretKey: "fixture", TossProdURL: server.URL}
			source := gatewayPortfolioSource{provider: "toss", deps: &Deps{Auth: auth.NewManager(cfg), Toss: toss.NewClient(cfg), DataRoot: t.TempDir()}}
			result, err := source.fetchToss(context.Background())
			if err != nil {
				t.Fatal(err)
			}
			account := result.Account
			if !reflect.DeepEqual(calls, []string{"KRW", "USD"}) || account.ValuationStatus != tc.wantStatus || account.NativeCoverage[0].CashStatus != "complete" {
				t.Fatalf("calls=%v status=%q coverage=%#v", calls, account.ValuationStatus, account.NativeCoverage)
			}
			plan := portfoliomodel.EvaluationPlan{Eligible: true, Status: "final", LogicalDate: "2026-09-02"}
			snapshots, failures := portfoliomodel.BuildSnapshots(portfoliomodel.Overview{Accounts: []portfoliomodel.Account{account}}, plan, portfoliomodel.ExchangeRate{MidRate: 1400})
			if tc.usdFailure {
				if account.NativeCoverage[1].CashStatus != "unavailable" || len(account.Cash) != 1 || len(snapshots) != 0 || len(failures) != 1 || failures[0].ErrorClass != "partial_valuation" || len(account.Warnings) == 0 || account.Warnings[len(account.Warnings)-1] != "USD buying power unavailable: USD buying power request failed" {
					t.Fatalf("unavailable USD cash status=%q cash=%#v snapshots=%#v failures=%#v warnings=%#v", account.NativeCoverage[1].CashStatus, account.Cash, snapshots, failures, account.Warnings)
				}
			} else if account.NativeCoverage[1].CashStatus != "complete" || len(account.Cash) != 2 || (tc.usdAmount == "0" && account.Cash[1].Amount != 0) || (tc.usdAmount != "0" && account.Cash[1].Amount != 100.25) || len(snapshots) != 3 || len(failures) != 0 {
				t.Fatalf("complete USD cash status=%q cash=%#v snapshots=%#v failures=%#v", account.NativeCoverage[1].CashStatus, account.Cash, snapshots, failures)
			} else {
				wantGlobal := float64(390350)
				if tc.usdAmount == "0" {
					wantGlobal = 250000
				}
				for _, snapshot := range snapshots {
					if snapshot.Scope == "global" && snapshot.NAVKRW != wantGlobal {
						t.Fatalf("global NAV=%v, want %v", snapshot.NAVKRW, wantGlobal)
					}
				}
			}
		})
	}
}

func cloneAnyMap(in map[string]any) map[string]any {
	out := make(map[string]any, len(in))
	for key, value := range in {
		out[key] = value
	}
	return out
}

func TestPortfolioBrokerCashNormalizersUseDocumentedCurrencyFields(t *testing.T) {
	kis := map[string]any{"output2": []any{
		map[string]any{"crcy_cd": "JPY", "frcr_dncl_amt_2": "12"},
		map[string]any{"crcy_cd": "USD", "frcr_dncl_amt_2": "1,234.56", "tot_asst_amt": "999999"},
	}}
	amount, ok := portfolioKISUSDCash(kis)
	if !ok || amount != 1234.56 {
		t.Fatalf("KIS USD cash = %v, %v", amount, ok)
	}

	ls := map[string]any{"COSOQ00201OutBlock3": []any{
		map[string]any{"CrcyCode": "USD", "FcurrDps": "45.6700", "FcurrOrdAbleAmt": "999"},
	}}
	amount, ok = portfolioLSUSDCash(ls)
	if !ok || amount != 45.67 {
		t.Fatalf("LS USD cash = %v, %v", amount, ok)
	}
}

func TestPortfolioBrokerCashNormalizersDoNotInferMissingCashFromTotals(t *testing.T) {
	if amount, ok := portfolioKISUSDCash(map[string]any{"output3": map[string]any{"tot_asst_amt": "999999"}}); ok || amount != 0 {
		t.Fatalf("KIS cash was inferred from total assets: %v, %v", amount, ok)
	}
	if amount, ok := portfolioLSUSDCash(map[string]any{"COSOQ00201OutBlock2": map[string]any{"DpsConvEvalAmt": 999999}}); ok || amount != 0 {
		t.Fatalf("LS cash was inferred from converted totals: %v, %v", amount, ok)
	}
	if amount, ok := portfolioKISUSDCash(map[string]any{"output2": []any{map[string]any{"crcy_cd": "USD", "tot_asst_amt": "999999"}}}); ok || amount != 0 {
		t.Fatalf("KIS missing documented cash field became zero cash: %v, %v", amount, ok)
	}
	if amount, ok := portfolioLSUSDCash(map[string]any{"COSOQ00201OutBlock3": []any{map[string]any{"CrcyCode": "USD", "FcurrOrdAbleAmt": "999"}}}); ok || amount != 0 {
		t.Fatalf("LS missing documented cash field became zero cash: %v, %v", amount, ok)
	}
}

func TestPortfolioRequiredCashFieldDistinguishesRealZeroFromMissingOrInvalid(t *testing.T) {
	if amount, ok := portfolioRequiredNumber(map[string]any{"cashBuyingPower": "0"}, "cashBuyingPower"); !ok || amount != 0 {
		t.Fatalf("documented zero cash rejected: %v, %v", amount, ok)
	}
	for _, row := range []map[string]any{{}, {"cashBuyingPower": ""}, {"cashBuyingPower": "NaN"}} {
		if amount, ok := portfolioRequiredNumber(row, "cashBuyingPower"); ok || amount != 0 {
			t.Fatalf("missing/invalid cash accepted: %#v -> %v, %v", row, amount, ok)
		}
	}
}
