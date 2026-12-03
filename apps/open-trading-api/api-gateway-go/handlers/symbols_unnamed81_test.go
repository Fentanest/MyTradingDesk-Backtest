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

// Production-shaped LS replies: g3190 group-1 rows carry no venue name.
// g3104 names the venue (Korean) only for ZNY1/ZAM1; ZZV1 stays nameless.
type fakeLSOverseasUnnamed81Client struct{}

func (fakeLSOverseasUnnamed81Client) Call(ctx context.Context, profile, resourceURL, trCD string, body map[string]any) ([]byte, map[string]any, error) {
	in, _ := body["g3104InBlock"].(map[string]any)
	symbol, _ := in["symbol"].(string)
	block := map[string]any{"keysymbol": "81" + symbol, "exchcd": "81", "symbol": symbol, "engname": symbol + " INC", "currency": "USD"}
	switch symbol {
	case "ZNY1":
		block["exchange_name"] = "뉴욕"
	case "ZAM1":
		block["exchange_name"] = "아멕스"
	case "ZZV1":
	}
	if in["exchcd"] != "81" {
		return nil, map[string]any{"rsp_cd": "IGW40011"}, nil
	}
	payload := map[string]any{"rsp_cd": "00000", "g3104OutBlock": block}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func (fakeLSOverseasUnnamed81Client) CallWithContinuation(ctx context.Context, profile, resourceURL, trCD string, body map[string]any, continuationKey string) ([]byte, map[string]any, error) {
	in, _ := body["g3190InBlock"].(map[string]any)
	rows := []any{}
	if in["exgubun"] == "1" {
		for _, symbol := range []string{"ZZV1", "ZNY1", "ZAM1", "KO", "NET"} {
			row := map[string]any{
				"keysymbol": "81" + symbol, "natcode": "US", "exchcd": "81", "symbol": symbol,
				"seccode": "81" + symbol, "engname": symbol + " INC", "currency": "USD",
			}
			if symbol == "NET" {
				row["korname"], row["engname"] = "클라우드플레어", "CLOUDFLARE INC"
			}
			rows = append(rows, row)
		}
	}
	payload := map[string]any{
		"rsp_cd":         "00000",
		"g3190OutBlock":  map[string]any{"natcode": "US", "exgubun": in["exgubun"], "cts_value": "", "rec_count": len(rows)},
		"g3190OutBlock1": rows,
		"_ls_transport":  map[string]any{"tr_cont": "N"},
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

// settleLSOverseasStore waits for background master refreshes and disk cache
// writes before t.TempDir() is removed.
func settleLSOverseasStore(t *testing.T, store *lsOverseasSymbolStore) {
	t.Helper()
	t.Cleanup(func() {
		deadline := time.Now().Add(20 * time.Second)
		for time.Now().Before(deadline) {
			store.mu.RLock()
			busy := false
			for _, state := range store.refresh {
				busy = busy || state.loading
			}
			for _, probe := range store.probes {
				select {
				case <-probe.done:
				default:
					busy = true
				}
			}
			store.mu.RUnlock()
			if !busy {
				return
			}
			time.Sleep(10 * time.Millisecond)
		}
		t.Error("background symbol work did not finish")
	})
}

type unnamed81Result struct {
	exchanges map[string]string
	partial   bool
	warning   string
	hasMaster bool
}

func newUnnamed81App(t *testing.T) func(query, exchange string) unnamed81Result {
	t.Helper()
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: fakeLSOverseasUnnamed81Client{}}
	settleLSOverseasStore(t, store)
	app := fiber.New()
	app.Get("/search", lsOverseasSymbolSearchHandler(store))
	return func(query, exchange string) unnamed81Result {
		t.Helper()
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/search?q="+url.QueryEscape(query)+"&exchange="+url.QueryEscape(exchange)+"&limit=50", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		var body struct {
			Items   []struct{ Symbol, Exchange string } `json:"items"`
			Partial bool                                `json:"partial"`
			Warning string                              `json:"warning"`
			Master  string                              `json:"master_fetched_at"`
		}
		if err := json.NewDecoder(resp.Body).Decode(&body); err != nil || resp.StatusCode != http.StatusOK {
			t.Fatalf("q=%s exchange=%s status=%d err=%v", query, exchange, resp.StatusCode, err)
		}
		out := unnamed81Result{exchanges: map[string]string{}, partial: body.Partial, warning: body.Warning, hasMaster: body.Master != ""}
		for _, item := range body.Items {
			out.exchanges[item.Symbol] = item.Exchange
		}
		return out
	}
}

// settled repeats a search until the master is loaded (cold start answers from probes).
func settled(t *testing.T, search func(string, string) unnamed81Result, query, exchange string) unnamed81Result {
	t.Helper()
	deadline := time.Now().Add(15 * time.Second)
	for {
		got := search(query, exchange)
		if got.hasMaster || time.Now().After(deadline) {
			return got
		}
		time.Sleep(20 * time.Millisecond)
	}
}

func TestLSOverseasUnnamedGroup81RowIsNotConfirmedAsNYSEOrAMEX(t *testing.T) {
	search := newUnnamed81App(t)
	settled(t, search, "ZZV1", "1")
	for _, exchange := range []string{"nyse", "nys", "amex", "ams", "nasdaq"} {
		if got := search("ZZV1", exchange); len(got.exchanges) != 0 {
			t.Fatalf("exchange=%s returned unconfirmed row: %v", exchange, got.exchanges)
		}
		if got := search("ZZV", exchange); len(got.exchanges) != 0 { // name/prefix search
			t.Fatalf("exchange=%s prefix returned unconfirmed row: %v", exchange, got.exchanges)
		}
	}
	// LS group aliases keep the LS-sourced row with no venue claimed; g3104
	// named none either, so the exact-ticker answer is partial.
	for _, exchange := range []string{"81", "1", "all"} {
		got := settled(t, search, "ZZV1", exchange)
		if venue, ok := got.exchanges["ZZV1"]; !ok || venue != "" || !got.partial {
			t.Fatalf("exchange=%s ZZV1=%q ok=%v partial=%v, want kept, unconfirmed, partial", exchange, venue, ok, got.partial)
		}
	}
}

// The nameless g3190 group-1 row gets its venue from g3104 (exact ticker) or
// from the verified assist table (KO), never by default.
func TestLSOverseasUnnamedGroup81VenueConfirmedByG3104OrAssist(t *testing.T) {
	search := newUnnamed81App(t)
	settled(t, search, "ZNY1", "all")
	for _, tc := range []struct{ query, exchange, symbol, want string }{
		{"ZNY1", "all", "ZNY1", "NYS"},
		{"ZAM1", "all", "ZAM1", "AMS"},
		{"ZNY1", "81", "ZNY1", "NYS"},
		{"ZNY1", "nyse", "ZNY1", "NYS"},
		{"ZNY1", "amex", "ZNY1", ""},
		{"ZAM1", "amex", "ZAM1", "AMS"},
		{"ZAM1", "nyse", "ZAM1", ""},
		{"KO", "all", "KO", "NYS"},
		{"코카콜라", "nyse", "KO", "NYS"},
		{"코카콜라", "amex", "KO", ""},
	} {
		got := settled(t, search, tc.query, tc.exchange)
		venue, ok := got.exchanges[tc.symbol]
		if tc.want == "" && ok || tc.want != "" && venue != tc.want {
			t.Fatalf("q=%s exchange=%s %s=%q present=%v want %q (all=%v)", tc.query, tc.exchange, tc.symbol, venue, ok, tc.want, got.exchanges)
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

// A venue-less row the assist table cannot place (NET, no g3104 for a name
// search) is returned unconfirmed and flagged partial with a warning, so the
// UI can tell it from "no such symbol".
func TestLSOverseasUnconfirmedRowFromNameSearchIsPartialWithWarning(t *testing.T) {
	search := newUnnamed81App(t)
	settled(t, search, "ZZV1", "1")
	got := settled(t, search, "클라우드플레어", "1")
	if venue, ok := got.exchanges["NET"]; !ok || venue != "" || !got.partial || got.warning == "" {
		t.Fatalf("NET=%q ok=%v partial=%v warning=%q", venue, ok, got.partial, got.warning)
	}
	if got := search("클라우드플레어", "nyse"); len(got.exchanges) != 0 {
		t.Fatalf("explicit nyse leaked unconfirmed row: %v", got.exchanges)
	}
}
