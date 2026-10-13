package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

type countingProductMarketAdapter struct{ calls int }

func (f *countingProductMarketAdapter) Fetch(_ context.Context, _ ProductMarketDataRequest) (ProductMarketDataEnvelope, error) {
	f.calls++
	return ProductMarketDataEnvelope{}, nil
}

type countingHistoricalProductMarketReader struct{ calls int }

func (f *countingHistoricalProductMarketReader) Read(_ context.Context, request ProductMarketDataRequest) (ProductMarketDataEnvelope, error) {
	f.calls++
	return ProductMarketDataEnvelope{SchemaVersion: productMarketDataSchemaVersion, Product: request.Product, Operation: request.Operation}, nil
}

func TestEverySupportedProductMarketCellNormalizesCheckedInOfficialReplay(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	for _, cell := range productMarketCapabilities() {
		if cell.Status != "supported" {
			continue
		}
		t.Run(cell.Broker+"_"+cell.Product+"_"+cell.Operation, func(t *testing.T) {
			if cell.Fixture == "" {
				t.Fatalf("supported cell has no fixture: %#v", cell)
			}
			raw, err := os.ReadFile(filepath.Join(root, cell.Fixture))
			if err != nil {
				t.Fatal(err)
			}
			doc, err := decodeProductMarketDocument(raw)
			if err != nil {
				t.Fatal(err)
			}
			metadata := asMap(doc["_fixture"])
			if !strings.Contains(mapString(metadata, "kind"), "official") || mapBool(metadata, "broker_egress") {
				t.Fatalf("fixture provenance is not offline official replay: %#v", metadata)
			}
			if !cell.Available {
				if cell.UnavailableReason != "seed_gate" || !isChartOperation(cell.Operation) || len(asArray(doc["candles"])) != 0 {
					t.Fatalf("supported unavailable cell is not an empty seed gate: cell=%#v fixture=%#v", cell, doc)
				}
				return
			}
			request := ProductMarketDataRequest{Broker: cell.Broker, Product: cell.Product, Operation: cell.Operation, Symbol: fixtureSymbolForCell(cell)}
			var payload ProductMarketDataPayload
			if isChartOperation(cell.Operation) {
				timeframe, timeframeErr := historicalProductTimeframe(cell.Operation, "")
				if timeframeErr != nil {
					t.Fatal(timeframeErr)
				}
				payload, err = normalizeHistoricalProductMarketPayload(request, timeframe, doc)
			} else {
				payload, err = normalizeProductMarketPayload(request, doc)
			}
			if err != nil {
				t.Fatal(err)
			}
			if !payloadContainsOperation(payload, cell.Operation) {
				t.Fatalf("normalized payload lacks %s: %#v", cell.Operation, payload)
			}
		})
	}
}

func fixtureSymbol(product string) string {
	switch product {
	case "etn":
		return "500001"
	case "elw", "warrant":
		return "57JBHH"
	case "domestic_index_future", "domestic_index_option", "domestic_stock_future", "domestic_stock_option", "domestic_commodity_future":
		return "A0169000"
	case "overseas_future":
		return "NQU26"
	case "overseas_option":
		return "DXM24"
	case "bond_security":
		return "KR2033022D33"
	case "bond_yield_indicator":
		return "KR_BOND_10Y"
	default:
		return "069500"
	}
}

func fixtureSymbolForCell(cell ProductMarketCapability) string {
	if cell.Product == "domestic_commodity_future" && cell.Operation == "investor_flow" {
		return "07"
	}
	if cell.Broker == "ls" && cell.Product == "overseas_future" {
		return "CUSN23"
	}
	return fixtureSymbol(cell.Product)
}

func payloadContainsOperation(payload ProductMarketDataPayload, operation string) bool {
	switch operation {
	case "snapshot":
		return payload.Snapshot != nil
	case "orderbook":
		return payload.Orderbook != nil
	case "instrument_detail":
		return payload.Instrument != nil
	case "nav":
		return payload.Fund != nil
	case "components":
		return len(payload.Components) > 0
	case "derivative_metrics":
		return payload.Derivative != nil
	case "investor_flow":
		return payload.InvestorFlow != nil && len(payload.InvestorFlow.Rows) > 0
	case "chart_1d", "chart_intraday":
		return payload.Chart != nil && len(payload.Chart.Points) > 0
	case "bond_metrics":
		return payload.Bond != nil
	case "indicator_metrics":
		return payload.Indicator != nil
	default:
		return false
	}
}

