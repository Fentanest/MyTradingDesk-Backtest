// Product historical market-data is a provider-neutral candle-store reader.
//
// Track G2 conclusion: chart capability remains broker-measured, but execution
// must not reuse that broker adapter. The core-engine historical reader owns no
// broker client and returns a typed store miss, so this boundary cannot create
// synchronous fallback or Track G broker egress. The rejected alternative was
// dispatching KIS/LS chart TRs from the normalized route.
package handlers

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"
)

type historicalProductMarketReader struct {
	baseURL string
	client  *http.Client
}

func NewHistoricalProductMarketReader(d *Deps) HistoricalProductMarketReader {
	baseURL := ""
	if d != nil {
		baseURL = strings.TrimRight(strings.TrimSpace(d.RustEngine), "/")
	}
	return &historicalProductMarketReader{
		baseURL: baseURL,
		client:  &http.Client{Timeout: 30 * time.Second},
	}
}

func (r *historicalProductMarketReader) Read(ctx context.Context, request ProductMarketDataRequest) (ProductMarketDataEnvelope, error) {
	if r == nil || r.baseURL == "" {
		return ProductMarketDataEnvelope{}, errHistoricalProductMarketUnavailable
	}
	asset, market, err := historicalProductAxis(request.Product)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	timeframe, err := historicalProductTimeframe(request.Operation, request.Timeframe)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	query := url.Values{"timeframe": []string{timeframe}}
	if request.From != "" {
		query.Set("from", request.From)
	}
	if request.To != "" {
		query.Set("to", request.To)
	}
	if request.Limit != "" {
		limit, parseErr := strconv.Atoi(request.Limit)
		if parseErr != nil || limit < 1 || limit > 200_000 {
			return ProductMarketDataEnvelope{}, fmt.Errorf("limit must be an integer in 1..200000")
		}
		query.Set("limit", strconv.Itoa(limit))
	}
	path := fmt.Sprintf(
		"/api/candles/history/%s/%s/%s?%s",
		url.PathEscape(asset), url.PathEscape(market), url.PathEscape(strings.ToUpper(request.Symbol)), query.Encode(),
	)
	httpRequest, err := http.NewRequestWithContext(ctx, http.MethodGet, r.baseURL+path, nil)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	response, err := r.client.Do(httpRequest)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	defer response.Body.Close()
	raw, err := io.ReadAll(response.Body)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	doc, decodeErr := decodeProductMarketDocument(raw)
	if decodeErr != nil {
		return ProductMarketDataEnvelope{}, fmt.Errorf("candle-store response HTTP %d: %w", response.StatusCode, decodeErr)
	}
	if response.StatusCode < http.StatusOK || response.StatusCode >= http.StatusMultipleChoices {
		message := mapString(doc, "message", "error")
		if message == "" {
			message = "candle-store read failed"
		}
		return ProductMarketDataEnvelope{}, fmt.Errorf("%s (HTTP %d)", message, response.StatusCode)
	}
	payload, err := normalizeHistoricalProductMarketPayload(request, timeframe, doc)
	if err != nil {
		return ProductMarketDataEnvelope{}, err
	}
	ingestionProvider, ingestionSelector := historicalProductIngestionSource(request.Product)
	return ProductMarketDataEnvelope{
		SchemaVersion: productMarketDataSchemaVersion,
		Broker:        request.Broker, Product: request.Product, Operation: request.Operation, Symbol: strings.ToUpper(request.Symbol),
		Source: ProductMarketDataSource{
			Provider: "candle_store", Selector: path, Transport: "candle_store",
			IngestionProvider: ingestionProvider, IngestionSelector: ingestionSelector,
		},
		Payload: payload,
	}, nil
}

func historicalProductAxis(product string) (string, string, error) {
	switch product {
	case "domestic_index_future", "domestic_index_option", "domestic_stock_future", "domestic_stock_option", "domestic_commodity_future":
		return "derivative_kr", "krx", nil
	case "overseas_future", "overseas_option":
		return "derivative_overseas", "cme", nil
	case "bond_security":
		return "bond_security", "krx", nil
	case "bond_yield_indicator":
		return "bond_yield_indicator", "kr", nil
	default:
		return "", "", fmt.Errorf("historical reader does not support product %q", product)
	}
}

func historicalProductTimeframe(operation, requested string) (string, error) {
	requested = strings.TrimSpace(requested)
	switch operation {
	case "chart_1d":
		if requested != "" && !strings.EqualFold(requested, "D") && !strings.EqualFold(requested, "1d") {
			return "", fmt.Errorf("chart_1d timeframe must be D")
		}
		return "D", nil
	case "chart_intraday":
		if requested == "" {
			return "1m", nil
		}
		if !strings.EqualFold(requested, "1m") {
			return "", fmt.Errorf("chart_intraday currently supports timeframe=1m")
		}
		return "1m", nil
	default:
		return "", fmt.Errorf("historical reader received non-chart operation %q", operation)
	}
}

func historicalProductIngestionSource(product string) (string, string) {
	source := historicalProductIngestionSources[product]
	return source[0], source[1]
}

func normalizeHistoricalProductMarketPayload(request ProductMarketDataRequest, timeframe string, doc map[string]any) (ProductMarketDataPayload, error) {
	if mapString(doc, "source") != "candle-store" {
		return ProductMarketDataPayload{}, fmt.Errorf("historical response is not from candle-store")
	}
	points := make([]NormalizedChartPoint, 0)
	for index, item := range asArray(doc["candles"]) {
		row := asMap(item)
		ts, err := strconv.ParseInt(mapString(row, "ts"), 10, 64)
		if err != nil || ts <= 0 {
			return ProductMarketDataPayload{}, fmt.Errorf("invalid candle timestamp at row %d", index)
		}
		point := NormalizedChartPoint{
			Timestamp: ts,
			Open:      marketDecimal(row["open"]), High: marketDecimal(row["high"]),
			Low: marketDecimal(row["low"]), Close: marketDecimal(row["close"]),
			Volume: marketDecimal(row["volume"]), OpenInterest: marketDecimal(row["open_interest"]),
			SettlementPrice: marketDecimal(row["settlement_price"]), Finality: "final",
		}
		if request.Product == "bond_yield_indicator" {
			point.Value = point.Close
		}
		points = append(points, point)
	}
	if len(points) == 0 {
		return ProductMarketDataPayload{}, fmt.Errorf("candle-store returned no chart points")
	}
	seriesKind := "ohlcv"
	if request.Product == "bond_yield_indicator" {
		seriesKind = "indicator"
	}
	return ProductMarketDataPayload{Chart: &NormalizedChartPayload{
		Timeframe: timeframe, Timezone: "UTC", SeriesKind: seriesKind, Points: points,
	}}, nil
}

// Compile-time guard: the production reader must keep the broker-free interface.
var _ HistoricalProductMarketReader = (*historicalProductMarketReader)(nil)
