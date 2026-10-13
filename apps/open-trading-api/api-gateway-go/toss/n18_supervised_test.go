// Actual Toss original responses precede frozen amend/cancel physical sends.
// A whole-remainder cancel cannot use a partial-quantity approved preview.
package toss

import (
	"context"
	"encoding/json"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"sync/atomic"
	"testing"
)

func TestN18TossSupervisedOriginalAndWholeCancel(t *testing.T) {
	for _, scenario := range []string{"revise", "cancel", "partial_cancel", "wrong_side", "wrong_currency", "filled"} {
		t.Run(scenario, func(t *testing.T) {
			var posts, originals atomic.Int64
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				switch r.URL.Path {
				case "/oauth2/token":
					w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
				case "/api/v1/accounts":
					w.Write([]byte(`{"result":[{"accountNo":"fixture-account","accountSeq":77,"accountType":"BROKERAGE"}]}`))
				case "/api/v1/stocks":
					w.Write([]byte(`{"result":[{"symbol":"005930","market":"KOSPI","currency":"KRW","status":"ACTIVE"}]}`))
				case "/api/v1/orders/original":
					originals.Add(1)
					if r.Header.Get("X-Tossinvest-Account") != "77" {
						t.Error("original account")
					}
					row := map[string]any{"orderId": "original", "symbol": "005930", "side": "BUY", "currency": "KRW", "quantity": "3", "execution": map[string]any{"filledQuantity": "1"}, "orderType": "LIMIT", "timeInForce": "DAY", "status": "PARTIAL_FILLED"}
					switch scenario {
					case "wrong_side":
						row["side"] = "SELL"
					case "wrong_currency":
						row["currency"] = "USD"
					case "filled":
						row["status"] = "FILLED"
					}
					json.NewEncoder(w).Encode(map[string]any{"result": row})
				case "/api/v1/orders/original/modify", "/api/v1/orders/original/cancel":
					posts.Add(1)
					var body map[string]any
					json.NewDecoder(r.Body).Decode(&body)
					if scenario == "cancel" && len(body) != 0 {
						t.Error("whole cancel body")
					}
					if scenario == "revise" && (body["quantity"] != "1" || body["price"] != "70000") {
						t.Error("frozen amend body")
					}
					w.WriteHeader(401)
					w.Write([]byte(`{"error":"fixture token rejected"}`))
				default:
					t.Error(r.URL.Path)
					w.WriteHeader(404)
				}
			}))
			defer server.Close()
			client := testClient(server.URL)
			store, err := orderguard.NewEvidenceStore(filepath.Join(t.TempDir(), "evidence"), nil)
			if err != nil {
				t.Fatal(err)
			}
			book := orderguard.NewPreparedBook(store)
			draft := orderguard.Draft{Provider: "toss", Profile: "prod", Venue: "SOR", Phase: "after", Symbol: "005930", Side: "BUY", Operation: orderguard.Cancel, OriginalOrder: "original", Quantity: 2, Price: 0, OrderType: "LIMIT"}
			if scenario == "revise" {
				draft.Operation = orderguard.Revise
				draft.Quantity = 1
				draft.Price = 70000
			}
			if scenario == "partial_cancel" {
				draft.Quantity = 1
			}
			prepared, err := client.PrepareSupervised(context.Background(), book, draft)
			valid := scenario == "revise" || scenario == "cancel"
			if (err == nil) != valid || originals.Load() != 1 || posts.Load() != 0 {
				t.Fatalf("prepare err=%v originals=%d posts=%d", err, originals.Load(), posts.Load())
			}
			if !valid {
				return
			}
			issuer, err := orderguard.NewIssuer(orderguard.DefaultPolicy(), nil)
			if err != nil {
				t.Fatal(err)
			}
			command, err := issuer.Prepare(prepared.Command)
			if err != nil {
				t.Fatal(err)
			}
			if err = issuer.Arm(orderguard.ClaimFor(command)); err != nil {
				t.Fatal(err)
			}
			submission := orderguard.Submission{Handle: prepared.Handle, Command: command}
			result, err := client.SubmitSupervised(context.Background(), book, submission, issuer.Consume)
			if err != nil || !result.Sent || result.Status != 401 || posts.Load() != 1 {
				t.Fatalf("submit err=%v result=%+v posts=%d", err, result, posts.Load())
			}
			if _, err = client.SubmitSupervised(context.Background(), book, submission, issuer.Consume); err == nil || posts.Load() != 1 {
				t.Fatal("retry")
			}
		})
	}
}
