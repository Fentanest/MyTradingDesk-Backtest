package ls

import (
	"net/http"
	"strings"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

// P1: the order-account Available() gate was removed with the LS order path;
// the calendar/query transport must still need only coordinator configuration.
func TestQueryAvailablePreservesOrderAccountGuard(t *testing.T) {
	c := &Client{cfg: &config.Config{}, coordinatorURL: "http://fixture.invalid", coordinatorHTTP: &http.Client{}, coordinatorSecret: []byte(strings.Repeat("x", 32))}
	if !c.QueryAvailable("prod") {
		t.Fatal("query must not require an order account")
	}
	c.coordinatorSecret = nil
	if c.QueryAvailable("prod") {
		t.Fatal("missing auth configuration must fail closed")
	}
	if (*Client)(nil).QueryAvailable("prod") || c.QueryAvailable("mock") {
		t.Fatal("nil/non-prod query transport must fail closed")
	}
}
