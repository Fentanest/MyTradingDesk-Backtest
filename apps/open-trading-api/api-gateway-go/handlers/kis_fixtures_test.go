package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func fixtureBytes(t *testing.T, trID, scenario string) []byte {
	t.Helper()

	path := filepath.Join("..", "..", "tests", "fixtures", "kis", trID, scenario+".json")
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read fixture %s: %v", path, err)
	}
	return body
}

func TestDomesticPriceFixtureNormalization(t *testing.T) {
	t.Parallel()

	out, err := normalizedPrice(nil, "FHKST01010100", fixtureBytes(t, "FHKST01010100", "success"))
	if err != nil {
		t.Fatalf("normalizedPrice returned error: %v", err)
	}

	data := out["data"].(fiber.Map)
	if data["price"] != 296000 || data["change_rate"] != 4.23 || data["foreign_ownership"] != 48.85 {
		t.Fatalf("unexpected normalized price payload: %#v", data)
	}
	if data["per"] != 45.09 || data["pbr"] != 4.63 || data["eps"] != 6564 || data["bps"] != 63997 || data["credit_ratio"] != 0.35 {
		t.Fatalf("unexpected normalized price payload: %#v", data)
	}
}

func TestDomesticOrderbookFixtureNormalization(t *testing.T) {
	t.Parallel()

	out, err := normalizedOrderbook(nil, "FHKST01010200", fixtureBytes(t, "FHKST01010200", "success"), "005930")
	if err != nil {
		t.Fatalf("normalizedOrderbook returned error: %v", err)
	}

	data := out["data"].(fiber.Map)
	askPrices := data["ask_prices"].([]int)
	if len(askPrices) != 10 || askPrices[0] != 296000 || data["expected_price"] != 296000 {
		t.Fatalf("unexpected normalized orderbook payload: %#v", data)
	}
}

func TestBalanceFixtureNormalization(t *testing.T) {
	t.Parallel()

	holdings, summary, err := balanceParts(fixtureBytes(t, "VTTC8434R", "success"))
	if err != nil {
		t.Fatalf("balanceParts returned error: %v", err)
	}
	if len(holdings) != 1 {
		t.Fatalf("expected 1 holding after zero-qty filtering, got %d", len(holdings))
	}
	if summary["deposit"] != 1500000 || summary["profit_loss_formatted"] != "+14,400원" {
		t.Fatalf("unexpected balance summary: %#v", summary)
	}
}

func TestPendingFixtureNormalization(t *testing.T) {
	t.Parallel()

	out, err := normalizedPending("VTTC8001R", fixtureBytes(t, "VTTC8001R", "pending"))
	if err != nil {
		t.Fatalf("normalizedPending returned error: %v", err)
	}

	data := out["data"].(fiber.Map)
	orders := data["orders"].([]fiber.Map)
	if len(orders) != 1 {
		t.Fatalf("expected deduped pending order list, got %#v", orders)
	}
	if orders[0]["order_no"] != "1001" || orders[0]["unfilled_qty"] != 6 {
		t.Fatalf("unexpected pending order payload: %#v", orders[0])
	}
}

func TestOrderHistoryFixtureNormalization(t *testing.T) {
	t.Parallel()

	out, err := normalizedOrderHistory("VTTC8001R", fixtureBytes(t, "VTTC8001R", "pending"))
	if err != nil {
		t.Fatalf("normalizedOrderHistory returned error: %v", err)
	}

	data := out["data"].(fiber.Map)
	orders := data["orders"].([]fiber.Map)
	if len(orders) != 2 {
		t.Fatalf("expected deduped order history rows, got %#v", orders)
	}
	if orders[0]["order_no"] != "1002" || orders[0]["status"] != "filled" {
		t.Fatalf("unexpected newest order row: %#v", orders[0])
	}
	if orders[1]["order_no"] != "1001" || orders[1]["status"] != "partial" {
		t.Fatalf("unexpected partial order row: %#v", orders[1])
	}
}

func TestBuyableFixtureNormalization(t *testing.T) {
	t.Parallel()

	out, err := normalizedBuyable("VTTC8908R", fixtureBytes(t, "VTTC8908R", "success"), "005930", 71000)
	if err != nil {
		t.Fatalf("normalizedBuyable returned error: %v", err)
	}

	data := out["data"].(fiber.Map)
	if data["amount"] != 1250000 || data["quantity"] != 17 || data["amount_formatted"] != "1,250,000원" {
		t.Fatalf("unexpected buyable payload: %#v", data)
	}
}

func TestCapturedQuoteFixturesExposeSuccessfulPayloads(t *testing.T) {
	t.Parallel()

	type fixtureExpectation struct {
		trID         string
		scenario     string
		requiredKeys []string
	}

	fixtures := []fixtureExpectation{
		{trID: "FHKST03010100", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "FHKST03010230", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "FHKST03010200", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "HHDFS00000300", scenario: "success", requiredKeys: []string{"output"}},
		{trID: "HHDFS76950200", scenario: "success", requiredKeys: []string{"output2"}},
	}

	for _, fixture := range fixtures {
		fixture := fixture
		t.Run(fixture.trID, func(t *testing.T) {
			t.Parallel()

			var payload map[string]any
			if err := json.Unmarshal(fixtureBytes(t, fixture.trID, fixture.scenario), &payload); err != nil {
				t.Fatalf("unmarshal fixture %s/%s: %v", fixture.trID, fixture.scenario, err)
			}
			if payload["rt_cd"] != "0" {
				t.Fatalf("fixture %s/%s rt_cd=%v", fixture.trID, fixture.scenario, payload["rt_cd"])
			}
			for _, key := range fixture.requiredKeys {
				value, ok := payload[key]
				if !ok {
					t.Fatalf("fixture %s/%s missing %s", fixture.trID, fixture.scenario, key)
				}
				switch typed := value.(type) {
				case []any:
					if len(typed) == 0 {
						t.Fatalf("fixture %s/%s has empty %s", fixture.trID, fixture.scenario, key)
					}
				case map[string]any:
					if len(typed) == 0 {
						t.Fatalf("fixture %s/%s has empty %s", fixture.trID, fixture.scenario, key)
					}
				}
			}
		})
	}
}
