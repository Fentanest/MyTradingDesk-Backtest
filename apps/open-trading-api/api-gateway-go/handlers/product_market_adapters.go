// Product-market adapters call only selectors proven by checked-in official
// specifications, then discard provider envelopes in favor of market-data.v1.
//
// Track G1 conclusion: KIS raw compatibility handlers are not reused or
// replaced; normalized routes call the same official selectors through a
// separate adapter. Generic stock endpoints without product-specific replay,
// Kiwoom ETN inference, and Toss STOCK_WARRANTS-as-ELW are rejected.
// Track G4 keeps KIS bond-security selectors separate from Toss bond-yield
// indicators. Both daily charts bypass this adapter and use candle-store; a
// store miss cannot fall back to either broker. Toss stock endpoints as bond
// evidence and KIS bond-security data as a yield-indicator substitute were
// rejected.
// N4-ETF timestamps the existing response at server receipt in UTC. Fetching
// classification from another selector or treating receipt as basis time is rejected.
package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"time"
)

type kisProductMarketClient interface {
	Call(context.Context, string, string, string, string, string, map[string]string, any) ([]byte, error)
}

type kiwoomProductMarketClient interface {
	Call(context.Context, string, string, string, map[string]any) ([]byte, map[string]any, error)
}

type lsProductMarketClient interface {
	Call(context.Context, string, string, string, map[string]any) ([]byte, map[string]any, error)
}

type tossProductMarketClient interface {
	Call(context.Context, string, string, string, map[string]any, bool) ([]byte, map[string]any, error)
}

type productMarketDataAdapter struct {
	now    func() time.Time
	kis    kisProductMarketClient
	kiwoom kiwoomProductMarketClient
	ls     lsProductMarketClient
	toss   tossProductMarketClient
}

func NewProductMarketDataAdapter(d *Deps) ProductMarketDataAdapter {
	if d == nil {
		return &productMarketDataAdapter{}
	}
	return &productMarketDataAdapter{kis: d.KIS, kiwoom: d.Kiwoom, ls: d.LS, toss: d.Toss}
}

func (a *productMarketDataAdapter) Fetch(ctx context.Context, request ProductMarketDataRequest) (ProductMarketDataEnvelope, error) {
	var (
		doc      map[string]any
		selector string
		err      error
	)
	switch request.Broker {
	case "kis":
		doc, selector, err = a.fetchKIS(ctx, request)
	case "kiwoom":
		doc, selector, err = a.fetchKiwoom(ctx, request)
	case "ls":
		doc, selector, err = a.fetchLS(ctx, request)
	case "toss":
		doc, selector, err = a.fetchToss(ctx, request)
	default:
		err = fmt.Errorf("unsupported broker %q", request.Broker)
	}
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	receivedAt := time.Now().UTC()
	if a.now != nil {
		receivedAt = a.now().UTC()
	}
	payload, err := normalizeProductMarketPayloadAt(request, doc, receivedAt)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	return ProductMarketDataEnvelope{
		SchemaVersion: productMarketDataSchemaVersion, Broker: request.Broker, Product: request.Product,
		Operation: request.Operation, Symbol: request.Symbol,
		Source: ProductMarketDataSource{Provider: request.Broker, Selector: selector}, Payload: payload,
	}, nil
}

