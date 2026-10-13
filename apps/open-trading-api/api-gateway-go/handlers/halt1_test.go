package handlers

import (
	"github.com/gofiber/fiber/v2"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestHALT1PrivateStatusBoundary(t *testing.T) {
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{})
	for _, tc := range []struct {
		path string
		want int
	}{
		{"/internal/candle-ingestion/domestic-halt/ready", 503},
		{"/internal/candle-ingestion/domestic-halt/005930", 503},
		{"/internal/candle-ingestion/domestic-halt/invalid", 400},
		{"/api/candle-ingestion/domestic-halt/005930", 404},
	} {
		res, err := app.Test(httptest.NewRequest(http.MethodGet, tc.path, nil))
		if err != nil {
			t.Fatal(err)
		}
		res.Body.Close()
		if res.StatusCode != tc.want {
			t.Errorf("%s: got %d want %d", tc.path, res.StatusCode, tc.want)
		}
	}
}
