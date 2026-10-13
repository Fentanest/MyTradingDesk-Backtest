// N18 freezes LS commands only after account-bound original verification.
// Gateway authenticates the prepared command; coordinator owns the actual send.
// Caller original metadata and inferred venue/type are rejected.
package ls

import (
	"context"
	"encoding/json"
	"fmt"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"strconv"
	"strings"
)

func (c *Client) PrepareSupervised(ctx context.Context, d orderguard.Draft) (orderguard.Prepared, error) {
	var out orderguard.Prepared
	if e := d.Validate(); e != nil {
		return out, e
	}
	if d.Provider != "ls" {
		return out, orderguard.Invalid()
	}
	account, password, e := c.cfg.LSAccountFor(d.Profile)
	if e != nil {
		return out, e
	}
	tr := "CSPAT00601"
	side := "2"
	if d.Side == "SELL" {
		side = "1"
	}
	block := map[string]any{"AcntNo": account, "InptPwd": password, "IsuNo": "A" + d.Symbol, "OrdQty": d.Quantity, "OrdPrc": d.Price, "BnsTpCode": side, "OrdprcPtnCode": d.OrderType, "MgntrnCode": "000", "LoanDt": "", "OrdCndiTpCode": "0", "MbrNo": d.Venue}
	if d.Operation != orderguard.New {
		if e = c.n18VerifyOriginal(ctx, d); e != nil {
			return out, e
		}
		tr = "CSPAT00801"
		block = map[string]any{"AcntNo": account, "InptPwd": password, "OrgOrdNo": d.OriginalOrder, "IsuNo": "A" + d.Symbol, "OrdQty": d.Quantity}
		if d.Operation == orderguard.Revise {
			tr = "CSPAT00701"
			block["OrdPrc"] = d.Price
			block["OrdprcPtnCode"] = d.OrderType
			block["OrdCndiTpCode"] = "0"
		}
	}
	raw, _ := json.Marshal(map[string]any{tr + "InBlock1": block})
	e = orderguard.CallRPC(ctx, c.coordinatorHTTP, c.coordinatorURL, "prepare", c.coordinatorSecret, orderguard.LSPreparation{Draft: d, TR: tr, Body: raw}, &out)
	return out, e
}

// Same documented t0425 continuation and exact original identity as the
// ordinary resolver, with a fresh remaining-quantity check before freezing.
func (c *Client) n18VerifyOriginal(ctx context.Context, d orderguard.Draft) error {
	cursor, key := "", ""
	seen := map[string]bool{}
	matches := 0
	for page := 0; page < 100; page++ {
		_, raw, e := c.CallWithContinuation(ctx, d.Profile, "/stock/accno", "t0425", map[string]any{"t0425InBlock": map[string]any{"expcode": d.Symbol, "chegb": "0", "medosu": "0", "sortgb": "1", "cts_ordno": cursor}}, key)
		if e != nil {
			return e
		}
		rows, ok := raw["t0425OutBlock1"].([]any)
		header, headerOK := raw["t0425OutBlock"].(map[string]any)
		transport, transportOK := raw["_ls_transport"].(map[string]any)
		if !ok || !headerOK || !transportOK {
			return orderguard.Invalid()
		}
		for _, v := range rows {
			row, ok := v.(map[string]any)
			if !ok {
				return orderguard.Invalid()
			}
			value := func(k string) string {
				if row[k] == nil {
					return ""
				}
				return fmt.Sprint(row[k])
			}
			if strings.TrimLeft(value("ordno"), "0") != strings.TrimLeft(d.OriginalOrder, "0") {
				continue
			}
			matches++
			qty, e := strconv.ParseUint(value("ordrem"), 10, 64)
			side := "매수"
			if d.Side == "SELL" {
				side = "매도"
			}
			if e != nil || qty < d.Quantity || strings.TrimPrefix(value("expcode"), "A") != d.Symbol || (value("medosu") != side && value("medosu") != map[string]string{"BUY": "2", "SELL": "1"}[d.Side]) || value("exchname") != d.Venue || value("hogagb") == "" {
				return orderguard.Invalid()
			}
			if d.Operation == orderguard.Cancel && value("hogagb") != d.OrderType {
				return orderguard.Invalid()
			}
		}
		cursor = fmt.Sprint(header["cts_ordno"])
		cont, _ := transport["tr_cont"].(string)
		key, _ = transport["tr_cont_key"].(string)
		if strings.Trim(cursor, "0 ") == "" && cont == "N" {
			if matches == 1 {
				return nil
			}
			return orderguard.Invalid()
		}
		if cursor == "" || seen[cursor] || cont != "Y" || key == "" {
			return orderguard.Invalid()
		}
		seen[cursor] = true
	}
	return orderguard.Invalid()
}
func (c *Client) SubmitSupervised(ctx context.Context, s orderguard.Submission) (orderguard.Result, error) {
	var out orderguard.Result
	e := orderguard.CallRPC(ctx, c.coordinatorHTTP, c.coordinatorURL, "submit", c.coordinatorSecret, s, &out)
	return out, e
}
