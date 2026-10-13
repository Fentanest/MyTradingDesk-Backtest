package handlers

// Broker transport adapters for the Fiber-free portfolio model.
//
// Each configured production account is a separate Source and the service fans
// them out concurrently. Existing broker clients and normalizers are reused;
// no second credential/token transport is introduced. An overseas holding or
// cash leg failure marks valuation partial so it cannot be snapshotted. N4
// establishes the corrected NAV basis: Kiwoom cash is kt00001(qry_tp=3)
// d2_entra rather than estimated total assets; LS NAV uses the charge=0 gross
// t0424 response and sunamt1 while charge=1 is projection-only. Toss KRW/USD
// buying power is an explicitly labeled orderable-cash proxy, not withdrawable
// or settled cash; it changes the Toss NAV basis from the prior partial state.
// Reverse-derived cash and fee-net LS valuations remain excluded. Only Kiwoom
// kt00015 has an implemented external cash-flow capability; it runs only in daily_full. Page-entry fast_balance is
// the four approved Kiwoom balance TRs and never paginates kt00015. KIS calls
// use the exact portfolio_read origin rather than manual.

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"math/big"
	"net/http"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

type gatewayPortfolioSource struct {
	provider string
	deps     *Deps
	now      func() time.Time
}

func (source gatewayPortfolioSource) Broker() string { return source.provider }

func newGatewayPortfolioSources(deps *Deps) []portfoliomodel.Source {
	if deps == nil || deps.Auth == nil || deps.Auth.Config() == nil {
		return nil
	}
	configured := deps.Auth.Config().ConfiguredProviders()
	sources := make([]portfoliomodel.Source, 0, len(configured))
	for _, provider := range configured {
		if len(provider.Profiles) == 0 {
			continue
		}
		sources = append(sources, gatewayPortfolioSource{provider: provider.Provider, deps: deps})
	}
	return sources
}

func (source gatewayPortfolioSource) Fetch(ctx context.Context, request portfoliomodel.Request) (portfoliomodel.SourceAccount, error) {
	if source.deps == nil || source.deps.Auth == nil || source.deps.Auth.Config() == nil {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("config not loaded")
	}
	startDate, endDate := portfolioRequestDates(request)
	switch source.provider {
	case "kis":
		return source.fetchKIS(ctx, request.UserID)
	case "kiwoom":
		return source.fetchKiwoom(ctx, startDate, endDate, request.Mode == portfoliomodel.RefreshDailyFull)
	case "ls":
		return source.fetchLS(ctx)
	case "toss":
		return source.fetchToss(ctx)
	default:
		return portfoliomodel.SourceAccount{}, fmt.Errorf("unsupported portfolio broker %q", source.provider)
	}
}

func portfolioRequestDates(request portfoliomodel.Request) (string, string) {
	end := strings.ReplaceAll(strings.TrimSpace(request.DateTo), "-", "")
	start := strings.ReplaceAll(strings.TrimSpace(request.DateFrom), "-", "")
	if end == "" {
		end = time.Now().In(kstZone).Format("20060102")
	}
	if start == "" {
		parsed, err := time.ParseInLocation("20060102", end, kstZone)
		if err == nil {
			start = parsed.AddDate(0, 0, -35).Format("20060102")
		}
	}
	return start, end
}

func basePortfolioAccount(provider string, at time.Time) portfoliomodel.Account {
	return portfoliomodel.Account{
		BrokerLabel: brokerPortfolioLabel(provider), Profile: "prod", AsOf: at.UTC(),
		ValuationStatus: "complete", Cash: []portfoliomodel.CashBalance{},
		Holdings: []portfoliomodel.Holding{}, Transactions: []portfoliomodel.Transaction{},
		NativeCoverage: []portfoliomodel.NativeSourceCoverage{{Currency: "KRW", HoldingsStatus: "unavailable", CashStatus: "unavailable", CashBasis: portfolioNativeCashBasis(provider, "KRW"), AsOf: at.UTC()}, {Currency: "USD", HoldingsStatus: "unavailable", CashStatus: "unavailable", CashBasis: portfolioNativeCashBasis(provider, "USD"), AsOf: at.UTC()}},
		FlowCoverage:   &portfoliomodel.FlowCoverage{Status: "unsupported"},
		CashFlows:      []portfoliomodel.CashFlow{}, CashFlowCapability: "cashflow_unavailable",
		ReturnAdjustment: "unadjusted",
	}
}

func brokerPortfolioLabel(provider string) string {
	switch provider {
	case "kis":
		return "한국투자증권"
	case "kiwoom":
		return "키움증권"
	case "ls":
		return "LS증권"
	case "toss":
		return "토스증권"
	default:
		return provider
	}
}

