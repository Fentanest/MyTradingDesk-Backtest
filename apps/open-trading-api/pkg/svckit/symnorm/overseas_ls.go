package symnorm

import (
	"cmp"
	"strings"

	"github.com/fentanest/mytradingdesk/pkg/svckit/convutil"
)

// LSOverseasSymbol represents an overseas equity listing returned by LS master
// and quote endpoints.
type LSOverseasSymbol struct {
	KeySymbol    string   `json:"keysymbol,omitempty"`
	Symbol       string   `json:"symbol"`
	Exchange     string   `json:"exchange"`
	ExchangeName string   `json:"exchange_name,omitempty"`
	ExchCD       string   `json:"exchcd,omitempty"`
	KoreanName   string   `json:"korean_name,omitempty"`
	EnglishName  string   `json:"english_name,omitempty"`
	Currency     string   `json:"currency,omitempty"`
	Industry     string   `json:"industry,omitempty"`
	ISIN         string   `json:"isin,omitempty"`
	ListedDate   string   `json:"listed_date,omitempty"`
	Suspend      string   `json:"suspend,omitempty"`
	SellOnly     string   `json:"sellonly,omitempty"`
	Fractional   string   `json:"fractional_trading,omitempty"`
	Aliases      []string `json:"aliases,omitempty"`
}

// DomesticSymbol represents a catalog symbol row shared by gateway symbol
// search and exchange-count helpers.
type DomesticSymbol struct {
	Code          string `json:"code"`
	Name          string `json:"name"`
	SearchName    string `json:"-"`
	Market        string `json:"market,omitempty"`
	ETFGubun      string `json:"etf_gubun,omitempty"`
	SecurityGroup string `json:"security_group,omitempty"`
}

const (
	LSOverseasScoreExactSymbol  = 1000
	LSOverseasScoreExactName    = 800
	LSOverseasScoreEngStarts    = 400
	LSOverseasScoreSymbolStarts = 200
	LSOverseasScoreSubstring    = 50
)

// LSUpcodeForKISIndexCode maps a KIS domestic index code to the LS sector
// upcode (matching core-engine ls_upcode_for_kis_index_code).
func LSUpcodeForKISIndexCode(code string) string {
	switch strings.TrimSpace(code) {
	case "0001":
		return "001"
	case "1001":
		return "301"
	case "2001":
		return "101"
	}
	return ""
}

// LSG3104ConfirmsSymbolAbsent reports whether an LS g3104 response confirms
// that the requested overseas symbol does not exist on the queried exchange.
func LSG3104ConfirmsSymbolAbsent(raw map[string]any, err error) bool {
	if raw == nil || (err != nil && err.Error() != "ls response schema: expected g3104 OutBlock is missing") {
		return false
	}
	blockValue := raw["g3104OutBlock"]
	block := convutil.AsMap(blockValue)
	return convutil.StringValue(raw["rsp_cd"]) == "00000" &&
		convutil.StringValue(raw["rsp_msg"]) == "[g3104] 해당종목이 없습니다." &&
		(blockValue == nil || (block != nil && len(block) == 0))
}

// ParseLSOverseasSymbol parses an LS overseas master row map into a structured
// LSOverseasSymbol.
func ParseLSOverseasSymbol(row map[string]any) LSOverseasSymbol {
	symbol := strings.ToUpper(convutil.StringValue(row["symbol"]))
	exchcd := convutil.StringValue(row["exchcd"])
	rawExchange := cmp.Or(convutil.StringValue(row["exchange"]), convutil.StringValue(row["exchange_id"]))
	exchangeName := cmp.Or(convutil.StringValue(row["exchange_name"]), convutil.StringValue(row["exchname"]))
	exchange := LSOverseasExchangeFromCodes(exchcd, rawExchange, exchangeName)
	return LSOverseasSymbol{
		KeySymbol:    cmp.Or(convutil.StringValue(row["keysymbol"]), exchcd+symbol),
		Symbol:       symbol,
		Exchange:     exchange,
		ExchangeName: cmp.Or(exchangeName, LSOverseasExchangeName(exchange)),
		ExchCD:       exchcd,
		KoreanName:   convutil.StringValue(row["korname"]),
		EnglishName:  convutil.StringValue(row["engname"]),
		Currency:     cmp.Or(convutil.StringValue(row["currency"]), "USD"),
		Industry:     cmp.Or(convutil.StringValue(row["induname"]), convutil.StringValue(row["industry"])),
		ISIN:         convutil.StringValue(row["isin"]),
		ListedDate:   convutil.StringValue(row["listed_date"]),
		Suspend:      convutil.StringValue(row["suspend"]),
		SellOnly:     convutil.StringValue(row["sellonly"]),
		Fractional:   convutil.StringValue(row["point"]),
	}
}

