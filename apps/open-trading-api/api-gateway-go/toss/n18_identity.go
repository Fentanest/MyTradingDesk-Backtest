package toss

// N18 accepts market evidence only from successful official StockInfo and
// account-bound Order responses (tracked toss_openapi.json). Caller symbols,
// route names and market/venue strings cannot populate this cache. No broker
// discovery call is made while deciding an unknown blocked mutation.
import (
	"encoding/json"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"net/http"
	"net/url"
	"strings"
	"time"
)

type n18Product struct {
	market  orderguard.Market
	expires time.Time
}
type n18Original struct {
	symbol  string
	account string
	market  orderguard.Market
	expires time.Time
}

func stockMarket(value string) orderguard.Market {
	switch value {
	case "KOSPI", "KOSDAQ", "KR_ETC":
		return orderguard.Domestic
	case "NYSE", "NASDAQ", "AMEX", "US_ETC":
		return orderguard.Foreign
	}
	return orderguard.Unknown
}
func (c *Client) n18Observe(profile, path, account string, result any) {
	u, e := url.Parse(path)
	if e != nil {
		return
	}
	now := c.OrderGuard.Now()
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.n18Products == nil {
		c.n18Products = map[string]n18Product{}
	}
	if c.n18Originals == nil {
		c.n18Originals = map[string]n18Original{}
	}
	if u.Path == "/api/v1/stocks" {
		rows, ok := result.([]any)
		if !ok {
			return
		}
		seen := map[string]bool{}
		for _, raw := range rows {
			row, ok := raw.(map[string]any)
			if !ok {
				continue
			}
			symbol, _ := row["symbol"].(string)
			if symbol == "" {
				continue
			}
			// Ambiguous/latest-invalid official evidence revokes prior proof.
			delete(c.n18Products, symbol)
			if seen[symbol] {
				continue
			}
			seen[symbol] = true
			market, _ := row["market"].(string)
			status, _ := row["status"].(string)
			currency, _ := row["currency"].(string)
			m := stockMarket(market)
			if symbol == "" || status != "ACTIVE" || m == orderguard.Unknown || m == orderguard.Foreign && currency != "USD" || m == orderguard.Domestic && currency != "KRW" {
				continue
			}
			if len(c.n18Products) >= 16384 {
				for k, v := range c.n18Products {
					if !now.Before(v.expires) {
						delete(c.n18Products, k)
					}
				}
			}
			if len(c.n18Products) < 16384 {
				c.n18Products[symbol] = n18Product{m, now.Add(5 * time.Minute)}
			}
		}
		return
	}
	if account == "" || !strings.HasPrefix(u.Path, "/api/v1/orders/") {
		return
	}
	parts := strings.Split(u.Path, "/")
	if len(parts) != 5 {
		return
	}
	row, ok := result.(map[string]any)
	if !ok {
		return
	}
	id, _ := row["orderId"].(string)
	symbol, _ := row["symbol"].(string)
	if id == "" || parts[4] != id {
		return
	}
	p, ok := c.n18Products[symbol]
	if !ok || !now.Before(p.expires) {
		return
	}
	currency, _ := row["currency"].(string)
	if p.market == orderguard.Domestic && currency != "KRW" || p.market == orderguard.Foreign && currency != "USD" {
		return
	}
	if len(c.n18Originals) >= 4096 {
		for k, v := range c.n18Originals {
			if !now.Before(v.expires) {
				delete(c.n18Originals, k)
			}
		}
	}
	if len(c.n18Originals) < 4096 {
		c.n18Originals[profile+"|"+id] = n18Original{symbol, account, p.market, now.Add(time.Minute)}
	}
}
func (c *Client) n18Gate(profile, method, path string, body map[string]any, actualAccount string) error {
	if method == http.MethodGet {
		return nil
	}
	raw, err := json.Marshal(body)
	if err != nil {
		return orderguard.Invalid()
	}
	cl, err := orderguard.Classify("toss", method, path, "", raw)
	if err != nil {
		return err
	}
	if cl.Operation == orderguard.Cancel {
		return nil
	}
	now := c.OrderGuard.Now()
	c.mu.Lock()
	if path == "/api/v1/orders" {
		symbol, _ := body["symbol"].(string)
		if p, ok := c.n18Products[symbol]; ok && now.Before(p.expires) {
			cl.Market = p.market
		}
	} else if cl.Operation == orderguard.Revise {
		parts := strings.Split(path, "/")
		if len(parts) == 6 {
			if original, ok := c.n18Originals[profile+"|"+parts[4]]; ok && now.Before(original.expires) {
				account := actualAccount
				if account == "" && now.Before(c.account.ExpiresAt) {
					account = looseString(c.account.Account.AccountSeq)
				}
				if account != "" && account == original.account {
					cl.Market = original.market
				}
			}
		}
	}
	c.mu.Unlock()
	return c.OrderGuard.Check(cl.Market, cl.Operation)
}

// CheckOrderAdmission uses the exact same cached evidence as final Call; it is
// safe before OAuth/account/original calls and also applies to dry-run.
func (c *Client) CheckOrderAdmission(profile, method, path string, body map[string]any) error {
	return c.n18Gate(profile, method, path, body, "")
}