func (a *productMarketDataAdapter) fetchKIS(ctx context.Context, request ProductMarketDataRequest) (map[string]any, string, error) {
	if a.kis == nil {
		return nil, "", errProductMarketDataUnavailable
	}
	symbol := request.Symbol
	if request.Product == "etn" && !strings.HasPrefix(strings.ToUpper(symbol), "Q") {
		symbol = "Q" + symbol
	}
	var path, trID string
	query := map[string]string{}
	switch request.Product + "|" + request.Operation {
	case "etf|snapshot", "etn|snapshot":
		path, trID = "/uapi/etfetn/v1/quotations/inquire-price", "FHPST02400000"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": symbol}
	case "etf|instrument_detail", "etn|instrument_detail", "elw|instrument_detail":
		path, trID = "/uapi/domestic-stock/v1/quotations/search-stock-info", "CTPF1002R"
		query = map[string]string{"PRDT_TYPE_CD": "300", "PDNO": symbol}
	case "etf|nav", "etn|nav":
		path, trID = "/uapi/etfetn/v1/quotations/nav-comparison-trend", "FHPST02440000"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": symbol}
	case "etf|components", "etn|components":
		path, trID = "/uapi/etfetn/v1/quotations/inquire-component-stock-price", "FHKST121600C0"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": symbol, "FID_COND_SCR_DIV_CODE": "11216"}
	case "domestic_index_future|snapshot", "domestic_index_future|instrument_detail", "domestic_index_future|derivative_metrics",
		"domestic_index_option|snapshot", "domestic_index_option|instrument_detail", "domestic_index_option|derivative_metrics":
		path, trID = "/uapi/domestic-futureoption/v1/quotations/inquire-price", "FHMIF10000000"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": domesticDerivativeKISMarket(request.Product), "FID_INPUT_ISCD": symbol}
	case "domestic_index_future|orderbook", "domestic_index_option|orderbook",
		"domestic_stock_future|snapshot", "domestic_stock_future|orderbook":
		path, trID = "/uapi/domestic-futureoption/v1/quotations/inquire-asking-price", "FHMIF10010000"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": domesticDerivativeKISMarket(request.Product), "FID_INPUT_ISCD": symbol}
	case "overseas_future|snapshot":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/inquire-price", "HHDFC55010000"
		query = map[string]string{"SRS_CD": symbol}
	case "overseas_future|orderbook":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/inquire-asking-price", "HHDFC86000000"
		query = map[string]string{"SRS_CD": symbol}
	case "overseas_future|instrument_detail":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/stock-detail", "HHDFC55010100"
		query = map[string]string{"SRS_CD": symbol}
	case "overseas_option|snapshot":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/opt-price", "HHDFO55010000"
		query = map[string]string{"SRS_CD": symbol}
	case "overseas_option|orderbook":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/opt-asking-price", "HHDFO86000000"
		query = map[string]string{"SRS_CD": symbol}
	case "overseas_option|instrument_detail":
		path, trID = "/uapi/overseas-futureoption/v1/quotations/opt-detail", "HHDFO55010100"
		query = map[string]string{"SRS_CD": symbol}
	case "bond_security|snapshot":
		if !validBondSecuritySymbol(strings.ToUpper(symbol)) {
			return nil, "", fmt.Errorf("invalid KRX bond security symbol")
		}
		path, trID = "/uapi/domestic-bond/v1/quotations/inquire-price", "FHKBJ773400C0"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": "B", "FID_INPUT_ISCD": strings.ToUpper(symbol)}
	case "bond_security|orderbook":
		if !validBondSecuritySymbol(strings.ToUpper(symbol)) {
			return nil, "", fmt.Errorf("invalid KRX bond security symbol")
		}
		path, trID = "/uapi/domestic-bond/v1/quotations/inquire-asking-price", "FHKBJ773401C0"
		query = map[string]string{"FID_COND_MRKT_DIV_CODE": "B", "FID_INPUT_ISCD": strings.ToUpper(symbol)}
	case "bond_security|instrument_detail":
		if !validBondSecuritySymbol(strings.ToUpper(symbol)) {
			return nil, "", fmt.Errorf("invalid KRX bond security symbol")
		}
		path, trID = "/uapi/domestic-bond/v1/quotations/issue-info", "CTPF1101R"
		query = map[string]string{"PDNO": strings.ToUpper(symbol), "PRDT_TYPE_CD": "302"}
	case "bond_security|bond_metrics":
		if !validBondSecuritySymbol(strings.ToUpper(symbol)) {
			return nil, "", fmt.Errorf("invalid KRX bond security symbol")
		}
		path, trID = "/uapi/domestic-bond/v1/quotations/search-bond-info", "CTPF1114R"
		query = map[string]string{"PDNO": strings.ToUpper(symbol), "PRDT_TYPE_CD": "302"}
	default:
		return nil, "", fmt.Errorf("unmapped KIS operation %q", request.Operation)
	}
	raw, err := a.kis.Call(ctx, request.UserID, request.Profile, http.MethodGet, path, trID, query, nil)
	if err != nil {
		return nil, trID, err
	}
	doc, err := decodeProductMarketDocument(raw)
	if err == nil && mapString(doc, "rt_cd") != "0" {
		err = fmt.Errorf("KIS api error: %s %s", mapString(doc, "msg_cd"), mapString(doc, "msg1"))
	}
	return doc, trID, err
}

func domesticDerivativeKISMarket(product string) string {
	switch product {
	case "domestic_index_future":
		return "F"
	case "domestic_index_option":
		return "O"
	case "domestic_stock_future":
		return "JF"
	default:
		return ""
	}
}

func (a *productMarketDataAdapter) fetchKiwoom(ctx context.Context, request ProductMarketDataRequest) (map[string]any, string, error) {
	if a.kiwoom == nil {
		return nil, "", errProductMarketDataUnavailable
	}
	path := "/api/dostk/etf"
	selector := ""
	switch request.Product + "|" + request.Operation {
	case "etf|snapshot":
		selector = "ka40007"
	case "etf|instrument_detail":
		selector = "ka40002"
	case "etf|nav":
		selector = "ka40009"
	case "elw|snapshot", "elw|instrument_detail", "elw|derivative_metrics":
		path, selector = "/api/dostk/elw", "ka30012"
	default:
		return nil, "", fmt.Errorf("unmapped Kiwoom product operation %s/%s", request.Product, request.Operation)
	}
	_, doc, err := a.kiwoom.Call(ctx, request.Profile, path, selector, map[string]any{"stk_cd": request.Symbol})
	return doc, selector, err
}

