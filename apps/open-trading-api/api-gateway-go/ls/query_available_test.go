package ls

import (
	"net/http"
	"strings"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestQueryAvailablePreservesOrderAccountGuard(t *testing.T) {
	c := &Client{cfg: &config.Config{}, coordinatorURL: "http://fixture.invalid", coordinatorHTTP: &http.Client{}, coordinatorSecret: []byte(strings.Repeat("x", 32))}
	if !c.QueryAvailable("prod") || c.Available("prod") {
		t.Fatal("query must not require an order account")
	}
	c.cfg.LSProdAccount = "12345678"
	if !c.Available("prod") {
		t.Fatal("configured order account must retain availability")
	}
	c.coordinatorSecret = nil
	if c.QueryAvailable("prod") {
		t.Fatal("missing auth configuration must fail closed")
	}
	if (*Client)(nil).QueryAvailable("prod") || c.QueryAvailable("mock") {
		t.Fatal("nil/non-prod query transport must fail closed")
	}
}
