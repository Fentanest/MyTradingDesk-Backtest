package kiwoom

// Existing official ka10075/kt10000/kt10002/kt10003 fields, loopback only.
import (
	"context"
	"encoding/json"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"
)

func TestN18KiwoomSupervisedOriginalBindingAndNoTokenRetry(t *testing.T) {
	var oauth, originals, posts atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			oauth.Add(1)
			w.Write([]byte(`{"token":"fixture-token","expires_dt":"20260915100000","return_code":0}`))
		case "/api/dostk/acnt":
			originals.Add(1)
			if r.Header.Get("api-id") != "ka10075" {
				t.Error("original TR")
			}
			w.Write([]byte(`{"return_code":0,"oso":[{"acnt_no":"1234567890","ord_no":"0000001","stk_cd":"005930","io_tp_nm":"+매수","trde_tp":"지정가","oso_qty":"2","stex_tp":"1","sor_yn":"N"}]}`))
		case "/api/dostk/ordr":
			posts.Add(1)
			raw, _ := io.ReadAll(r.Body)
			var body map[string]any
			json.Unmarshal(raw, &body)
			switch r.Header.Get("api-id") {
			case "kt10000":
				if body["ord_qty"] != "1" {
					t.Error("new quantity")
				}
			case "kt10002":
				if body["mdfy_qty"] != "1" || body["orig_ord_no"] != "0000001" {
					t.Error("revise binding")
				}
			case "kt10003":
				if body["cncl_qty"] != "1" || body["orig_ord_no"] != "0000001" {
					t.Error("cancel binding")
				}
			default:
				t.Error("mutation TR")
			}
			w.Write([]byte(`{"return_code":8005,"return_msg":"fixture-token"}`))
		default:
			t.Error(r.URL.Path)
		}
	}))
	defer server.Close()
	clock := &n18Clock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
	client := NewClient(&config.Config{KiwoomProdApp: "fixture", KiwoomProdSec: "fixture", KiwoomProdAccount: "1234567890", KiwoomProdURL: server.URL})
	client.OrderGuard = &orderguard.Gate{Policy: orderguard.DefaultPolicy(), Clock: clock}
	for _, operation := range []orderguard.Operation{orderguard.New, orderguard.Revise, orderguard.Cancel} {
		store, e := orderguard.NewEvidenceStore(filepath.Join(t.TempDir(), "evidence"), clock)
		if e != nil {
			t.Fatal(e)
		}
		book := orderguard.NewPreparedBook(store)
		issuer, e := orderguard.NewIssuer(orderguard.DefaultPolicy(), clock)
		if e != nil {
			t.Fatal(e)
		}
		draft := orderguard.Draft{Provider: "kiwoom", Profile: "prod", Venue: "KRX", Phase: "after", Symbol: "005930", Side: "BUY", Operation: operation, Quantity: 1, Price: 70000, OrderType: "0"}
		if operation != orderguard.New {
			draft.OriginalOrder = "0000001"
		}
		if operation == orderguard.Cancel {
			draft.Price = 0
		}
		prepared, e := client.PrepareSupervised(context.Background(), book, draft)
		if e != nil {
			t.Fatal(e)
		}
		command, e := issuer.Prepare(prepared.Command)
		if e != nil {
			t.Fatal(e)
		}
		if e = issuer.Arm(orderguard.ClaimFor(command)); e != nil {
			t.Fatal(e)
		}
		before := posts.Load()
		result, e := client.SubmitSupervised(context.Background(), book, orderguard.Submission{Handle: prepared.Handle, Command: command}, issuer.Consume)
		if e != nil || !result.Sent || posts.Load() != before+1 {
			t.Fatalf("one physical attempt result=%+v err=%v", result, e)
		}
	}
	if posts.Load() != 3 || oauth.Load() != 1 || originals.Load() != 2 {
		t.Fatalf("oauth=%d originals=%d posts=%d", oauth.Load(), originals.Load(), posts.Load())
	}
}