func (source gatewayPortfolioSource) fetchKIS(ctx context.Context, userID string) (portfoliomodel.SourceAccount, error) {
	deps := source.deps
	cfg := deps.Auth.Config()
	if deps.KIS == nil {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("KIS credentials not configured")
	}
	accountNo, productCode := acctNumbers(cfg, "prod")
	if err := validateConfiguredAccount("prod", accountNo, productCode); err != nil {
		return portfoliomodel.SourceAccount{}, err
	}
	if strings.TrimSpace(userID) == "" {
		userID = "default"
	}
	at := source.observedNow()
	account := basePortfolioAccount("kis", at)
	raw, err := deps.KIS.Call(portfolioReadKISContext(ctx), userID, "prod", http.MethodGet,
		"/uapi/domestic-stock/v1/trading/inquire-balance", "TTTC8434R", kisBalanceParams(accountNo, productCode), nil)
	if err != nil {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("KIS domestic balance: %w", err)
	}
	holdings, _, err := balanceParts(raw)
	if err != nil {
		return portfoliomodel.SourceAccount{}, err
	}
	account.Holdings = append(account.Holdings, portfolioDomesticHoldings(holdings, at)...)
	enrichPortfolioDomesticHoldings(deps.DataRoot, account.Holdings)
	var domesticDoc map[string]any
	_ = json.Unmarshal(raw, &domesticDoc)
	setPortfolioHoldingsCoverage(&account, "KRW", portfolioHoldingRowsValid(domesticDoc, "output1", "hldg_qty"))
	if amount, state := portfolioKISKRWCash(domesticDoc); state == portfolioCashActual {
		account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: "KRW", Amount: amount})
	} else {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "KRW cash "+string(state))
	}

	overseasRaw, overseasErr := deps.KIS.Call(portfolioReadKISContext(ctx), userID, "prod", http.MethodGet,
		"/uapi/overseas-stock/v1/trading/inquire-balance", "TTTS3012R",
		map[string]string{"CANO": accountNo, "ACNT_PRDT_CD": productCode, "OVRS_EXCG_CD": "NASD", "TR_CRCY_CD": "USD", "CTX_AREA_FK200": "", "CTX_AREA_NK200": ""}, nil)
	if overseasErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "US holdings unavailable")
	} else {
		var overseas map[string]any
		if err := json.Unmarshal(overseasRaw, &overseas); err != nil {
			account.ValuationStatus = "partial"
			account.Warnings = append(account.Warnings, "US holdings decode failure")
		} else {
			account.Holdings = append(account.Holdings, portfolioOverseasHoldings(firstArrayObjectsByKeys(overseas, "output1"))...)
			setPortfolioHoldingsCoverage(&account, "USD", portfolioHoldingRowsValid(overseas, "output1", "ovrs_cblc_qty"))
		}
	}
	presentRaw, presentErr := deps.KIS.Call(portfolioReadKISContext(ctx), userID, "prod", http.MethodGet,
		"/uapi/overseas-stock/v1/trading/inquire-present-balance", "CTRP6504R",
		map[string]string{
			"CANO": accountNo, "ACNT_PRDT_CD": productCode, "WCRC_FRCR_DVSN_CD": "02",
			"NATN_CD": "000", "TR_MKET_CD": "00", "INQR_DVSN_CD": "00",
		}, nil)
	if presentErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "USD cash unavailable")
	} else {
		var present map[string]any
		if err := json.Unmarshal(presentRaw, &present); err != nil {
			account.ValuationStatus = "partial"
			account.Warnings = append(account.Warnings, "USD cash decode failure")
		} else if amount, ok := portfolioKISUSDCash(present); ok {
			account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: "USD", Amount: amount})
		} else {
			account.ValuationStatus = "partial"
			account.Warnings = append(account.Warnings, "USD cash field unavailable")
		}
	}
	finalizePortfolioNativeCoverage(&account)
	return portfoliomodel.SourceAccount{Identity: accountNo + "-" + productCode, Account: account}, nil
}

func (source gatewayPortfolioSource) fetchKiwoom(ctx context.Context, startDate, endDate string, includeLedger bool) (portfoliomodel.SourceAccount, error) {
	deps := source.deps
	cfg := deps.Auth.Config()
	if deps.Kiwoom == nil || !deps.Kiwoom.Available("prod") {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("kiwoom credentials not configured")
	}
	accountNo, productCode, err := cfg.KiwoomAccountFor("prod")
	if err != nil {
		return portfoliomodel.SourceAccount{}, err
	}
	at := source.observedNow()
	account := basePortfolioAccount("kiwoom", at)
	account.FlowCoverage = &portfoliomodel.FlowCoverage{Status: "not_requested"}
	_, domestic, err := deps.Kiwoom.Call(ctx, "prod", "/api/dostk/acnt", "kt00018", map[string]any{"qry_tp": "2", "dmst_stex_tp": "KRX"})
	if err != nil {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("kiwoom domestic balance: %w", err)
	}
	holdings, _ := kiwoomNormalizeBalance(domestic)
	setPortfolioHoldingsCoverage(&account, "KRW", portfolioHoldingRowsValid(domestic, "acnt_evlt_remn_indv_tot", "rmnd_qty"))
	account.Holdings = append(account.Holdings, portfolioDomesticHoldings(holdings, at)...)
	enrichPortfolioDomesticHoldings(deps.DataRoot, account.Holdings)
	_, deposit, depositErr := deps.Kiwoom.Call(ctx, "prod", "/api/dostk/acnt", "kt00001", map[string]any{"qry_tp": "3"})
	if depositErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "KRW cash unavailable")
	} else if amount, state := kiwoomPortfolioKRWCash(deposit); state == portfolioCashActual {
		account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: "KRW", Amount: amount})
	} else {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "KRW cash "+string(state))
	}
	if liabilities := kiwoomPortfolioLiabilities(domestic, deposit); len(liabilities) > 0 {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "liability_present:"+strings.Join(liabilities, ","))
	}
	_, overseas, overseasErr := deps.Kiwoom.Call(ctx, "prod", "/api/us/acnt", "ust21070", map[string]any{"stex_tp": "", "stk_cd": ""})
	if overseasErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "US holdings unavailable")
	} else {
		account.Holdings = append(account.Holdings, portfolioKiwoomOverseasHoldings(overseas)...)
		setPortfolioHoldingsCoverage(&account, "USD", portfolioHoldingRowsValid(overseas, "result_list", "poss_qty"))
	}
	_, overseasCash, cashErr := deps.Kiwoom.Call(ctx, "prod", "/api/us/acnt", "ust21160", map[string]any{})
	if cashErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "USD cash unavailable")
	} else if amount, ok := portfolioRequiredNumber(overseasCash, "d0_usd_fx_entr"); ok {
		account.Cash = append(account.Cash, portfoliomodel.CashBalance{
			Currency: "USD", Amount: amount,
		})
	} else {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "USD cash field unavailable")
	}
	if includeLedger {
		transactions, flows, txErr := source.fetchKiwoomTransactions(ctx, startDate, endDate)
		if txErr != nil {
			account.Warnings = append(account.Warnings, "cashflow_unavailable")
			account.FlowCoverage = &portfoliomodel.FlowCoverage{Status: "failed", From: portfolioHyphenDate(startDate), To: portfolioHyphenDate(endDate)}
		} else {
			account.Transactions = transactions
			account.CashFlows = flows
			account.CashFlowCapability = "transactions"
			account.FlowCoverage = &portfoliomodel.FlowCoverage{Status: "complete", From: portfolioHyphenDate(startDate), To: portfolioHyphenDate(endDate)}
			account.ReturnAdjustment = "adjusted"
		}
	}
	finalizePortfolioNativeCoverage(&account)
	return portfoliomodel.SourceAccount{Identity: accountNo + "-" + productCode, Account: account}, nil
}

