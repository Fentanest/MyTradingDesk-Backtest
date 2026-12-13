package handlers

import (
	"bytes"
	"io"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestStrategySignalPreviewProxiesPostAndKeepsUpstreamError(t *testing.T) {
	t.Parallel()
	var gotPath, gotBody string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		gotPath = r.URL.Path
		raw, _ := io.ReadAll(r.Body)
		gotBody = string(raw)
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusUnprocessableEntity)
		_, _ = w.Write([]byte(`{"status":"error","code":"STRATEGY_INVALID","message":"bad"}`))
	}))
	defer server.Close()

	app := fiber.New()
	api := app.Group("/api")
	RegisterStrategySignalPreview(api, &Deps{RustEngine: server.URL})
	req := httptest.NewRequest(http.MethodPost, "/api/strategy/signal-preview", bytes.NewBufferString(`{"symbol":"005930"}`))
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if resp.StatusCode != http.StatusUnprocessableEntity {
		t.Fatalf("status=%d body=%s", resp.StatusCode, body)
	}
	if gotPath != "/api/strategy/signal-preview" || gotBody != `{"symbol":"005930"}` {
		t.Fatalf("upstream path=%q body=%q", gotPath, gotBody)
	}
	if !bytes.Contains(body, []byte("STRATEGY_INVALID")) {
		t.Fatalf("upstream error lost: %s", body)
	}
}

func TestStrategySignalPreviewRejectsGetAndDelete(t *testing.T) {
	t.Parallel()
	app := fiber.New()
	RegisterStrategySignalPreview(app.Group("/api"), &Deps{RustEngine: "http://127.0.0.1:1"})
	for _, method := range []string{http.MethodGet, http.MethodDelete} {
		resp, err := app.Test(httptest.NewRequest(method, "/api/strategy/signal-preview", nil))
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		if resp.StatusCode != http.StatusMethodNotAllowed {
			t.Fatalf("%s status=%d", method, resp.StatusCode)
		}
	}
}
