package handlers

import (
	"bytes"
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestExplicitStrategyCheckUsesDocumentThenTarget(t *testing.T) {
	calls := []string{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var body map[string]any
		json.NewDecoder(r.Body).Decode(&body)
		calls = append(calls, body["validation_mode"].(string))
		if r.URL.Path != "/api/strategy/check" {
			t.Errorf("unexpected path %s", r.URL.Path)
		}
		if body["validation_mode"] == "document" {
			w.Write([]byte(`{"document":{"valid":true},"wts_compatibility":{"status":"incompatible","signal_timeframe":"1m","blockers":[{"code":"MINUTE_REPRODUCIBILITY","path":"strategy","message":"kama"}],"warnings":[]}}`))
			return
		}
		context := body["context"].(map[string]any)
		if context["params"].(map[string]any)["period"] != float64(241) {
			t.Error("params changed")
		}
		w.Write([]byte(`{"document":{"valid":true},"execution":{"target":"lean","status":"unsupported","first_error":{"code":"LEAN_GRAPH_UNSUPPORTED","path":"strategy.graph","message":"graph"}}}`))
	}))
	defer server.Close()
	app := fiber.New()
	RegisterFiles(app.Group("/api/files"), &Deps{RustEngine: server.URL, LeanBacktest: server.URL})
	body := new(bytes.Buffer)
	form := multipart.NewWriter(body)
	file, _ := form.CreateFormFile("file", "strategy.yaml")
	file.Write([]byte("source bytes"))
	form.WriteField("validation_mode", "execution")
	form.WriteField("target", "lean")
	rawContext := `{"params":{"period":241}}`
	form.WriteField("context", rawContext)
	form.Close()
	req := httptest.NewRequest("POST", "/api/files/validate", body)
	req.Header.Set("Content-Type", form.FormDataContentType())
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var result struct {
		Data strategyCheckResult `json:"data"`
	}
	json.NewDecoder(resp.Body).Decode(&result)
	if len(calls) != 2 || calls[0] != "document" || calls[1] != "execution" {
		t.Fatalf("calls %v", calls)
	}
	if result.Data.SourceHash != strategySHA("source bytes") || result.Data.ContextHash != strategySHA(rawContext) {
		t.Fatal("source/context mismatch")
	}
	if !result.Data.Document.Valid || result.Data.Execution.Status != "unsupported" {
		t.Fatalf("%+v", result.Data)
	}
	wts := result.Data.WtsCompatibility
	if wts == nil || wts.Status != "incompatible" || wts.SignalTimeframe != "1m" || len(wts.Blockers) != 1 || wts.Blockers[0].Code != "MINUTE_REPRODUCIBILITY" {
		t.Fatalf("WTS verdict from the document call must survive the target call: %+v", wts)
	}
}
func TestExplicitStrategyCheckFailureIsUnavailable(t *testing.T) {
	app := fiber.New()
	app.Post("/check", func(c *fiber.Ctx) error { return explicitStrategyCheck(c, &Deps{}, "source", "document") })
	req := httptest.NewRequest("POST", "/check", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var result struct {
		Success bool                `json:"success"`
		Data    strategyCheckResult `json:"data"`
	}
	json.NewDecoder(resp.Body).Decode(&result)
	if result.Success || result.Data.Document != nil || result.Data.WtsCompatibility != nil || result.Data.Execution.Status != "unavailable" {
		t.Fatalf("false acceptance: %+v", result)
	}
}