func TestProductMarketCapabilityMatrixIsExactAndComplete(t *testing.T) {
	cells := productMarketCapabilities()
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	want := 0
	for _, operations := range marketDataProductOperations {
		want += len(marketDataBrokers) * len(operations)
	}
	if len(cells) != want {
		t.Fatalf("matrix cells=%d want=%d", len(cells), want)
	}
	seen := map[string]bool{}
	for _, cell := range cells {
		key := cell.Broker + "|" + cell.Product + "|" + cell.Operation
		if seen[key] {
			t.Fatalf("duplicate capability cell %s", key)
		}
		seen[key] = true
		if cell.Evidence.Source == "" || cell.Evidence.Selector == "" || cell.Evidence.Basis == "" {
			t.Fatalf("cell %s has incomplete evidence: %#v", key, cell.Evidence)
		}
		if _, err := os.Stat(filepath.Join(root, cell.Evidence.Source)); err != nil {
			t.Fatalf("cell %s evidence source does not exist: %s: %v", key, cell.Evidence.Source, err)
		}
		if cell.Status != "supported" && cell.Evidence.Source != "docs/open-trading-api/p6-2-track-g-market-matrix-20260902.md" {
			t.Fatalf("cell %s unavailable evidence is not the checked-in P6-2 matrix: %s", key, cell.Evidence.Source)
		}
		if cell.Status == "supported" && !cell.Supported {
			t.Fatalf("supported status lacks supported=true: %s", key)
		}
	}
}

func TestG2DomesticDerivativeMeasurementIsExact(t *testing.T) {
	domestic := map[string]bool{
		"domestic_index_future": true, "domestic_index_option": true, "domestic_stock_future": true,
		"domestic_stock_option": true, "domestic_commodity_future": true,
	}
	supported, unsupported, pending := 0, 0, 0
	for _, cell := range productMarketCapabilities() {
		if !domestic[cell.Product] {
			continue
		}
		switch cell.Status {
		case "supported":
			supported++
		case "unsupported":
			unsupported++
		case "pending_measurement":
			pending++
		}
	}
	if supported != 45 || unsupported != 95 || pending != 0 {
		t.Fatalf("G2 matrix supported=%d unsupported=%d pending=%d", supported, unsupported, pending)
	}
	for _, product := range []string{"domestic_index_future", "domestic_index_option", "domestic_stock_future", "domestic_stock_option"} {
		cell, ok := productMarketCapability("ls", product, "investor_flow")
		if !ok || cell.Status != "unsupported" {
			t.Fatalf("LS commodity investor evidence leaked to %s: %#v", product, cell)
		}
	}
	cell, ok := productMarketCapability("ls", "domestic_commodity_future", "investor_flow")
	if !ok || cell.Status != "supported" || cell.Evidence.Selector != "t2541" {
		t.Fatalf("LS commodity investor cell drifted: %#v", cell)
	}
	if _, oldAxisExists := marketDataProductOperations["domestic_future_option"]; oldAxisExists {
		t.Fatal("broad domestic_future_option taxonomy survived G-CAP-01")
	}
}

func TestG3OverseasDerivativeMeasurementAndSeedGateAreExact(t *testing.T) {
	supported, available, seedGated, unsupported, pending := 0, 0, 0, 0, 0
	for _, cell := range productMarketCapabilities() {
		if cell.Product != "overseas_future" && cell.Product != "overseas_option" {
			continue
		}
		switch cell.Status {
		case "supported":
			supported++
			if cell.Available {
				available++
			} else if cell.UnavailableReason == "seed_gate" {
				seedGated++
			}
		case "unsupported":
			unsupported++
		case "pending_measurement":
			pending++
		}
	}
	if supported != 15 || available != 9 || seedGated != 6 || unsupported != 25 || pending != 0 {
		t.Fatalf("G3 matrix supported=%d available=%d seed_gate=%d unsupported=%d pending=%d", supported, available, seedGated, unsupported, pending)
	}
	for _, operation := range marketDataProductOperations["overseas_option"] {
		cell, ok := productMarketCapability("ls", "overseas_option", operation)
		if !ok || cell.Status != "unsupported" {
			t.Fatalf("LS future evidence leaked to overseas_option/%s: %#v", operation, cell)
		}
	}
	for _, broker := range []string{"kis", "ls"} {
		for _, operation := range []string{"chart_1d", "chart_intraday"} {
			cell, ok := productMarketCapability(broker, "overseas_future", operation)
			if !ok || cell.Status != "supported" || cell.Available || cell.UnavailableReason != "seed_gate" {
				t.Fatalf("overseas future chart gate drifted: %#v", cell)
			}
		}
	}
}

