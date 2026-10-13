package kis

// HALT-1 is a PROD-only status read. It shares PROD's collection lease/rate
// budget with MK-4 but does not extend MK-4's two key-selecting candle tuples.
import (
	"context"
	"fmt"
	"net/http"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
)

const haltStatusPath = "/uapi/domestic-stock/v1/quotations/inquire-price"
const haltStatusTR = "FHKST01010100"

func haltStatusTuple(origin, method, path, tr string) bool {
	return origin == "ingestion" && method == http.MethodGet && path == haltStatusPath && tr == haltStatusTR
}

func (c *Client) HaltStatusReady(ctx context.Context) error {
	if c == nil || c.auth == nil {
		return fmt.Errorf("KIS status authentication unavailable")
	}
	if err := c.auth.CollectionTokenReady(); err != nil {
		return err
	}
	_, err := c.auth.Token(auth.WithKISOrigin(ctx, "ingestion"), "default", "prod")
	return err
}

func (c *Client) HaltStatus(ctx context.Context, symbol string) ([]byte, error) {
	if len(symbol) != 6 {
		return nil, fmt.Errorf("invalid status symbol")
	}
	for _, ch := range symbol {
		if !(ch >= '0' && ch <= '9' || ch >= 'A' && ch <= 'Z') {
			return nil, fmt.Errorf("invalid status symbol")
		}
	}
	raw, _, err := c.callWithHeadersLimitHook(context.WithValue(auth.WithKISOrigin(ctx, "ingestion"), haltStatusContextKey{}, true), "default", "prod", http.MethodGet,
		haltStatusPath, haltStatusTR, map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": symbol}, nil, nil, 1, nil)
	return raw, err
}

type haltStatusContextKey struct{}
