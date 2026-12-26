package credentialstatus

import (
	"encoding/json"
	"testing"
)

func TestNormalizeStrategyParamsAndWorkspaceStocks(t *testing.T) {
	params := NormalizeStrategyParams(map[string]StrategyParamDef{
		"b_ratio": {Type: "float", Description: "Ratio"},
		"a_days":  {Type: "int", Label: "Days"},
	})
	if len(params) != 2 || params[0].Name != "a_days" || params[0].Step != 1 || params[1].Label != "Ratio" || params[1].Step != 0.1 {
		t.Fatalf("unexpected params: %+v", params)
	}

	stocks := NormalizeWorkspaceStocks([]WorkspaceStoredStock{
		{Code: " aapl ", Name: ""},
		{Code: "AAPL", Name: "Apple"},
		{Code: "   ", Name: "blank"},
		{Code: "005930", Name: "삼성전자"},
	})
	if len(stocks) != 2 || stocks[0].Code != "aapl" || stocks[0].Name != "Apple" || stocks[1].Code != "005930" {
		t.Fatalf("unexpected stocks: %+v", stocks)
	}
}

func TestHealthAndCredentialStatusHelpers(t *testing.T) {
	src := map[string]any{"nested": map[string]any{"k": "v"}}
	cloned := CloneJSONMap(src)
	cloned["nested"].(map[string]any)["k"] = "mutated"
	if src["nested"].(map[string]any)["k"] != "v" {
		t.Fatalf("CloneJSONMap did not deep clone")
	}

	if NormalizedHealthStatus(503, map[string]any{"status": "ok"}) != "unhealthy" {
		t.Fatalf("expected unhealthy for 503")
	}
	if NormalizedHealthStatus(200, map[string]any{"status": "ready"}) != "healthy" {
		t.Fatalf("expected healthy for ready")
	}
	if NormalizedHealthStatus(200, map[string]any{"status": "degraded"}) != "degraded" {
		t.Fatalf("expected degraded")
	}

	items := CredentialPayloadItems(map[string]any{
		"credentials": []any{
			map[string]any{"id": "kis:prod", "owner": "api-gateway", "configured": true, "last_observed_at": "2026-07-01T00:00:00Z"},
			map[string]any{"id": "", "owner": "api-gateway"},
		},
	})
	if len(items) != 1 || items[0]["masked_value"] != "••••" || items[0]["last_observed_at"] != "2026-07-01T00:00:00Z" {
		t.Fatalf("unexpected credential items: %#v", items)
	}

	if n, ok := AsNonNegativeInt(float64(7)); !ok || n != 7 {
		t.Fatalf("AsNonNegativeInt float64: got %d, %v", n, ok)
	}
	if n, ok := AsNonNegativeInt(json.Number("42")); !ok || n != 42 {
		t.Fatalf("AsNonNegativeInt json.Number: got %d, %v", n, ok)
	}
	if _, ok := AsNonNegativeInt(-1); ok {
		t.Fatalf("expected false for negative int")
	}
}
