// N18 original-order proof uses the actual coordinator client with synthetic rows.
package ls

import (
	"context"
	"encoding/json"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestN18LSOriginalProofBeforeImmutablePreparation(t *testing.T) {
	for _, scenario := range []string{"new", "revise", "cancel", "wrong_venue", "wrong_side", "short_quantity", "duplicate", "wrong_type"} {
		t.Run(scenario, func(t *testing.T) {
			queries, prepares := 0, 0
			key := []byte(strings.Repeat("s", 32))
			client := v2TestClient(t, func(w http.ResponseWriter, r *http.Request) {
				raw, _ := io.ReadAll(r.Body)
				if r.URL.Path == "/internal/n18/prepare" {
					prepares++
					if !orderguard.Verify(key, "prepare", raw, r.Header.Get("X-N18-Signature")) {
						t.Error("signature")
					}
					var q orderguard.LSPreparation
					if err := orderguard.StrictDecode(raw, &q); err != nil {
						t.Fatal(err)
					}
					expected := map[string]string{"new": "CSPAT00601", "revise": "CSPAT00701", "cancel": "CSPAT00801"}[scenario]
					if q.TR != expected {
						t.Errorf("TR=%s", q.TR)
					}
					payload, sig := orderguard.RPCResponse(key, "prepare", raw, orderguard.Prepared{Handle: "fixture-handle"}, nil)
					w.Header().Set("X-N18-Signature", sig)
					w.Write(payload)
					return
				}
				queries++
				var q executeV2Request
				if err := json.Unmarshal(raw, &q); err != nil || q.TR != "t0425" {
					t.Fatalf("query %s", raw)
				}
				row := map[string]any{"ordno": "123", "expcode": "005930", "medosu": "2", "exchname": "KRX", "hogagb": "00", "ordrem": "2"}
				switch scenario {
				case "wrong_venue":
					row["exchname"] = "NXT"
				case "wrong_side":
					row["medosu"] = "1"
				case "short_quantity":
					row["ordrem"] = "0"
				case "wrong_type":
					row["hogagb"] = "03"
				}
				rows := []any{row}
				if scenario == "duplicate" {
					rows = append(rows, row)
				}
				body, _ := json.Marshal(map[string]any{"rsp_cd": "00000", "t0425OutBlock": map[string]any{"cts_ordno": ""}, "t0425OutBlock1": rows})
				json.NewEncoder(w).Encode(executeV2Response{RequestID: q.RequestID, TR: q.TR, Status: 200, Result: "success", Payload: body, Headers: map[string]string{"tr_cont": "N"}})
			})
			client.cfg.LSProdAccountPassword = "fixture-password"
			d := orderguard.Draft{Provider: "ls", Profile: "prod", Venue: "KRX", Phase: "after", Symbol: "005930", Side: "BUY", Operation: orderguard.Cancel, OriginalOrder: "000123", Quantity: 1, Price: 0, OrderType: "00"}
			if scenario == "new" {
				d.Operation = orderguard.New
				d.OriginalOrder = ""
				d.Price = 70000
			}
			if scenario == "revise" {
				d.Operation = orderguard.Revise
				d.Price = 70000
			}
			_, err := client.PrepareSupervised(context.Background(), d)
			valid := scenario == "new" || scenario == "revise" || scenario == "cancel"
			if (err == nil) != valid || prepares != map[bool]int{true: 1, false: 0}[valid] {
				t.Fatalf("err=%v prepare=%d", err, prepares)
			}
			wantQueries := 1
			if scenario == "new" {
				wantQueries = 0
			}
			if queries != wantQueries {
				t.Fatalf("queries=%d", queries)
			}
		})
	}
}