func TestG4BondMeasurementAndProductSeparationAreExact(t *testing.T) {
	supported, available, seedGated, unsupported, pending := 0, 0, 0, 0, 0
	for _, cell := range productMarketCapabilities() {
		if cell.Product != "bond_security" && cell.Product != "bond_yield_indicator" {
			continue
		}
		switch cell.Status {
		case "supported":
			supported++
			if cell.Available {
				available++
			} else if cell.UnavailableReason == "seed_gate" {
				seedGated++
			}
		case "unsupported":
			unsupported++
		case "pending_measurement":
			pending++
		}
	}
	if supported != 8 || available != 8 || seedGated != 0 || unsupported != 36 || pending != 0 {
		t.Fatalf("G4 matrix supported=%d available=%d seed_gate=%d unsupported=%d pending=%d", supported, available, seedGated, unsupported, pending)
	}
	for _, key := range []struct{ broker, product, operation string }{
		{"kis", "bond_security", "chart_1d"},
		{"toss", "bond_yield_indicator", "chart_1d"},
	} {
		cell, ok := productMarketCapability(key.broker, key.product, key.operation)
		if !ok || cell.Status != "supported" || !cell.Available || cell.UnavailableReason != "" {
			t.Fatalf("completed bond seed did not open exact chart cell: %#v", cell)
		}
	}
	for _, broker := range marketDataBrokers {
		for _, product := range []string{"bond_security", "bond_yield_indicator"} {
			cell, ok := productMarketCapability(broker, product, "chart_intraday")
			if !ok || cell.Status != "unsupported" {
				t.Fatalf("unsupported bond intraday cell drifted: %#v", cell)
			}
		}
	}
	for _, operation := range marketDataProductOperations["bond_security"] {
		cell, ok := productMarketCapability("toss", "bond_security", operation)
		if !ok || cell.Status != "unsupported" {
			t.Fatalf("Toss yield evidence leaked to bond_security/%s: %#v", operation, cell)
		}
	}
	for _, operation := range marketDataProductOperations["bond_yield_indicator"] {
		cell, ok := productMarketCapability("kis", "bond_yield_indicator", operation)
		if !ok || cell.Status != "unsupported" {
			t.Fatalf("KIS bond-security evidence leaked to bond_yield_indicator/%s: %#v", operation, cell)
		}
	}
}

func TestG4BondSecurityAndYieldIndicatorPayloadsKeepDifferentMeaning(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	load := func(path string) map[string]any {
		t.Helper()
		raw, err := os.ReadFile(filepath.Join(root, path))
		if err != nil {
			t.Fatal(err)
		}
		doc, err := decodeProductMarketDocument(raw)
		if err != nil {
			t.Fatal(err)
		}
		return doc
	}
	bond, err := normalizeKISProductMarket(
		ProductMarketDataRequest{Broker: "kis", Product: "bond_security", Operation: "bond_metrics", Symbol: "KR2033022D33"},
		load("apps/open-trading-api/tests/fixtures/product-market-data/kis/bond-security-basic-info.json"),
	)
	if err != nil {
		t.Fatal(err)
	}
	if bond.Bond == nil || bond.Indicator != nil || bond.Bond.CouponRate != "1.125" || bond.Bond.RedemptionMethod != "01" {
		t.Fatalf("KIS bond-security semantics drifted: %#v", bond)
	}
	indicator, err := normalizeTossProductMarket(
		ProductMarketDataRequest{Broker: "toss", Product: "bond_yield_indicator", Operation: "indicator_metrics", Symbol: "KR_BOND_10Y"},
		load("apps/open-trading-api/tests/fixtures/product-market-data/toss/bond-yield-price.json"),
	)
	if err != nil {
		t.Fatal(err)
	}
	if indicator.Indicator == nil || indicator.Bond != nil || indicator.Indicator.Tenor != "10Y" || indicator.Indicator.Unit != "percent" || indicator.Indicator.Value != "3.25" {
		t.Fatalf("Toss bond-yield indicator semantics drifted: %#v", indicator)
	}
}

