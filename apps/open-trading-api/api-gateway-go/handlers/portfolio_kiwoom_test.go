package handlers

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kiwoom"
)

func TestKiwoomKT00015WorkbookFixtureSeparatesExternalCashFlows(t *testing.T) {
	path := filepath.Join("..", "..", "tests", "fixtures", "portfolio", "kiwoom", "kt00015.json")
	payload, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var raw map[string]any
	if err := json.Unmarshal(payload, &raw); err != nil {
		t.Fatal(err)
	}
	fixture := asMap(raw["_fixture"])
	if fixture["kind"] != "offline_official_workbook_replay" || fixture["sheet"] != "위탁종합거래내역요청(kt00015)" {
		t.Fatalf("fixture provenance=%#v", fixture)
	}
	transactions, flows := kiwoomNormalizeTransactions(raw)
	if len(transactions) != 4 || len(flows) != 2 {
		t.Fatalf("transactions=%d flows=%d", len(transactions), len(flows))
	}
	if flows[0].Direction != "deposit" || flows[0].Amount != 1_000_000 || flows[1].Direction != "withdrawal" || flows[1].Amount != 200_000 {
		t.Fatalf("cash flows=%#v", flows)
	}
	if transactions[1].Kind != "trade" || transactions[1].External || transactions[2].Kind != "dividend" || transactions[2].External {
		t.Fatalf("trade/dividend became external flow: %#v %#v", transactions[1], transactions[2])
	}
	if transactions[1].CostMode != "opaque_total" || transactions[1].CostTotal != 102 || transactions[1].Fee != 0 || transactions[1].Tax != 0 {
		t.Fatalf("tax_sum_cmsn was recomposed with cmsn: %#v", transactions[1])
	}
	orders := kiwoomNormalizeLedgerOrders(raw)
	if len(orders) != 1 || orders[0]["order_date"] != "20260901" {
		t.Fatalf("period trade history=%#v", orders)
	}
}

func TestKiwoomLedgerPaginationMergesEveryOfficialContinuationPage(t *testing.T) {
	page := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"return_code":0,"token":"fixture-token","expires_in":3600}`))
		case "/api/dostk/acnt":
			page++
			if page == 1 {
				w.Header().Set("cont-yn", "Y")
				w.Header().Set("next-key", "next-page")
				_, _ = w.Write([]byte(`{"return_code":0,"trst_ovrl_trde_prps_array":[{"trde_no":"1"}]}`))
				return
			}
			if r.Header.Get("cont-yn") != "Y" || r.Header.Get("next-key") != "next-page" {
				t.Errorf("continuation headers=%v", r.Header)
			}
			_, _ = w.Write([]byte(`{"return_code":0,"trst_ovrl_trde_prps_array":[{"trde_no":"2"}]}`))
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	client := kiwoom.NewClient(&config.Config{KiwoomProdApp: "key", KiwoomProdSec: "secret", KiwoomProdURL: server.URL})
	raw, err := fetchKiwoomLedgerPages(context.Background(), client, "prod", kiwoomLedgerRequest("20260901", "20260902"))
	if err != nil {
		t.Fatal(err)
	}
	rows := firstArrayObjectsByKeys(raw, "trst_ovrl_trde_prps_array")
	if len(rows) != 2 || mapFirstString(rows[0], "trde_no") != "1" || mapFirstString(rows[1], "trde_no") != "2" {
		t.Fatalf("merged rows=%#v", rows)
	}
}

func TestKiwoomPeriodHistoryUsesOfficialDateCapableTR(t *testing.T) {
	apiID, body := kiwoomHistoryRequest("20260901", "20260902")
	if apiID != "kt00015" || body["strt_dt"] != "20260901" || body["end_dt"] != "20260902" {
		t.Fatalf("period request=%s %#v", apiID, body)
	}
	apiID, body = kiwoomHistoryRequest("", "")
	if apiID != "ka10076" {
		t.Fatalf("current request=%s", apiID)
	}
	for _, forbidden := range []string{"strt_dt", "end_dt", "date_from", "date_to", "all_stk_tp", "trde_tp"} {
		if _, ok := body[forbidden]; ok {
			t.Fatalf("guessed ka10076 field %q in %#v", forbidden, body)
		}
	}
}
