package handlers

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

type replayKISProductClient struct {
	raw   []byte
	calls int
	trID  string
	query map[string]string
}

func (f *replayKISProductClient) Call(_ context.Context, _, _, _, _ string, trID string, query map[string]string, _ any) ([]byte, error) {
	f.calls++
	f.trID, f.query = trID, query
	return f.raw, nil
}

type replayKiwoomProductClient struct {
	doc      map[string]any
	calls    int
	selector string
}

func (f *replayKiwoomProductClient) Call(_ context.Context, _, _, selector string, _ map[string]any) ([]byte, map[string]any, error) {
	f.calls++
	f.selector = selector
	return nil, f.doc, nil
}

type replayLSProductClient struct {
	doc      map[string]any
	calls    int
	selector string
	body     map[string]any
}

func (f *replayLSProductClient) Call(_ context.Context, _, _, selector string, body map[string]any) ([]byte, map[string]any, error) {
	f.calls++
	f.selector, f.body = selector, body
	return nil, f.doc, nil
}

type replayTossProductClient struct {
	doc   map[string]any
	calls int
	path  string
}

func (f *replayTossProductClient) Call(_ context.Context, _, _, path string, _ map[string]any, _ bool) ([]byte, map[string]any, error) {
	f.calls++
	f.path = path
	return nil, f.doc, nil
}

func TestEverySupportedCellUsesMeasuredProductionSelectorWithOfflineReplay(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	for _, cell := range productMarketCapabilities() {
		if cell.Status != "supported" || isChartOperation(cell.Operation) {
			continue
		}
		t.Run(cell.Broker+"_"+cell.Product+"_"+cell.Operation, func(t *testing.T) {
			raw, err := os.ReadFile(filepath.Join(root, cell.Fixture))
			if err != nil {
				t.Fatal(err)
			}
			doc, err := decodeProductMarketDocument(raw)
			if err != nil {
				t.Fatal(err)
			}
			kisReplay := &replayKISProductClient{raw: raw}
			kiwoomReplay := &replayKiwoomProductClient{doc: doc}
			lsReplay := &replayLSProductClient{doc: doc}
			tossReplay := &replayTossProductClient{doc: doc}
			adapter := &productMarketDataAdapter{kis: kisReplay, kiwoom: kiwoomReplay, ls: lsReplay, toss: tossReplay}
			request := ProductMarketDataRequest{Broker: cell.Broker, Product: cell.Product, Operation: cell.Operation, Symbol: fixtureSymbolForCell(cell), Profile: "prod", UserID: "fixture", AsOfDate: "20230104"}
			result, err := adapter.Fetch(context.Background(), request)
			if err != nil {
				t.Fatal(err)
			}
			if result.Source.Selector != productMarketCapabilityMeasurements[cell.Broker+"|"+cell.Product+"|"+cell.Operation].selector {
				t.Fatalf("selector=%q capability=%q", result.Source.Selector, cell.Evidence.Selector)
			}
			calls := kisReplay.calls + kiwoomReplay.calls + lsReplay.calls + tossReplay.calls
			if calls != 1 {
				t.Fatalf("broker replay calls=%d want=1", calls)
			}
			if cell.Broker == "kis" && cell.Product == "etn" && !strings.HasPrefix(kisReplay.query["FID_INPUT_ISCD"], "Q") && !strings.HasPrefix(kisReplay.query["PDNO"], "Q") {
				t.Fatalf("KIS ETN selector omitted mandatory Q prefix: %#v", kisReplay.query)
			}
			if cell.Broker == "kis" && isOverseasDerivativeProduct(cell.Product) && kisReplay.query["SRS_CD"] != request.Symbol {
				t.Fatalf("KIS overseas selector omitted exact SRS_CD: %#v", kisReplay.query)
			}
			if cell.Broker == "kis" && cell.Product == "bond_security" {
				if cell.Operation == "snapshot" || cell.Operation == "orderbook" {
					if kisReplay.query["FID_COND_MRKT_DIV_CODE"] != "B" || kisReplay.query["FID_INPUT_ISCD"] != request.Symbol {
						t.Fatalf("KIS bond quote selector drifted: %#v", kisReplay.query)
					}
				} else if kisReplay.query["PDNO"] != request.Symbol || kisReplay.query["PRDT_TYPE_CD"] != "302" {
					t.Fatalf("KIS bond info selector drifted: %#v", kisReplay.query)
				}
			}
			if cell.Broker == "ls" && cell.Operation == "components" {
				block := asMap(lsReplay.body["t1904InBlock"])
				if mapString(block, "date") != "20230104" || mapString(block, "sgb") != "1" {
					t.Fatalf("LS t1904 request drifted: %#v", block)
				}
			}
			if cell.Broker == "ls" && cell.Product == "overseas_future" {
				block := asMap(lsReplay.body[lsReplay.selector+"InBlock"])
				if mapString(block, "symbol") != request.Symbol || (lsReplay.selector != "o3105" && lsReplay.selector != "o3106") {
					t.Fatalf("LS overseas future request drifted: selector=%s body=%#v", lsReplay.selector, block)
				}
			}
			if cell.Broker == "toss" {
				if cell.Product == "bond_yield_indicator" {
					if tossReplay.path != "/api/v1/market-indicators/prices?symbols=KR_BOND_10Y" {
						t.Fatalf("Toss bond-yield path drifted: %s", tossReplay.path)
					}
				} else if !strings.HasPrefix(tossReplay.path, "/api/v1/stocks?symbols=") {
					t.Fatalf("Toss stock-info path drifted: %s", tossReplay.path)
				}
			}
		})
	}
}

func TestTossWarrantCannotBeNormalizedAsELW(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "..", "..", "..", "apps/open-trading-api/tests/fixtures/product-market-data/toss/stocks.json"))
	if err != nil {
		t.Fatal(err)
	}
	doc, err := decodeProductMarketDocument(raw)
	if err != nil {
		t.Fatal(err)
	}
	_, err = normalizeTossProductMarket(ProductMarketDataRequest{Product: "elw", Symbol: "57JBHH"}, doc)
	if err == nil {
		t.Fatal("STOCK_WARRANTS was incorrectly normalized as ELW")
	}
}