func (a *productMarketDataAdapter) fetchLS(ctx context.Context, request ProductMarketDataRequest) (map[string]any, string, error) {
	if a.ls == nil {
		return nil, "", errProductMarketDataUnavailable
	}
	selector := ""
	body := map[string]any{}
	switch request.Product + "|" + request.Operation {
	case "etf|snapshot", "etf|instrument_detail", "etf|nav":
		selector = "t1901"
		body["t1901InBlock"] = map[string]any{"shcode": request.Symbol}
	case "etf|components":
		selector = "t1904"
		date := request.AsOfDate
		if date == "" {
			date = time.Now().In(time.FixedZone("KST", 9*60*60)).Format("20060102")
		}
		if _, err := time.ParseInLocation("20060102", date, time.FixedZone("KST", 9*60*60)); err != nil {
			return nil, "", fmt.Errorf("date must be YYYYMMDD in Asia/Seoul: %w", err)
		}
		body["t1904InBlock"] = map[string]any{"shcode": request.Symbol, "date": date, "sgb": "1"}
	case "elw|snapshot", "elw|instrument_detail", "elw|derivative_metrics":
		selector = "t1950"
		body["t1950InBlock"] = map[string]any{"shcode": request.Symbol}
	case "elw|orderbook":
		selector = "t1971"
		body["t1971InBlock"] = map[string]any{"shcode": request.Symbol}
	case "domestic_index_future|snapshot", "domestic_index_future|instrument_detail", "domestic_index_future|derivative_metrics",
		"domestic_index_option|snapshot", "domestic_index_option|instrument_detail", "domestic_index_option|derivative_metrics",
		"domestic_stock_future|snapshot", "domestic_stock_future|instrument_detail", "domestic_stock_future|derivative_metrics",
		"domestic_stock_option|snapshot", "domestic_stock_option|instrument_detail", "domestic_stock_option|derivative_metrics",
		"domestic_commodity_future|snapshot", "domestic_commodity_future|instrument_detail", "domestic_commodity_future|derivative_metrics":
		selector = "t2111"
		body["t2111InBlock"] = map[string]any{"focode": request.Symbol}
	case "domestic_index_future|orderbook", "domestic_index_option|orderbook",
		"domestic_stock_future|orderbook", "domestic_stock_option|orderbook", "domestic_commodity_future|orderbook":
		selector = "t2112"
		body["t2112InBlock"] = map[string]any{"shcode": request.Symbol}
	case "domestic_commodity_future|investor_flow":
		selector = "t2541"
		body["t2541InBlock"] = map[string]any{
			"eitem": request.Symbol, "market": "0", "upcode": "", "gubun1": "1", "gubun2": "1",
			"cts_time": "", "cts_idx": 0, "cnt": 100,
		}
	case "overseas_future|snapshot", "overseas_future|instrument_detail":
		selector = "o3105"
		body["o3105InBlock"] = map[string]any{"symbol": request.Symbol}
	case "overseas_future|orderbook":
		selector = "o3106"
		body["o3106InBlock"] = map[string]any{"symbol": request.Symbol}
	default:
		return nil, "", fmt.Errorf("unmapped LS product operation %s/%s", request.Product, request.Operation)
	}
	_, doc, err := a.ls.Call(ctx, request.Profile, "", selector, body)
	return doc, selector, err
}

func (a *productMarketDataAdapter) fetchToss(ctx context.Context, request ProductMarketDataRequest) (map[string]any, string, error) {
	if a.toss == nil {
		return nil, "", errProductMarketDataUnavailable
	}
	path := ""
	if request.Product == "bond_yield_indicator" {
		symbol := strings.ToUpper(strings.TrimSpace(request.Symbol))
		if !validBondYieldSymbol(symbol) {
			return nil, "", fmt.Errorf("unsupported Toss bond-yield indicator symbol %q", request.Symbol)
		}
		path = "/api/v1/market-indicators/prices?" + url.Values{"symbols": []string{symbol}}.Encode()
	} else {
		path = "/api/v1/stocks?" + url.Values{"symbols": []string{request.Symbol}}.Encode()
	}
	_, doc, err := a.toss.Call(ctx, request.Profile, http.MethodGet, path, nil, false)
	selector := productMarketCapabilityMeasurements[request.Broker+"|"+request.Product+"|"+request.Operation].selector
	return doc, selector, err
}

func decodeProductMarketDocument(raw []byte) (map[string]any, error) {
	var doc map[string]any
	decoder := json.NewDecoder(strings.NewReader(string(raw)))
	decoder.UseNumber()
	if err := decoder.Decode(&doc); err != nil {
		return nil, fmt.Errorf("decode provider response: %w", err)
	}
	return doc, nil
}