func TestUnsupportedProductMarketCellDoesNotCallAdapter(t *testing.T) {
	adapter := &countingProductMarketAdapter{}
	app := fiber.New()
	RegisterProductMarketData(app.Group("/api/market-data"), &Deps{ProductMarketData: adapter})
	response, err := app.Test(httptest.NewRequest("GET", "/api/market-data/elw/snapshot?broker=toss&symbol=005930", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != 422 {
		t.Fatalf("status=%d want=422", response.StatusCode)
	}
	if adapter.calls != 0 {
		t.Fatalf("unsupported cell called adapter %d times", adapter.calls)
	}
	var body struct {
		Error struct {
			Code string `json:"code"`
		} `json:"error"`
	}
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body.Error.Code != "market_data_unsupported" {
		t.Fatalf("code=%q", body.Error.Code)
	}
}

func TestEveryUnavailableMatrixCellFailsBeforeAdapterCall(t *testing.T) {
	adapter := &countingProductMarketAdapter{}
	reader := &countingHistoricalProductMarketReader{}
	app := fiber.New()
	RegisterProductMarketData(app.Group("/api/market-data"), &Deps{ProductMarketData: adapter, HistoricalProductMarket: reader})
	for _, cell := range productMarketCapabilities() {
		if cell.Available {
			continue
		}
		t.Run(cell.Broker+"_"+cell.Product+"_"+cell.Operation, func(t *testing.T) {
			target := fmt.Sprintf("/api/market-data/%s/%s?broker=%s&symbol=fixture", cell.Product, cell.Operation, cell.Broker)
			response, err := app.Test(httptest.NewRequest("GET", target, nil))
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			wantStatus, wantCode := 422, "market_data_unsupported"
			if cell.Status == "pending_measurement" {
				wantStatus, wantCode = 501, "market_data_not_implemented"
			} else if cell.UnavailableReason == "seed_gate" {
				wantStatus, wantCode = 503, "market_data_seed_gate"
			}
			var body struct {
				Error struct {
					Code string `json:"code"`
				} `json:"error"`
			}
			if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
				t.Fatal(err)
			}
			if response.StatusCode != wantStatus || body.Error.Code != wantCode {
				t.Fatalf("status=%d code=%q want status=%d code=%q", response.StatusCode, body.Error.Code, wantStatus, wantCode)
			}
		})
	}
	if adapter.calls != 0 {
		t.Fatalf("unavailable matrix cells called adapter %d times", adapter.calls)
	}
	if reader.calls != 0 {
		t.Fatalf("unavailable matrix cells called historical reader %d times", reader.calls)
	}
}

func TestSupportedCellCallsAdapter(t *testing.T) {
	adapter := &countingProductMarketAdapter{}
	app := fiber.New()
	RegisterProductMarketData(app.Group("/api/market-data"), &Deps{ProductMarketData: adapter})
	response, err := app.Test(httptest.NewRequest("GET", "/api/market-data/etf/snapshot?broker=kis&symbol=069500", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != 200 || adapter.calls != 1 {
		t.Fatalf("status=%d calls=%d, want status=200 calls=1", response.StatusCode, adapter.calls)
	}
}

func TestSupportedChartCallsHistoricalReaderAndNeverBrokerAdapter(t *testing.T) {
	adapter := &countingProductMarketAdapter{}
	reader := &countingHistoricalProductMarketReader{}
	app := fiber.New()
	RegisterProductMarketData(app.Group("/api/market-data"), &Deps{ProductMarketData: adapter, HistoricalProductMarket: reader})
	response, err := app.Test(httptest.NewRequest("GET", "/api/market-data/domestic_index_future/chart_1d?broker=ls&symbol=A0169000", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != 200 || reader.calls != 1 || adapter.calls != 0 {
		t.Fatalf("status=%d historical_calls=%d adapter_calls=%d", response.StatusCode, reader.calls, adapter.calls)
	}
}

func TestGeneratedKISRawQuoteRoutesRemainSixtyThree(t *testing.T) {
	app := fiber.New()
	deps := &Deps{}
	RegisterDomesticBondQuoteGenerated(app.Group("/api/domestic-bond/quote"), deps)
	RegisterDomesticFutureoptionQuoteGenerated(app.Group("/api/domestic-fo/quote"), deps)
	RegisterOverseasFutureoptionQuoteGenerated(app.Group("/api/overseas-fo/quote"), deps)
	RegisterElwQuoteGenerated(app.Group("/api/elw/quote"), deps)
	RegisterEtfetnQuoteGenerated(app.Group("/api/etfetn/quote"), deps)
	count := 0
	for _, route := range app.GetRoutes(true) {
		if route.Method == "GET" || route.Method == "POST" {
			count++
		}
	}
	if count != 63 {
		t.Fatalf("generated KIS raw quote routes=%d want=63", count)
	}
}
