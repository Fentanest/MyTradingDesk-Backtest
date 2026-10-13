package kiwoom

import (
	"bytes"
	"context"
	"encoding/json"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"net/http"
	"strconv"
	"strings"
)

// The prepared client retains the exact token/account binding through submit;
// token-invalid replies cannot enter Call's ordinary refresh/retry loop.
func (c *Client) PrepareSupervised(ctx context.Context, book *orderguard.PreparedBook, d orderguard.Draft) (orderguard.Prepared, error) {
	if e := d.Validate(); e != nil {
		return orderguard.Prepared{}, e
	}
	if d.Provider != "kiwoom" {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	if !book.Available() {
		return orderguard.Prepared{}, orderguard.Invalid()
	}
	account, product, e := c.cfg.KiwoomAccountFor(d.Profile)
	if e != nil {
		return orderguard.Prepared{}, e
	}
	if d.Operation != orderguard.New {
		if e = c.n18VerifyOriginal(ctx, d, account); e != nil {
			return orderguard.Prepared{}, e
		}
	}
	token, e := c.token(ctx, d.Profile)
	if e != nil {
		return orderguard.Prepared{}, e
	}
	tr := "kt10000"
	if d.Side == "SELL" {
		tr = "kt10001"
	}
	body := map[string]any{"dmst_stex_tp": d.Venue, "stk_cd": d.Symbol, "ord_qty": strconv.FormatUint(d.Quantity, 10), "trde_tp": d.OrderType, "ord_uv": strconv.FormatUint(d.Price, 10)}
	if d.Operation == orderguard.Revise {
		tr = "kt10002"
		body = map[string]any{"dmst_stex_tp": d.Venue, "stk_cd": d.Symbol, "orig_ord_no": d.OriginalOrder, "mdfy_qty": strconv.FormatUint(d.Quantity, 10), "mdfy_uv": strconv.FormatUint(d.Price, 10)}
	}
	if d.Operation == orderguard.Cancel {
		tr = "kt10003"
		body = map[string]any{"dmst_stex_tp": d.Venue, "stk_cd": d.Symbol, "orig_ord_no": d.OriginalOrder, "cncl_qty": strconv.FormatUint(d.Quantity, 10)}
	}
	raw, _ := json.Marshal(body)
	path := "/api/dostk/ordr"
	req, e := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(c.cfg.KiwoomBaseURLFor(d.Profile), "/")+path, bytes.NewReader(raw))
	if e != nil {
		return orderguard.Prepared{}, e
	}
	req.Header.Set("Content-Type", "application/json;charset=UTF-8")
	req.Header.Set("authorization", "Bearer "+token)
	req.Header.Set("api-id", tr)
	req.Header.Set("cont-yn", "N")
	req.Header.Set("next-key", "")
	return book.Prepare(d.Command(account+"|"+product, path, tr), req)
}

// Tracked kiwoom-rest-api.xlsx ka10075/kt10002/kt10003: resolve from fresh
// account-bound pending pages. Route labels and caller-supplied original fields
// cannot prove account, stock, side, venue, remaining quantity or inherited type.
func (c *Client) n18VerifyOriginal(ctx context.Context, d orderguard.Draft, account string) error {
	key := ""
	seen := map[string]bool{}
	matches := 0
	for page := 0; page < 100; page++ {
		_, raw, cont, e := c.CallWithContinuation(ctx, d.Profile, "/api/dostk/acnt", "ka10075", map[string]any{"all_stk_tp": "1", "trde_tp": "0", "stk_cd": d.Symbol, "stex_tp": "0"}, key)
		if e != nil {
			return e
		}
		rows, ok := raw["oso"].([]any)
		if !ok {
			return orderguard.Invalid()
		}
		for _, v := range rows {
			row, ok := v.(map[string]any)
			if !ok {
				return orderguard.Invalid()
			}
			value := func(k string) string { s, _ := row[k].(string); return s }
			if strings.TrimLeft(value("ord_no"), "0") != strings.TrimLeft(d.OriginalOrder, "0") {
				continue
			}
			matches++
			qty, e := strconv.ParseUint(value("oso_qty"), 10, 64)
			side := "+매수"
			if d.Side == "SELL" {
				side = "-매도"
			}
			venue := map[string]string{"1": "KRX", "2": "NXT"}[value("stex_tp")]
			if value("sor_yn") == "Y" {
				venue = "SOR"
			}
			code := map[string]string{"지정가": "0", "시장가": "3", "장전시간외": "61", "장후시간외": "81"}[value("trde_tp")]
			if e != nil || qty < d.Quantity || value("acnt_no") != account || value("stk_cd") != d.Symbol || value("io_tp_nm") != side || venue != d.Venue || code != d.OrderType {
				return orderguard.Invalid()
			}
		}
		if !cont.More {
			if matches == 1 {
				return nil
			}
			return orderguard.Invalid()
		}
		if cont.NextKey == "" || seen[cont.NextKey] {
			return orderguard.Invalid()
		}
		key = cont.NextKey
		seen[key] = true
	}
	return orderguard.Invalid()
}
func (c *Client) SubmitSupervised(ctx context.Context, book *orderguard.PreparedBook, s orderguard.Submission, consume func(orderguard.Claim) error) (orderguard.Result, error) {
	a, req, e := book.Claim(ctx, s)
	if e != nil {
		return orderguard.Result{}, e
	}
	if e = c.waitRateCooldown(ctx, req.URL.Path, s.Command.TR); e != nil {
		return orderguard.Result{}, e
	}
	return a.Send(c.http, req, consume)
}
