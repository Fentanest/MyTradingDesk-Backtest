// Product market-data routes expose a normalized, capability-gated surface.
//
// Track G2 conclusion: support is an exact broker x product x operation cell;
// product-family booleans and implicit fallback are rejected because they turn
// partial support into false promises. Domestic derivatives stay split into
// index/stock/commodity futures/options; LS commodity-investor evidence is not
// propagated to the other four products. Historical chart reads use the
// separate HistoricalProductMarketReader, never a broker adapter. The legacy
// generated KIS raw routes remain parallel and untouched.
// N4-ETF adds optional Fund tax evidence on existing proven ETF cells only;
// raw source values do not imply verified tax classification or a shared cache.
package handlers

import (
	"context"
	"errors"
	"sort"
	"strings"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

const productMarketDataSchemaVersion = "market-data.v1"

var (
	errProductMarketDataUnavailable       = errors.New("product market-data adapter unavailable")
	errHistoricalProductMarketUnavailable = errors.New("historical product market-data reader unavailable")
	marketDataBrokers                     = []string{"kis", "kiwoom", "ls", "toss"}
	marketDataProductOperations           = map[string][]string{
		"etf":                       {"snapshot", "orderbook", "instrument_detail", "nav", "components"},
		"etn":                       {"snapshot", "orderbook", "instrument_detail", "nav", "components"},
		"elw":                       {"snapshot", "orderbook", "instrument_detail", "derivative_metrics"},
		"warrant":                   {"snapshot", "orderbook", "instrument_detail"},
		"domestic_index_future":     {"snapshot", "orderbook", "instrument_detail", "derivative_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"domestic_index_option":     {"snapshot", "orderbook", "instrument_detail", "derivative_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"domestic_stock_future":     {"snapshot", "orderbook", "instrument_detail", "derivative_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"domestic_stock_option":     {"snapshot", "orderbook", "instrument_detail", "derivative_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"domestic_commodity_future": {"snapshot", "orderbook", "instrument_detail", "derivative_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"overseas_future":           {"snapshot", "orderbook", "instrument_detail", "chart_1d", "chart_intraday"},
		"overseas_option":           {"snapshot", "orderbook", "instrument_detail", "chart_1d", "chart_intraday"},
		"bond_security":             {"snapshot", "orderbook", "instrument_detail", "bond_metrics", "investor_flow", "chart_1d", "chart_intraday"},
		"bond_yield_indicator":      {"snapshot", "indicator_metrics", "chart_1d", "chart_intraday"},
	}
)

type MarketDataEvidence struct {
	Source   string `json:"source"`
	Selector string `json:"selector"`
	Basis    string `json:"basis"`
}

type ProductMarketCapability struct {
	Broker            string             `json:"broker"`
	Product           string             `json:"product"`
	Operation         string             `json:"operation"`
	Status            string             `json:"status"`
	Supported         bool               `json:"supported"`
	Available         bool               `json:"available"`
	UnavailableReason string             `json:"unavailable_reason,omitempty"`
	Adapter           string             `json:"adapter,omitempty"`
	Fixture           string             `json:"fixture,omitempty"`
	Evidence          MarketDataEvidence `json:"evidence"`
}

type ProductMarketDataRequest struct {
	Broker    string
	Product   string
	Operation string
	Symbol    string
	Profile   string
	UserID    string
	AsOfDate  string
	From      string
	To        string
	Timeframe string
	Limit     string
}

type ProductMarketDataAdapter interface {
	Fetch(context.Context, ProductMarketDataRequest) (ProductMarketDataEnvelope, error)
}

// HistoricalProductMarketReader is intentionally broker-client-free. Chart
// requests cross this boundary instead of ProductMarketDataAdapter so a store
// miss cannot become synchronous broker fallback.
type HistoricalProductMarketReader interface {
	Read(context.Context, ProductMarketDataRequest) (ProductMarketDataEnvelope, error)
}

type ProductMarketDataEnvelope struct {
	SchemaVersion string                   `json:"schema_version"`
	Broker        string                   `json:"broker"`
	Product       string                   `json:"product"`
	Operation     string                   `json:"operation"`
	Symbol        string                   `json:"symbol"`
	Source        ProductMarketDataSource  `json:"source"`
	Payload       ProductMarketDataPayload `json:"payload"`
}

type ProductMarketDataSource struct {
	Provider          string `json:"provider"`
	Selector          string `json:"selector"`
	Transport         string `json:"transport,omitempty"`
	IngestionProvider string `json:"ingestion_provider,omitempty"`
	IngestionSelector string `json:"ingestion_selector,omitempty"`
}

type ProductMarketDataPayload struct {
	Snapshot     *NormalizedSnapshot            `json:"snapshot,omitempty"`
	Orderbook    *NormalizedOrderbook           `json:"orderbook,omitempty"`
	Instrument   *NormalizedInstrument          `json:"instrument,omitempty"`
	Fund         *NormalizedFundMetrics         `json:"fund,omitempty"`
	Derivative   *NormalizedDerivativeMetrics   `json:"derivative,omitempty"`
	Contract     *NormalizedDerivativeContract  `json:"contract,omitempty"`
	InvestorFlow *NormalizedInvestorFlowPayload `json:"investor_flow,omitempty"`
	Chart        *NormalizedChartPayload        `json:"chart,omitempty"`
	Bond         *NormalizedBondMetrics         `json:"bond,omitempty"`
	Indicator    *NormalizedIndicatorMetrics    `json:"indicator,omitempty"`
	Components   []NormalizedComponent          `json:"components,omitempty"`
}

type NormalizedSnapshot struct {
	Name            string `json:"name,omitempty"`
	Currency        string `json:"currency,omitempty"`
	LastPrice       string `json:"last_price,omitempty"`
	Change          string `json:"change,omitempty"`
	ChangeRate      string `json:"change_rate,omitempty"`
	Volume          string `json:"volume,omitempty"`
	PrevClose       string `json:"previous_close,omitempty"`
	Open            string `json:"open,omitempty"`
	High            string `json:"high,omitempty"`
	Low             string `json:"low,omitempty"`
	ObservedAt      string `json:"observed_at,omitempty"`
	OpenInterest    string `json:"open_interest,omitempty"`
	SettlementPrice string `json:"settlement_price,omitempty"`
	Basis           string `json:"basis,omitempty"`
}

type NormalizedOrderbook struct {
	ObservedAt string                     `json:"observed_at,omitempty"`
	Asks       []NormalizedOrderbookLevel `json:"asks,omitempty"`
	Bids       []NormalizedOrderbookLevel `json:"bids,omitempty"`
}

type NormalizedOrderbookLevel struct {
	Level  int    `json:"level"`
	Price  string `json:"price"`
	Volume string `json:"volume"`
}

type NormalizedInstrument struct {
	Name         string `json:"name,omitempty"`
	EnglishName  string `json:"english_name,omitempty"`
	SecurityType string `json:"security_type,omitempty"`
	Market       string `json:"market,omitempty"`
	Currency     string `json:"currency,omitempty"`
	Status       string `json:"status,omitempty"`
	ISIN         string `json:"isin,omitempty"`
	ListedDate   string `json:"listed_date,omitempty"`
	MaturityDate string `json:"maturity_date,omitempty"`
	Issuer       string `json:"issuer,omitempty"`
}

type NormalizedFundMetrics struct {
	TaxEvidence   *portfoliomodel.RawTaxEvidence `json:"tax_evidence,omitempty"`
	NAV           string                         `json:"nav,omitempty"`
	PreviousNAV   string                         `json:"previous_nav,omitempty"`
	TrackingError string                         `json:"tracking_error,omitempty"`
	Disparity     string                         `json:"disparity,omitempty"`
	Leverage      string                         `json:"leverage,omitempty"`
	IndexName     string                         `json:"index_name,omitempty"`
	IndexValue    string                         `json:"index_value,omitempty"`
}

type NormalizedDerivativeMetrics struct {
	Underlying        string `json:"underlying,omitempty"`
	StrikePrice       string `json:"strike_price,omitempty"`
	OptionType        string `json:"option_type,omitempty"`
	TheoreticalPrice  string `json:"theoretical_price,omitempty"`
	ImpliedVolatility string `json:"implied_volatility,omitempty"`
	Delta             string `json:"delta,omitempty"`
	Gamma             string `json:"gamma,omitempty"`
	Vega              string `json:"vega,omitempty"`
	Theta             string `json:"theta,omitempty"`
	Rho               string `json:"rho,omitempty"`
	ConversionRate    string `json:"conversion_rate,omitempty"`
	ExpiryDate        string `json:"expiry_date,omitempty"`
}

type NormalizedDerivativeContract struct {
	Underlying    string `json:"underlying,omitempty"`
	ContractMonth string `json:"contract_month,omitempty"`
	Expiry        string `json:"expiry,omitempty"`
	LastTrade     string `json:"last_trade,omitempty"`
	Strike        string `json:"strike,omitempty"`
	OptionType    string `json:"option_type,omitempty"`
	Multiplier    string `json:"multiplier,omitempty"`
	TickSize      string `json:"tick_size,omitempty"`
	Exchange      string `json:"exchange,omitempty"`
}

type NormalizedInvestorFlowPayload struct {
	Rows []NormalizedInvestorFlowRow `json:"rows"`
}

type NormalizedInvestorFlowRow struct {
	Participant string `json:"participant"`
	Buy         string `json:"buy,omitempty"`
	Sell        string `json:"sell,omitempty"`
	Net         string `json:"net,omitempty"`
	Unit        string `json:"unit"`
	UpdatedAt   string `json:"updated_at,omitempty"`
}

type NormalizedChartPayload struct {
	Timeframe  string                 `json:"timeframe"`
	Timezone   string                 `json:"timezone"`
	SeriesKind string                 `json:"series_kind"`
	Points     []NormalizedChartPoint `json:"points"`
}

type NormalizedChartPoint struct {
	Timestamp       int64  `json:"ts"`
	Open            string `json:"open,omitempty"`
	High            string `json:"high,omitempty"`
	Low             string `json:"low,omitempty"`
	Close           string `json:"close,omitempty"`
	Volume          string `json:"volume,omitempty"`
	Value           string `json:"value,omitempty"`
	OpenInterest    string `json:"open_interest,omitempty"`
	SettlementPrice string `json:"settlement_price,omitempty"`
	Finality        string `json:"finality"`
}

type NormalizedBondMetrics struct {
	PriceType             string `json:"price_type,omitempty"`
	Yield                 string `json:"yield,omitempty"`
	YieldType             string `json:"yield_type,omitempty"`
	CouponRate            string `json:"coupon_rate,omitempty"`
	AccruedInterest       string `json:"accrued_interest,omitempty"`
	FaceValue             string `json:"face_value,omitempty"`
	Duration              string `json:"duration,omitempty"`
	Convexity             string `json:"convexity,omitempty"`
	InterestPaymentMethod string `json:"interest_payment_method,omitempty"`
	RedemptionMethod      string `json:"redemption_method,omitempty"`
}

type NormalizedIndicatorMetrics struct {
	Tenor string `json:"tenor"`
	Unit  string `json:"unit"`
	Value string `json:"value"`
}

type NormalizedComponent struct {
	Symbol string `json:"symbol"`
	Name   string `json:"name,omitempty"`
	Weight string `json:"weight,omitempty"`
	Price  string `json:"price,omitempty"`
}

func RegisterProductMarketData(g fiber.Router, d *Deps) {
	g.Get("/capabilities", productMarketCapabilitiesHandler)
	g.Get("/:product/:operation", productMarketDataHandler(d))
}

func productMarketCapabilitiesHandler(c *fiber.Ctx) error {
	broker := normalizeMarketDataKey(c.Query("broker"))
	product := normalizeMarketDataKey(c.Query("product"))
	cells := productMarketCapabilities()
	filtered := make([]ProductMarketCapability, 0, len(cells))
	for _, cell := range cells {
		if broker != "" && cell.Broker != broker {
			continue
		}
		if product != "" && cell.Product != product {
			continue
		}
		filtered = append(filtered, cell)
	}
	return c.JSON(fiber.Map{"schema_version": productMarketDataSchemaVersion, "capabilities": filtered})
}

func productMarketDataHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		request := ProductMarketDataRequest{
			Broker: normalizeMarketDataKey(c.Query("broker")), Product: normalizeMarketDataKey(c.Params("product")),
			Operation: normalizeMarketDataKey(c.Params("operation")), Symbol: strings.TrimSpace(c.Query("symbol")),
			Profile: mode(c), UserID: user(c), AsOfDate: strings.TrimSpace(c.Query("date")),
			From: strings.TrimSpace(c.Query("from")), To: strings.TrimSpace(c.Query("to")),
			Timeframe: strings.TrimSpace(c.Query("timeframe")), Limit: strings.TrimSpace(c.Query("limit")),
		}
		cell, ok := productMarketCapability(request.Broker, request.Product, request.Operation)
		if !ok {
			return marketDataError(c, fiber.StatusBadRequest, "market_data_capability_unknown", "unknown broker, product, or operation")
		}
		if cell.Status == "unsupported" {
			return marketDataError(c, fiber.StatusUnprocessableEntity, "market_data_unsupported", "broker does not support this product operation")
		}
		if cell.UnavailableReason == "seed_gate" {
			return marketDataError(c, fiber.StatusServiceUnavailable, "market_data_seed_gate", "official capability exists but canonical seed is not available")
		}
		if !cell.Available {
			return marketDataError(c, fiber.StatusNotImplemented, "market_data_not_implemented", "capability is measured but not implemented in this release")
		}
		if request.Symbol == "" {
			return marketDataError(c, fiber.StatusBadRequest, "market_data_symbol_required", "symbol is required")
		}
		if d == nil || d.ProductMarketData == nil {
			if !isChartOperation(request.Operation) {
				return marketDataError(c, fiber.StatusServiceUnavailable, "market_data_adapter_unavailable", errProductMarketDataUnavailable.Error())
			}
		}
		requestContext := c.UserContext()
		if isChartOperation(request.Operation) {
			if d == nil || d.HistoricalProductMarket == nil {
				return marketDataError(c, fiber.StatusServiceUnavailable, "historical_market_data_reader_unavailable", errHistoricalProductMarketUnavailable.Error())
			}
			result, err := d.HistoricalProductMarket.Read(requestContext, request)
			if err != nil {
				return marketDataError(c, fiber.StatusServiceUnavailable, "historical_market_data_unavailable", err.Error())
			}
			return c.JSON(result)
		}
		if request.Broker == "kis" {
			requestContext = manualKISContext(c)
		}
		result, err := d.ProductMarketData.Fetch(requestContext, request)
		if err != nil {
			return marketDataError(c, fiber.StatusBadGateway, "market_data_provider_error", err.Error())
		}
		return c.JSON(result)
	}
}

func isChartOperation(operation string) bool {
	return operation == "chart_1d" || operation == "chart_intraday"
}

func marketDataError(c *fiber.Ctx, status int, code, message string) error {
	return c.Status(status).JSON(fiber.Map{"error": fiber.Map{"code": code, "message": message}})
}

func normalizeMarketDataKey(value string) string {
	return strings.ToLower(strings.ReplaceAll(strings.TrimSpace(value), "-", "_"))
}

func productMarketCapability(broker, product, operation string) (ProductMarketCapability, bool) {
	for _, cell := range productMarketCapabilities() {
		if cell.Broker == broker && cell.Product == product && cell.Operation == operation {
			return cell, true
		}
	}
	return ProductMarketCapability{}, false
}

func productMarketCapabilities() []ProductMarketCapability {
	cells := make([]ProductMarketCapability, 0, 128)
	for _, broker := range marketDataBrokers {
		products := make([]string, 0, len(marketDataProductOperations))
		for product := range marketDataProductOperations {
			products = append(products, product)
		}
		sort.Strings(products)
		for _, product := range products {
			for _, operation := range marketDataProductOperations[product] {
				cells = append(cells, measuredProductMarketCapability(broker, product, operation))
			}
		}
	}
	return cells
}