func (source gatewayPortfolioSource) fetchKiwoomTransactions(ctx context.Context, startDate, endDate string) ([]portfoliomodel.Transaction, []portfoliomodel.CashFlow, error) {
	raw, err := fetchKiwoomLedgerPages(ctx, source.deps.Kiwoom, "prod", kiwoomLedgerRequest(startDate, endDate))
	if err != nil {
		return nil, nil, err
	}
	if !portfolioKiwoomFlowCoverageValid(raw) {
		return nil, nil, fmt.Errorf("kiwoom cashflow coverage invalid")
	}
	// Timestamp the completed existing ledger response; it does not establish
	// the field's tax-basis date or the completeness of acquisition history.
	receivedAt := time.Now().UTC()
	if source.now != nil {
		receivedAt = source.now().UTC()
	}
	transactions, flows := kiwoomNormalizeTransactionsAt(raw, receivedAt)
	return transactions, flows, nil
}

func (source gatewayPortfolioSource) fetchLS(ctx context.Context) (portfoliomodel.SourceAccount, error) {
	deps := source.deps
	if deps.LS == nil || !deps.LS.Available("prod") {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("LS credentials not configured")
	}
	accountNo, password, err := deps.Auth.Config().LSAccountFor("prod")
	if err != nil {
		return portfoliomodel.SourceAccount{}, err
	}
	at := source.observedNow()
	account := basePortfolioAccount("ls", at)
	_, domestic, err := deps.LS.Call(ctx, "prod", "/stock/accno", "t0424", lsPortfolioBalanceRequest(accountNo, password, "0"))
	if err != nil {
		return portfoliomodel.SourceAccount{}, portfolioLSError{portfolioLSDiagnostic("t0424", domestic, err)}
	}
	_, projected, projectionErr := deps.LS.Call(ctx, "prod", "/stock/accno", "t0424", lsPortfolioBalanceRequest(accountNo, password, "1"))
	holdings, _ := lsNormalizePortfolioBalance(domestic, projected)
	setPortfolioHoldingsCoverage(&account, "KRW", portfolioHoldingRowsValid(domestic, "t0424OutBlock1", "janqty"))
	account.Holdings = append(account.Holdings, portfolioDomesticHoldings(holdings, at)...)
	enrichPortfolioDomesticHoldings(deps.DataRoot, account.Holdings)
	if amount, state := portfolioCashValue(asMap(domestic["t0424OutBlock"]), "sunamt1"); state == portfolioCashActual {
		account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: "KRW", Amount: amount})
	} else {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "KRW cash "+string(state))
	}
	if projectionErr != nil {
		account.Warnings = append(account.Warnings, "domestic cost projection unavailable")
		account.Diagnostics = append(account.Diagnostics, portfolioLSDiagnostic("t0424", projected, projectionErr))
	}
	if liabilities := lsPortfolioLiabilities(domestic); len(liabilities) > 0 {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "liability_present:"+strings.Join(liabilities, ","))
	}
	_, overseas, overseasErr := deps.LS.Call(ctx, "prod", "/overseas-stock/accno", "COSOQ00201", map[string]any{"COSOQ00201InBlock1": map[string]any{
		"RecCnt": 1, "BaseDt": at.In(mustPortfolioET()).Format("20060102"), "CrcyCode": "ALL", "AstkBalTpCode": "00",
	}})
	if overseasErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, "US holdings unavailable")
		account.Diagnostics = append(account.Diagnostics, portfolioLSDiagnostic("COSOQ00201", overseas, overseasErr))
	} else {
		account.Holdings = append(account.Holdings, portfolioLSOverseasHoldings(overseas)...)
		setPortfolioHoldingsCoverage(&account, "USD", portfolioHoldingRowsValid(overseas, "COSOQ00201OutBlock4", "AstkBalQty"))
		if amount, ok := portfolioLSUSDCash(overseas); ok {
			account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: "USD", Amount: amount})
		} else {
			account.ValuationStatus = "partial"
			account.Warnings = append(account.Warnings, "USD cash field unavailable")
			account.Diagnostics = append(account.Diagnostics, portfolioLSDiagnostic("COSOQ00201", overseas, nil))
		}
	}
	finalizePortfolioNativeCoverage(&account)
	return portfoliomodel.SourceAccount{Identity: accountNo, Account: account}, nil
}

