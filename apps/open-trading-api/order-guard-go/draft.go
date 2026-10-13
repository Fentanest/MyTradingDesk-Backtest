package orderguard

import (
	"strconv"
	"strings"
)

// Draft is an operator intent, never a user-supplied wire body or credentials.
// Provider builders resolve account identity and only documented existing codes.
type Draft struct {
	Provider      string    `json:"provider"`
	Profile       string    `json:"profile"`
	Venue         string    `json:"venue"`
	Phase         string    `json:"phase"`
	Symbol        string    `json:"symbol"`
	Side          string    `json:"side"`
	Operation     Operation `json:"operation"`
	OriginalOrder string    `json:"original_order,omitempty"`
	Quantity      uint64    `json:"quantity"`
	Price         uint64    `json:"price"`
	OrderType     string    `json:"order_type"`
}

func (d Draft) Validate() error {
	if d.Profile != "prod" || len(d.Symbol) != 6 || strings.Trim(d.Symbol, "0123456789") != "" || d.Quantity == 0 || d.Quantity > 2147483647 || d.Price > 2147483647 {
		return Invalid()
	}
	if d.Side != "BUY" && d.Side != "SELL" || d.Phase != "regular" && d.Phase != "after" || d.Venue != "KRX" && d.Venue != "NXT" && d.Venue != "SOR" {
		return Invalid()
	}
	if d.Operation != New && d.Operation != Revise && d.Operation != Cancel {
		return Invalid()
	}
	if d.Operation != New && d.OriginalOrder == "" {
		return Invalid()
	}
	if d.Operation == New && d.OriginalOrder != "" {
		return Invalid()
	}
	allowed := map[string][]string{"kis": {"00", "01", "05", "06", "07"}, "ls": {"00", "03", "61", "81", "82"}, "kiwoom": {"0", "3", "61", "62", "81"}, "toss": {"LIMIT", "MARKET"}}
	found := false
	for _, code := range allowed[d.Provider] {
		if code == d.OrderType {
			found = true
		}
	}
	if !found {
		return Invalid()
	}
	if d.Provider == "toss" && d.Venue != "SOR" || d.Provider == "ls" && d.Venue == "SOR" {
		return Invalid()
	}
	if d.Operation == Cancel {
		if d.Price != 0 {
			return Invalid()
		}
		return nil
	}
	if d.Price == 0 && (d.OrderType == "00" || d.OrderType == "0" || d.OrderType == "LIMIT" || d.OrderType == "07" || d.OrderType == "82" || d.OrderType == "62") {
		return Invalid()
	}
	if d.OrderType == "01" || d.OrderType == "05" || d.OrderType == "06" || d.OrderType == "03" || d.OrderType == "3" || d.OrderType == "61" || d.OrderType == "81" || d.OrderType == "MARKET" {
		if d.Price != 0 {
			return Invalid()
		}
	}
	return nil
}
func (d Draft) Command(account, path, tr string) Command {
	return Command{Provider: d.Provider, Profile: d.Profile, Account: account, Market: Domestic, Venue: d.Venue, Phase: d.Phase, Symbol: d.Symbol, Side: d.Side, Operation: d.Operation, OriginalOrder: d.OriginalOrder, Quantity: strconv.FormatUint(d.Quantity, 10), Price: strconv.FormatUint(d.Price, 10), OrderType: d.OrderType, Path: path, TR: tr, Egress: map[string]string{"kis": "core-engine", "ls": "ls-coordinator", "toss": "api-gateway", "kiwoom": "api-gateway"}[d.Provider], NamedExemption: "n18_supervised_legacy_phase_only"}
}
