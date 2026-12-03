package handlers

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

// LS g3190/g3104 reply for a group-81 row that names no venue.
type fakeLSOverseasUnnamed81Client struct{}

func (fakeLSOverseasUnnamed81Client) Call(ctx context.Context, profile, resourceURL, trCD string, body map[string]any) ([]byte, map[string]any, error) {
	payload := map[string]any{"rsp_cd": "00000", "g3104OutBlock": map[string]any{
		"keysymbol": "81ZZV1", "exchcd": "81", "symbol": "ZZV1", "engname": "UNNAMED VENUE INC", "currency": "USD",
	}}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func (fakeLSOverseasUnnamed81Client) CallWithContinuation(ctx context.Context, profile, resourceURL, trCD string, body map[string]any, continuationKey string) ([]byte, map[string]any, error) {
	payload := map[string]any{
		"rsp_cd":        "00000",
		"g3190OutBlock": map[string]any{"natcode": "US", "exgubun": "1", "cts_value": "", "rec_count": 1},
		"g3190OutBlock1": []any{map[string]any{
			"keysymbol": "81ZZV1", "natcode": "US", "exchcd": "81", "symbol": "ZZV1",
			"engname": "UNNAMED VENUE INC", "currency": "USD",
		}},
		"_ls_transport": map[string]any{"tr_cont": "N"},
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func TestLSOverseasUnnamedGroup81RowIsNotConfirmedAsNYSEOrAMEX(t *testing.T) {
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: fakeLSOverseasUnnamed81Client{}}
	app := fiber.New()
	app.Get("/search", lsOverseasSymbolSearchHandler(store))
	search := func(exchange string) map[string]string {
		t.Helper()
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/search?q=ZZV1&exchange="+url.QueryEscape(exchange)+"&limit=50", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		var body struct {
			Items []struct{ Symbol, Exchange string } `json:"items"`
		}
		if err := json.NewDecoder(resp.Body).Decode(&body); err != nil || resp.StatusCode != http.StatusOK {
			t.Fatalf("exchange=%s status=%d err=%v", exchange, resp.StatusCode, err)
		}
		out := map[string]string{}
		for _, item := range body.Items {
			out[item.Symbol] = item.Exchange
		}
		return out
	}
	for _, exchange := range []string{"nyse", "nys", "amex", "ams", "nasdaq"} {
		if got := search(exchange); len(got) != 0 {
			t.Fatalf("exchange=%s returned unconfirmed row: %v", exchange, got)
		}
	}
	// LS group aliases and "all" keep the LS-sourced row, with no venue claimed.
	for _, exchange := range []string{"81", "1", "all"} {
		deadline := time.Now().Add(15 * time.Second)
		var got map[string]string
		for {
			got = search(exchange)
			if _, ok := got["ZZV1"]; ok || time.Now().After(deadline) {
				break
			}
			time.Sleep(20 * time.Millisecond)
		}
		if venue, ok := got["ZZV1"]; !ok || venue != "" {
			t.Fatalf("exchange=%s ZZV1=%q ok=%v, want kept with empty exchange", exchange, venue, ok)
		}
	}
}

// A v1 cache guessed NYS for venue-less group 81 rows; it must not be reused.
func TestLSOverseasLegacyCacheIsNotReused(t *testing.T) {
	root := t.TempDir()
	store := &lsOverseasSymbolStore{root: root, client: fakeLSOverseasUnnamed81Client{}}
	legacy, _ := json.Marshal(map[string]any{
		"source": "ls-g3190", "natcode": "US", "exgubun": "1", "fetched_at": time.Now().Format(time.RFC3339),
		"items": []any{map[string]any{"symbol": "ZZV1", "exchange": "NYS", "exchange_name": "NYSE", "exchcd": "81"}},
	})
	if err := os.WriteFile(store.cachePath("US", "1"), legacy, 0o644); err != nil {
		t.Fatal(err)
	}
	if items, _, found := store.loadDisk("US", "1"); found {
		t.Fatalf("legacy cache reused: %v", items)
	}
}