func (source gatewayPortfolioSource) fetchToss(ctx context.Context) (portfoliomodel.SourceAccount, error) {
	deps := source.deps
	if deps.Toss == nil || !deps.Toss.Available("prod") {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("toss credentials not configured")
	}
	identity, err := deps.Toss.Account(ctx, "prod")
	if err != nil {
		return portfoliomodel.SourceAccount{}, err
	}
	_, raw, err := deps.Toss.Call(ctx, "prod", http.MethodGet, "/api/v1/holdings", nil, true)
	if err != nil {
		return portfoliomodel.SourceAccount{}, fmt.Errorf("toss holdings: %w", err)
	}
	account := basePortfolioAccount("toss", source.observedNow())
	result := asMap(raw["result"])
	setPortfolioHoldingsCoverage(&account, "KRW", portfolioHoldingRowsValid(result, "items", "quantity"))
	setPortfolioHoldingsCoverage(&account, "USD", portfolioHoldingRowsValid(result, "items", "quantity"))
	for _, item := range asArray(result["items"]) {
		row := asMap(item)
		if row == nil {
			continue
		}
		holding := portfolioTossHolding(row, account.AsOf)
		if holding.Symbol != "" {
			account.Holdings = append(account.Holdings, holding)
		}
	}
	_, commissionsRaw, commissionsErr := deps.Toss.Call(ctx, "prod", http.MethodGet, "/api/v1/commissions", nil, true)
	if commissionsErr != nil {
		account.Warnings = append(account.Warnings, "broker commission schedule unavailable")
	} else {
		account.BrokerCommissionRates = tossPortfolioCommissionRates(commissionsRaw, account.AsOf)
		if len(account.BrokerCommissionRates) == 0 {
			account.Warnings = append(account.Warnings, "broker commission schedule invalid")
		}
	}
	enrichPortfolioDomesticHoldings(deps.DataRoot, account.Holdings)
	buyingPower, cashErr := tossKRWBuyingPower(ctx, deps.Toss, "prod")
	applyTossPortfolioCashPolicy(&account, "KRW", float64(buyingPower), cashErr)
	usdBuyingPower, usdCashErr := tossBuyingPower(ctx, deps.Toss, "prod", "USD")
	applyTossPortfolioCashPolicy(&account, "USD", usdBuyingPower, usdCashErr)
	finalizePortfolioNativeCoverage(&account)
	return portfoliomodel.SourceAccount{Identity: fmt.Sprintf("%s:%d", identity.AccountNo, identity.AccountSeq), Account: account}, nil
}

type portfolioCashState string

const (
	portfolioCashActual  portfolioCashState = "actual"
	portfolioCashMissing portfolioCashState = "missing"
	portfolioCashInvalid portfolioCashState = "invalid"
)

func portfolioCashValue(row map[string]any, keys ...string) (float64, portfolioCashState) {
	for _, key := range keys {
		value, exists := row[key]
		if !exists {
			continue
		}
		raw := strings.ReplaceAll(strings.TrimSpace(fmt.Sprintf("%v", value)), ",", "")
		if raw == "" || raw == "<nil>" {
			return 0, portfolioCashMissing
		}
		parsed, err := strconv.ParseFloat(raw, 64)
		if err != nil || math.IsNaN(parsed) || math.IsInf(parsed, 0) {
			return 0, portfolioCashInvalid
		}
		return parsed, portfolioCashActual
	}
	return 0, portfolioCashMissing
}

func kiwoomPortfolioKRWCash(raw map[string]any) (float64, portfolioCashState) {
	return portfolioCashValue(raw, "d2_entra")
}

// These are the exact liability-bearing fields in the checked-in Kiwoom
// workbook. Missing optional fields are not invented; any observed non-zero
// balance makes the account partial and prevents a snapshot.
var kiwoomKT00001LiabilityFields = []string{
	"ch_uncla_tot", "int_npay_amt_tot", "etc_loan_tot", "nrpy_loan", "loan_sum", "ls_sum",
	"loan_remn_evlt_amt", "dpst_grntl_remn", "sell_grntl_remn", "fc_uncla", "fc_ch_uncla", "dly_amt",
}

func kiwoomPortfolioLiabilities(balance, deposit map[string]any) []string {
	if nested := firstObjectByKeys(balance, "acnt_evlt_remn_tot", "output", "data"); nested != nil {
		balance = nested
	}
	fields := []string{}
	for _, field := range []string{"tot_loan_amt", "tot_crd_loan_amt", "tot_crd_ls_amt"} {
		if amount, ok := portfolioRequiredNumber(balance, field); ok && amount != 0 {
			fields = append(fields, field)
		}
	}
	for _, field := range kiwoomKT00001LiabilityFields {
		if amount, ok := portfolioRequiredNumber(deposit, field); ok && amount != 0 {
			fields = append(fields, field)
		}
	}
	return fields
}

func lsPortfolioBalanceRequest(accountNo, password, charge string) map[string]any {
	return map[string]any{"t0424InBlock": map[string]any{
		"accno": accountNo, "passwd": password, "prcgb": "1", "chegb": "2", "dangb": "0", "charge": charge, "cts_expcode": "",
	}}
}