// NormalizeLSOverseasSymbol renders an LSOverseasSymbol into a JSON-ready map
// of any ~map[string]any type (such as fiber.Map).
func NormalizeLSOverseasSymbol[M ~map[string]any](row LSOverseasSymbol) M {
	name := cmp.Or(strings.TrimSpace(row.KoreanName), strings.TrimSpace(row.EnglishName), strings.TrimSpace(row.Symbol))
	sector := cmp.Or(strings.TrimSpace(row.Industry), "기타")
	return M{
		"symbol":             row.Symbol,
		"code":               row.Symbol,
		"name":               name,
		"korean_name":        row.KoreanName,
		"english_name":       row.EnglishName,
		"exchange":           row.Exchange,
		"exchange_name":      cmp.Or(strings.TrimSpace(row.ExchangeName), LSOverseasExchangeName(row.Exchange)),
		"exchcd":             row.ExchCD,
		"keysymbol":          row.KeySymbol,
		"sector":             sector,
		"industry":           row.Industry,
		"currency":           cmp.Or(strings.TrimSpace(row.Currency), "USD"),
		"isin":               row.ISIN,
		"listed_date":        row.ListedDate,
		"trading_status":     row.Suspend,
		"sellonly":           row.SellOnly,
		"fractional_trading": row.Fractional,
		"aliases":            row.Aliases,
	}
}

// LSOverseasExchangeGroup maps an exchange identifier to the LS transport
// group ("2" for NASDAQ, "1" for NYSE/AMEX, "0" for all/unknown).
func LSOverseasExchangeGroup(exchange string) string {
	switch strings.ToLower(strings.TrimSpace(exchange)) {
	case "nas", "nasd", "nasdaq", "82", "2":
		return "2"
	case "nys", "nyse", "ams", "amex", "81", "1":
		return "1"
	default:
		return "0"
	}
}

// LSOverseasRowGroup returns the LS transport group of a row using its
// confirmed venue when present, falling back to its exchcd.
func LSOverseasRowGroup(row LSOverseasSymbol) string {
	if row.Exchange != "" {
		return LSOverseasExchangeGroup(row.Exchange)
	}
	return LSOverseasExchangeGroup(row.ExchCD)
}

// LSOverseasSearchVenue resolves a named US venue filter ("NYS" or "AMS")
// within LS transport group 1.
func LSOverseasSearchVenue(exchange string) string {
	switch strings.ToLower(strings.TrimSpace(exchange)) {
	case "nyse", "nys":
		return "NYS"
	case "amex", "ams":
		return "AMS"
	default:
		return ""
	}
}

// LSOverseasProbeExchanges returns the LS exchcd values to probe for a given
// exgubun filter.
func LSOverseasProbeExchanges(exgubun string) []string {
	switch exgubun {
	case "2":
		return []string{"82"}
	case "1":
		return []string{"81"}
	default:
		return []string{"82", "81"}
	}
}

// LSOverseasExchCDForInput maps an exchange alias to its LS exchcd ("82" or "81").
func LSOverseasExchCDForInput(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "82", "NAS", "NASD", "NASDAQ":
		return "82"
	default:
		return "81"
	}
}

// LSOverseasExchangeFromCodes derives a canonical 3-letter US venue code
// ("NAS", "NYS", "AMS") from LS exchcd and raw exchange/name fields.
func LSOverseasExchangeFromCodes(exchcd string, rawExchange string, exchangeName string) string {
	haystack := strings.ToUpper(strings.TrimSpace(rawExchange + " " + exchangeName))
	if strings.Contains(haystack, "AMEX") || strings.Contains(haystack, "ARCA") || strings.Contains(haystack, "AMS") || strings.Contains(haystack, "아멕스") {
		return "AMS"
	}
	if strings.Contains(haystack, "NAS") || strings.Contains(haystack, "나스닥") {
		return "NAS"
	}
	if strings.Contains(haystack, "NYSE") || strings.Contains(haystack, "NYS") || strings.Contains(haystack, "뉴욕") {
		return "NYS"
	}
	switch strings.TrimSpace(exchcd) {
	case "82":
		return "NAS"
	default:
		return ""
	}
}

