package toss

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"net/http"
	"net/url"
	"strconv"
	"strings"
)

// PrepareSupervised fixes the official account-level SOR request. It never
// pretends a KRX/NXT selection is expressible in Toss's schema.
func (c *Client) PrepareSupervised(ctx context.Context, book *orderguard.PreparedBook, d orderguard.Draft) (orderguard.Prepared, error) {
	if e := d.Validate(); e != nil {
		return orderguard.Prepared{}, e
	}
	if d.Provider != "toss" {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	if !book.Available() {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	// The common Toss order URL carries no market selector. Even supervised
	// preparation must prove its domestic product from the official response.
	_, stockReply, e := c.Call(ctx, d.Profile, http.MethodGet, "/api/v1/stocks?symbols="+url.QueryEscape(d.Symbol), nil, false)
	if e != nil {
		return orderguard.Prepared{}, e
	}
	rows, ok := stockReply["result"].([]any)
	matches := 0
	if !ok {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	for _, value := range rows {
		row, ok := value.(map[string]any)
		if !ok {
			return orderguard.Prepared{}, orderguard.Invalid()
		}
		if row["symbol"] != d.Symbol {
			continue
		}
		matches++
		market, _ := row["market"].(string)
		if stockMarket(market) != orderguard.Domestic || row["currency"] != "KRW" || row["status"] != "ACTIVE" {
			return orderguard.Prepared{}, orderguard.Invalid()
		}
	}
	if matches != 1 {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	token, e := c.token(ctx, d.Profile)
	if e != nil {
		return orderguard.Prepared{}, e
	}
	account, e := c.Account(ctx, d.Profile)
	if e != nil {
		return orderguard.Prepared{}, e
	}
	path := "/api/v1/orders"
	body := map[string]any{"symbol": d.Symbol, "side": d.Side, "orderType": d.OrderType, "timeInForce": "DAY", "quantity": strconv.FormatUint(d.Quantity, 10), "confirmHighValueOrder": true}
	id, e := orderguard.ID()
	if e != nil {
		return orderguard.Prepared{}, e
	}
	body["clientOrderId"] = id
	if d.OrderType == "LIMIT" {
		body["price"] = strconv.FormatUint(d.Price, 10)
	}
	if d.Operation != orderguard.New {
		// Actual account-bound original response, not the browser's market/side.
		_, parsed, e := c.Call(ctx, d.Profile, http.MethodGet, "/api/v1/orders/"+url.PathEscape(d.OriginalOrder), nil, true)
		if e != nil {
			return orderguard.Prepared{}, e
		}
		original, ok := parsed["result"].(map[string]any)
		if !ok || original["orderId"] != d.OriginalOrder || original["symbol"] != d.Symbol || original["side"] != d.Side || original["currency"] != "KRW" {
			return orderguard.Prepared{}, errors.New("n18_original_order_mismatch")
		}
		quantity, _ := original["quantity"].(string)
		execution, ok := original["execution"].(map[string]any)
		filled, _ := execution["filledQuantity"].(string)
		ordered, qe := strconv.ParseUint(quantity, 10, 64)
		filledQty, fe := strconv.ParseUint(filled, 10, 64)
		if !ok || qe != nil || fe != nil || filledQty >= ordered || d.Quantity > ordered-filledQty || original["orderType"] != d.OrderType || original["timeInForce"] != "DAY" || (original["status"] != "PENDING" && original["status"] != "PARTIAL_FILLED") {
			return orderguard.Prepared{}, orderguard.Invalid()
		}
		// The official cancel endpoint cancels the whole remainder, with no
		// quantity body. A partial-quantity preview would be a different command.
		if d.Operation == orderguard.Cancel && d.Quantity != ordered-filledQty {
			return orderguard.Prepared{}, orderguard.Invalid()
		}
		path += "/" + url.PathEscape(d.OriginalOrder)
		if d.Operation == orderguard.Cancel {
			path += "/cancel"
			body = map[string]any{}
		} else {
			path += "/modify"
			delete(body, "symbol")
			delete(body, "side")
			delete(body, "timeInForce")
			delete(body, "clientOrderId")
		}
	}
	raw, _ := json.Marshal(body)
	req, e := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(c.cfg.TossBaseURLFor(d.Profile), "/")+path, bytes.NewReader(raw))
	if e != nil {
		return orderguard.Prepared{}, e
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("X-Tossinvest-Account", strconv.FormatInt(account.AccountSeq, 10))
	return book.Prepare(d.Command(account.AccountNo+"|"+strconv.FormatInt(account.AccountSeq, 10), path, ""), req)
}
func (c *Client) SubmitSupervised(ctx context.Context, book *orderguard.PreparedBook, s orderguard.Submission, consume func(orderguard.Claim) error) (orderguard.Result, error) {
	a, req, e := book.Claim(ctx, s)
	if e != nil {
		return orderguard.Result{}, e
	}
	if e = c.waitRateGroup(ctx, tossRateGroup(req.Method, req.URL.Path)); e != nil {
		return orderguard.Result{}, e
	}
	return a.Send(c.http, req, consume)
}