func lsNormalizePortfolioBalance(gross, projected map[string]any) ([]fiber.Map, fiber.Map) {
	holdings, summary := lsNormalizeBalance(gross)
	projectedByKey := make(map[string]map[string]any)
	duplicateKeys := make(map[string]struct{})
	for _, row := range firstArrayObjectsByKeys(projected, "t0424OutBlock1", "T0424OutBlock1", "output1", "items") {
		key := fmt.Sprintf("%s\x00%d\x00%d", normalizeStockCode(mapFirstString(row, "expcode", "ExpCode", "stock_code")), mapFirstInt(row, "janqty", "JanQty", "qty", "quantity"), mapFirstInt(row, "price", "Price", "current_price"))
		if _, exists := projectedByKey[key]; exists {
			duplicateKeys[key] = struct{}{}
			delete(projectedByKey, key)
			continue
		}
		if _, duplicate := duplicateKeys[key]; duplicate {
			continue
		}
		projectedByKey[key] = row
	}
	for _, holding := range holdings {
		key := fmt.Sprintf("%s\x00%d\x00%d", asString(holding["stock_code"]), holding["quantity"], holding["current_price"])
		row, ok := projectedByKey[key]
		if !ok {
			continue
		}
		grossAmount := asInt(holding["eval_amount"])
		netAmount := int(mapFirstInt(row, "appamt", "AppAmt", "eval_amount"))
		if grossAmount >= netAmount {
			holding["projected_sale_cost"] = int64(grossAmount - netAmount)
			holding["projected_cost_mode"] = "opaque_total"
		}
	}
	return holdings, summary
}

func lsPortfolioLiabilities(raw map[string]any) []string {
	set := map[string]struct{}{}
	for _, row := range firstArrayObjectsByKeys(raw, "t0424OutBlock1", "T0424OutBlock1", "output1", "items") {
		for _, field := range []string{"sinamt", "sininter"} {
			if amount, ok := portfolioRequiredNumber(row, field); ok && amount != 0 {
				set[field] = struct{}{}
			}
		}
	}
	fields := make([]string, 0, len(set))
	for field := range set {
		fields = append(fields, field)
	}
	sort.Strings(fields)
	return fields
}

func applyTossPortfolioCashPolicy(account *portfoliomodel.Account, currency string, buyingPower float64, cashErr error) {
	if account == nil {
		return
	}
	if cashErr != nil {
		account.ValuationStatus = "partial"
		account.Warnings = append(account.Warnings, currency+" buying power unavailable: "+cashErr.Error())
		return
	}
	account.Cash = append(account.Cash, portfoliomodel.CashBalance{Currency: currency, Amount: buyingPower})
}

func tossPortfolioCommissionRates(raw map[string]any, observedAt time.Time) []portfoliomodel.BrokerCommissionRate {
	rows := asArray(raw["result"])
	out := make([]portfoliomodel.BrokerCommissionRate, 0, len(rows))
	seen := map[string]struct{}{}
	for _, item := range rows {
		row := asMap(item)
		market := strings.ToUpper(mapString(row, "marketCountry"))
		rate := strings.TrimSpace(mapString(row, "commissionRate"))
		if market != "KR" && market != "US" || !validPortfolioDecimal(rate) {
			continue
		}
		start, startOK := optionalPortfolioDate(row["startDate"])
		end, endOK := optionalPortfolioDate(row["endDate"])
		if !startOK || !endOK {
			continue
		}
		key := market + "\x00" + optionalStringValue(start) + "\x00" + optionalStringValue(end)
		if _, duplicate := seen[key]; duplicate {
			continue
		}
		seen[key] = struct{}{}
		out = append(out, portfoliomodel.BrokerCommissionRate{Market: market, Rate: rate, EffectiveFrom: start, EffectiveTo: end, ObservedAt: observedAt.UTC()})
	}
	return out
}

func validPortfolioDecimal(value string) bool {
	parsed, ok := new(big.Rat).SetString(value)
	return ok && parsed.Sign() >= 0 && !strings.ContainsAny(value, "eE")
}

func optionalPortfolioDate(value any) (*string, bool) {
	if value == nil {
		return nil, true
	}
	text := strings.TrimSpace(fmt.Sprintf("%v", value))
	if text == "" || text == "<nil>" {
		return nil, true
	}
	if _, err := time.Parse("2006-01-02", text); err != nil {
		return nil, false
	}
	return &text, true
}

func optionalStringValue(value *string) string {
	if value == nil {
		return ""
	}
	return *value
}

func portfolioKISUSDCash(raw map[string]any) (float64, bool) {
	rows, ok := raw["output2"].([]any)
	if !ok {
		return 0, false
	}
	found := false
	var amount float64
	for _, item := range rows {
		row, ok := item.(map[string]any)
		if !ok {
			return 0, false
		}
		currency, ok := row["crcy_cd"].(string)
		if !ok {
			return 0, false
		}
		if currency != "USD" {
			continue
		}
		v, ok := portfolioRequiredNumber(row, "frcr_dncl_amt_2")
		if !ok {
			return 0, false
		}
		if found && amount != v {
			return 0, false
		}
		amount = v
		found = true
	}
	return amount, found
}

func portfolioLSUSDCash(raw map[string]any) (float64, bool) {
	rows, ok := raw["COSOQ00201OutBlock3"].([]any)
	if !ok {
		return 0, false
	}
	found := false
	var amount float64
	for _, value := range rows {
		row, ok := value.(map[string]any)
		if !ok {
			return 0, false
		}
		currency, ok := row["CrcyCode"].(string)
		if !ok {
			return 0, false
		}
		if currency != "USD" {
			continue
		}
		v, ok := portfolioRequiredNumber(row, "FcurrDps")
		if !ok || found && v != amount {
			return 0, false
		}
		found = true
		amount = v
	}
	return amount, found
}