// LSOverseasExchangeName returns the display name for an LS 3-letter US venue.
func LSOverseasExchangeName(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "NAS":
		return "NASDAQ"
	case "AMS":
		return "AMEX"
	case "NYS":
		return "NYSE"
	default:
		return ""
	}
}

// LooksLikeLSOverseasTicker reports whether query looks like a US ticker
// suitable for live LS g3104 probing.
func LooksLikeLSOverseasTicker(query string) bool {
	query = strings.TrimSpace(query)
	if len(query) < 1 || len(query) > 16 {
		return false
	}
	for _, r := range query {
		if (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '.' || r == '-' {
			continue
		}
		return false
	}
	return true
}

// LSOverseasContains reports whether row matches a case-insensitive substring
// query across its symbol, names, industry, and aliases.
func LSOverseasContains(row LSOverseasSymbol, query string) bool {
	needle := strings.ToLower(strings.TrimSpace(query))
	if needle == "" {
		return true
	}
	if strings.Contains(strings.ToLower(row.Symbol), needle) ||
		strings.Contains(strings.ToLower(row.KeySymbol), needle) ||
		strings.Contains(strings.ToLower(row.KoreanName), needle) ||
		strings.Contains(strings.ToLower(row.EnglishName), needle) ||
		strings.Contains(strings.ToLower(row.Industry), needle) {
		return true
	}
	for _, alias := range row.Aliases {
		if strings.Contains(strings.ToLower(alias), needle) {
			return true
		}
	}
	return false
}

// LSOverseasScore ranks an LSOverseasSymbol match against query and upperQuery.
func LSOverseasScore(row LSOverseasSymbol, query string, upperQuery string) int {
	score := 0
	if strings.EqualFold(row.Symbol, upperQuery) || strings.EqualFold(row.KeySymbol, upperQuery) {
		score += LSOverseasScoreExactSymbol
	}
	if row.KoreanName != "" && row.KoreanName == query {
		score += LSOverseasScoreExactName
	}
	if row.KoreanName != "" && strings.HasPrefix(strings.ToLower(row.KoreanName), strings.ToLower(query)) {
		score += LSOverseasScoreEngStarts
	}
	if row.EnglishName != "" {
		upperName := strings.ToUpper(row.EnglishName)
		if upperName == upperQuery || strings.HasPrefix(upperName, upperQuery+" ") {
			score += LSOverseasScoreEngStarts
		}
	}
	for _, alias := range row.Aliases {
		upperAlias := strings.ToUpper(alias)
		if upperAlias == upperQuery {
			score += LSOverseasScoreExactName
			continue
		}
		if strings.HasPrefix(upperAlias, upperQuery) {
			score += LSOverseasScoreEngStarts
		}
	}
	if strings.HasPrefix(strings.ToUpper(row.Symbol), upperQuery) {
		score += LSOverseasScoreSymbolStarts
	}
	score += LSOverseasScoreSubstring
	return score
}

// NormalizeSymbol renders a DomesticSymbol into a map of type M (~map[string]any)
// using the caller-provided exchange normalization and display-name functions.
func NormalizeSymbol[M ~map[string]any](s DomesticSymbol, normalizeExchange func(string) string, exchangeName func(string) string) M {
	exchange := normalizeExchange(s.Market)
	return M{
		"code":          s.Code,
		"name":          s.Name,
		"exchange":      exchange,
		"exchange_name": exchangeName(exchange),
	}
}

// NormalizeSymbols renders a slice of DomesticSymbol values into []M.
func NormalizeSymbols[M ~map[string]any](list []DomesticSymbol, normalizeExchange func(string) string, exchangeName func(string) string) []M {
	items := make([]M, 0, len(list))
	for _, s := range list {
		items = append(items, NormalizeSymbol[M](s, normalizeExchange, exchangeName))
	}
	return items
}

// CountExchanges counts KOSPI and KOSDAQ listings in list using normalizeExchange.
func CountExchanges(list []DomesticSymbol, normalizeExchange func(string) string) (int, int) {
	kospiCount := 0
	kosdaqCount := 0
	for _, s := range list {
		switch normalizeExchange(s.Market) {
		case "kosdaq":
			kosdaqCount++
		case "kospi":
			kospiCount++
		}
	}
	return kospiCount, kosdaqCount
}