type portfolioLSError struct {
	diagnostic portfoliomodel.SourceDiagnostic
}

func (e portfolioLSError) Error() string                                        { return "LS portfolio " + e.diagnostic.Reason }
func (e portfolioLSError) PortfolioDiagnostic() portfoliomodel.SourceDiagnostic { return e.diagnostic }

var portfolioLSCodePattern = regexp.MustCompile(`^(?:[0-9]{5}|[A-Z]{3}[0-9]{5})$`)

func portfolioLSDiagnostic(tr string, raw map[string]any, cause error) portfoliomodel.SourceDiagnostic {
	d := portfoliomodel.SourceDiagnostic{Broker: "ls", TR: tr, BusinessStatus: "unavailable", Reason: "source_structure_unverified"}
	if code, ok := raw["rsp_cd"].(string); ok && portfolioLSCodePattern.MatchString(code) {
		d.ResponseCode = code
		d.BusinessStatus = "response_received"
	}
	if cause != nil {
		d.Reason = "broker_read_unavailable"
		d.BusinessStatus = "rejected"
		d.Retryable = errors.Is(cause, context.DeadlineExceeded)
	}
	// The documented unopened-overseas-account allowlist remains empty. A client
	// treating IGW40011 as generic no-data cannot promote it to a proven zero NAV.
	if d.ResponseCode == "IGW40011" {
		d.BusinessStatus = "no_data_unverified"
		d.Reason = "unopened_account_unverified"
	}
	return d
}

func portfolioDomesticHoldings(rows []fiber.Map, observedAt time.Time) []portfoliomodel.Holding {
	out := make([]portfoliomodel.Holding, 0, len(rows))
	for _, row := range rows {
		quantity := portfolioNumber(row["quantity"])
		if quantity == 0 {
			continue
		}
		holding := portfoliomodel.Holding{
			Market: "kr", Symbol: normalizeStockCode(asString(row["stock_code"])), Name: asString(row["stock_name"]), Currency: "KRW",
			Quantity: quantity, AveragePrice: portfolioNumber(row["avg_price"]), CurrentPrice: portfolioNumber(row["current_price"]),
			EvaluationAmount: portfolioNumber(row["eval_amount"]), ProfitLoss: portfolioNumber(row["profit_loss"]),
		}
		if cost, state := portfolioCashValue(row, "projected_sale_cost"); state == portfolioCashActual {
			holding.BrokerProjectedCost = strconv.FormatFloat(cost, 'f', -1, 64)
			holding.BrokerProjectionPrice = strconv.FormatFloat(holding.CurrentPrice, 'f', -1, 64)
			holding.BrokerProjectionQuantity = strconv.FormatFloat(holding.Quantity, 'f', -1, 64)
			holding.BrokerProjectionObservedAt = observedAt.UTC()
			holding.BrokerProjectionMode = asString(row["projected_cost_mode"])
		}
		holding.PurchaseAmount = holding.AveragePrice * holding.Quantity
		portfoliomodel.ApplyUnrealizedPriceReturn(&holding)
		out = append(out, holding)
	}
	return out
}

func portfolioOverseasHoldings(rows []map[string]any) []portfoliomodel.Holding {
	out := make([]portfoliomodel.Holding, 0, len(rows))
	for _, row := range rows {
		quantity := portfolioNumber(firstMapValue(row, "ovrs_cblc_qty", "hldg_qty"))
		if quantity == 0 {
			continue
		}
		holding := portfoliomodel.Holding{
			Market: "us", Symbol: strings.ToUpper(mapString(row, "ovrs_pdno", "pdno")), Name: mapString(row, "ovrs_item_name", "prdt_name"),
			Exchange: mapString(row, "ovrs_excg_cd"), Currency: mapString(row, "tr_crcy_cd"),
			Quantity: quantity, AveragePrice: portfolioNumber(firstMapValue(row, "pchs_avg_pric")), CurrentPrice: portfolioNumber(firstMapValue(row, "now_pric2", "ovrs_now_pric1")),
			EvaluationAmount: portfolioNumber(firstMapValue(row, "ovrs_stck_evlu_amt")), ProfitLoss: portfolioNumber(firstMapValue(row, "frcr_evlu_pfls_amt")),
		}
		holding.PurchaseAmount = holding.AveragePrice * holding.Quantity
		portfoliomodel.ApplyUnrealizedPriceReturn(&holding)
		out = append(out, holding)
	}
	return out
}

func portfolioKiwoomOverseasHoldings(raw map[string]any) []portfoliomodel.Holding {
	rows := firstArrayObjectsByKeys(raw, "result_list")
	mapped := make([]map[string]any, 0, len(rows))
	for _, row := range rows {
		mapped = append(mapped, map[string]any{
			"ovrs_pdno": mapString(row, "stk_cd"), "ovrs_cblc_qty": mapString(row, "poss_qty", "qty"),
			"pchs_avg_pric": mapString(row, "frgn_stk_book_uv"), "now_pric2": mapString(row, "now_pric"),
			"ovrs_stck_evlu_amt": mapString(row, "evlt_amt"), "frcr_evlu_pfls_amt": mapString(row, "pl_amt"),
			"ovrs_excg_cd": kiwoomExchangeNameCode(mapString(row, "stex_nm")), "tr_crcy_cd": mapString(row, "crnc_code"),
		})
	}
	return portfolioOverseasHoldings(mapped)
}

func portfolioLSOverseasHoldings(raw map[string]any) []portfoliomodel.Holding {
	rows := firstArrayObjectsByKeys(raw, "COSOQ00201OutBlock4")
	mapped := make([]map[string]any, 0, len(rows))
	for _, row := range rows {
		mapped = append(mapped, map[string]any{
			"ovrs_pdno": mapString(row, "ShtnIsuNo"), "ovrs_cblc_qty": mapString(row, "AstkBalQty"),
			"pchs_avg_pric": mapString(row, "FcstckUprc"), "now_pric2": mapString(row, "OvrsScrtsCurpri"),
			"ovrs_stck_evlu_amt": mapString(row, "FcurrEvalAmt"), "frcr_evlu_pfls_amt": mapString(row, "FcurrEvalPnlAmt"),
			"ovrs_excg_cd": lsMarketExchange(mapString(row, "FcurrMktCode")), "tr_crcy_cd": mapString(row, "CrcyCode"),
		})
	}
	return portfolioOverseasHoldings(mapped)
}

func portfolioTossHolding(row map[string]any, observedAt time.Time) portfoliomodel.Holding {
	symbol := normalizeStockCode(mapString(row, "symbol"))
	market := "us"
	currency := firstNonEmptyString(mapString(asMap(row["marketValue"]), "currency"), mapString(row, "currency"))
	if looksDomesticStockCode(symbol) || strings.EqualFold(mapString(row, "marketCountry"), "KR") {
		market, currency = "kr", "KRW"
	} else {
		symbol = strings.ToUpper(symbol)
	}
	quantity := portfolioNumber(row["quantity"])
	holding := portfoliomodel.Holding{
		Market: market, Symbol: symbol, Name: mapString(row, "name"), Currency: currency,
		Quantity: quantity, AveragePrice: portfolioNumber(row["averagePurchasePrice"]), CurrentPrice: portfolioNumber(row["lastPrice"]),
		EvaluationAmount: overseasAmount(asMap(row["marketValue"])), ProfitLoss: overseasAmount(asMap(row["profitLoss"])),
	}
	holding.PurchaseAmount = holding.AveragePrice * holding.Quantity
	marketValue := asMap(row["marketValue"])
	if purchase, ok := portfolioRequiredNumber(marketValue, "purchaseAmount"); ok {
		text := strconv.FormatFloat(purchase, 'f', -1, 64)
		holding.BrokerPurchaseAmount = &text
	}
	if cost, ok := exactDecimalDifference(mapString(marketValue, "amount"), mapString(marketValue, "amountAfterCost"), currency); ok {
		holding.BrokerProjectedCost = cost
		holding.BrokerProjectionPrice = mapString(row, "lastPrice")
		holding.BrokerProjectionQuantity = mapString(row, "quantity")
		holding.BrokerProjectionObservedAt = observedAt.UTC()
		holding.BrokerProjectionMode = "opaque_total"
	}
	portfoliomodel.ApplyUnrealizedPriceReturn(&holding)
	return holding
}

func exactDecimalDifference(gross, net, currency string) (string, bool) {
	grossValue, ok := new(big.Rat).SetString(strings.TrimSpace(gross))
	if !ok {
		return "", false
	}
	netValue, ok := new(big.Rat).SetString(strings.TrimSpace(net))
	if !ok || grossValue.Cmp(netValue) < 0 {
		return "", false
	}
	difference := new(big.Rat).Sub(grossValue, netValue)
	if strings.EqualFold(currency, "KRW") {
		return difference.FloatString(0), true
	}
	return difference.FloatString(2), true
}

func enrichPortfolioDomesticHoldings(dataRoot string, holdings []portfoliomodel.Holding) {
	list, err := (&symbolStore{root: dataRoot}).load()
	if err != nil {
		return
	}
	byCode := make(map[string]Symbol, len(list))
	for _, symbol := range list {
		byCode[normalizeStockCode(symbol.Code)] = symbol
	}
	for index := range holdings {
		if holdings[index].Market != "kr" {
			continue
		}
		symbol, ok := byCode[normalizeStockCode(holdings[index].Symbol)]
		if !ok {
			continue
		}
		holdings[index].ListingBoard, holdings[index].InstrumentType = normalizePortfolioCatalogSymbol(symbol)
	}
}

func normalizePortfolioCatalogSymbol(symbol Symbol) (string, string) {
	board := strings.ToUpper(strings.TrimSpace(symbol.Market))
	if board != "KOSPI" && board != "KOSDAQ" {
		return "", ""
	}
	switch {
	case symbol.ETFGubun == "1" && symbol.SecurityGroup == "08":
		return board, "ETF"
	case symbol.ETFGubun == "2" && symbol.SecurityGroup == "15":
		return board, "ETN"
	case symbol.ETFGubun == "0" && symbol.SecurityGroup == "01":
		return board, "stock"
	default:
		return board, ""
	}
}

func appendKRWCash(cash []portfoliomodel.CashBalance, value any) []portfoliomodel.CashBalance {
	return append(cash, portfoliomodel.CashBalance{Currency: "KRW", Amount: portfolioNumber(value)})
}

func portfolioNumber(value any) float64 {
	raw := strings.ReplaceAll(strings.TrimSpace(fmt.Sprintf("%v", value)), ",", "")
	if raw == "" || raw == "<nil>" {
		return 0
	}
	parsed, _ := strconv.ParseFloat(raw, 64)
	return parsed
}

func portfolioRequiredNumber(row map[string]any, keys ...string) (float64, bool) {
	for _, key := range keys {
		value, exists := row[key]
		if !exists {
			continue
		}
		raw := strings.ReplaceAll(strings.TrimSpace(fmt.Sprintf("%v", value)), ",", "")
		if raw == "" || raw == "<nil>" {
			return 0, false
		}
		parsed, err := strconv.ParseFloat(raw, 64)
		if err != nil || math.IsNaN(parsed) || math.IsInf(parsed, 0) {
			return 0, false
		}
		return parsed, true
	}
	return 0, false
}

func firstMapValue(row map[string]any, keys ...string) any {
	for _, key := range keys {
		if value, ok := row[key]; ok {
			return value
		}
	}
	return nil
}

func mustPortfolioET() *time.Location {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		panic(err)
	}
	return location
}

var _ portfoliomodel.Source = gatewayPortfolioSource{}

func (source gatewayPortfolioSource) observedNow() time.Time {
	if source.now != nil {
		return source.now().UTC()
	}
	return time.Now().UTC()
}
func portfolioHyphenDate(raw string) string {
	if t, e := time.Parse("20060102", raw); e == nil {
		return t.Format("2006-01-02")
	}
	return ""
}
func portfolioNativeCashBasis(broker, currency string) string {
	switch broker {
	case "kis":
		if currency == "KRW" {
			return "kis_dnca_tot_amt"
		}
		return "kis_frcr_dncl_amt_2"
	case "kiwoom":
		if currency == "KRW" {
			return "kiwoom_krw_d2"
		}
		return "kiwoom_usd_d0"
	case "ls":
		if currency == "KRW" {
			return "ls_krw_d2"
		}
		return "ls_fcurr_dps"
	case "toss":
		if currency == "KRW" {
			return "toss_krw_buying_power"
		}
		return "toss_usd_buying_power"
	default:
		return "cash_unavailable"
	}
}
func setPortfolioHoldingsCoverage(a *portfoliomodel.Account, currency string, complete bool) {
	for i := range a.NativeCoverage {
		if a.NativeCoverage[i].Currency == currency {
			a.NativeCoverage[i].HoldingsStatus = "partial"
			if complete {
				a.NativeCoverage[i].HoldingsStatus = "complete"
			} else {
				a.ValuationStatus = "partial"
			}
		}
	}
}
func finalizePortfolioNativeCoverage(a *portfoliomodel.Account) {
	for i := range a.NativeCoverage {
		c := &a.NativeCoverage[i]
		for _, cash := range a.Cash {
			if cash.Currency == c.Currency && !math.IsNaN(cash.Amount) && !math.IsInf(cash.Amount, 0) {
				c.CashStatus = "complete"
			}
		}
		if c.HoldingsStatus != "complete" || c.CashStatus != "complete" {
			a.ValuationStatus = "partial"
		}
	}
}
func portfolioHoldingRowsValid(raw map[string]any, key, quantityKey string) bool {
	rows, ok := raw[key].([]any)
	if !ok {
		return false
	}
	for _, v := range rows {
		row, ok := v.(map[string]any)
		if !ok {
			return false
		}
		q, ok := portfolioRequiredNumber(row, quantityKey)
		if !ok || q < 0 {
			return false
		}
	}
	return true
}
func portfolioKISKRWCash(raw map[string]any) (float64, portfolioCashState) {
	rows, ok := raw["output2"].([]any)
	if !ok || len(rows) != 1 {
		return 0, portfolioCashMissing
	}
	row, ok := rows[0].(map[string]any)
	if !ok {
		return 0, portfolioCashInvalid
	}
	return portfolioCashValue(row, "dnca_tot_amt")
}

// The existing normalizer is intentionally permissive for historical display.
// Its zero/date fallbacks cannot prove a complete cash-flow adjustment interval.
func portfolioKiwoomFlowCoverageValid(raw map[string]any) bool {
	rows, ok := raw["trst_ovrl_trde_prps_array"].([]any)
	if !ok {
		return false
	}
	seen := map[string]map[string]any{}
	for _, value := range rows {
		row, ok := value.(map[string]any)
		if !ok {
			return false
		}
		occurrence, ok := row["trde_ocr_tp"].(string)
		if !ok || strings.TrimSpace(occurrence) == "" {
			return false
		}
		description := mapFirstString(row, "rmrk_nm", "trde_kind_nm")
		io := mapFirstString(row, "io_tp_nm")
		kind := kiwoomTransactionKind(description, io, occurrence)
		if occurrence == "1" && kind == "other" {
			return false
		}
		if kiwoomExternalCashFlowDirection(kind, description, io, occurrence) == "" {
			continue
		}
		date, dateOK := row["trde_dt"].(string)
		clock, clockOK := row["proc_tm"].(string)
		compact := strings.ReplaceAll(clock, ":", "")
		if !dateOK || !clockOK || len(compact) != 6 || kiwoomLedgerTime(date, clock).IsZero() {
			return false
		}
		currency, currencyOK := row["crnc_cd"].(string)
		if !currencyOK || (currency != "KRW" && currency != "USD") {
			return false
		}
		if _, ok := portfolioRequiredNumber(row, "exct_amt"); !ok {
			return false
		}
		id, ok := row["trde_no"].(string)
		if !ok || id == "" {
			return false
		}
		key := date + "\x00" + id
		// Repeated rows would double count a transfer even if the source repeated
		// byte-identical content across continuation pages. Do not guess its intent.
		if _, duplicate := seen[key]; duplicate {
			return false
		}
		seen[key] = row
	}
	return true
}
