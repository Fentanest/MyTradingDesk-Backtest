// Package portfolio owns the Fiber-free portfolio read model, valuation cutoff,
// snapshot, and TWR contracts.
//
// Phase-3 Track P conclusion: account transports stay with their broker owners,
// while this package receives normalized accounts through Source. A selected
// X-Execution-Broker, filled-order-to-cash-flow inference, account numbers in
// paths, reconstructed pre-snapshot history, and non-finite return values are
// rejected. Snapshot account references are stable HMAC aliases and cash-flow
// adjustment remains explicitly unavailable for brokers without a transaction
// source. U2 splits page-entry balance reads from the daily transaction ledger;
// joining those modes or exposing raw account fields in the page DTO is rejected.
// N4 adds catalog classification and observed pricing metadata without exposing
// them through the page DTO, and schema v2 starts an explicit corrected-gross
// NAV basis. Numerically promoting v1 total-only snapshots is rejected.
// N4-ETF adds optional raw transaction tax evidence only to the daily_full read
// model. Promoting it into valuation snapshots, TWR, or tax eligibility is rejected.
package portfolio

import (
	"context"
	"time"
)

const SchemaVersion = 2

const NAVBasisCorrectedGross = "corrected_gross_v2"

type RefreshMode string

const (
	RefreshFastBalance RefreshMode = "fast_balance"
	RefreshDailyFull   RefreshMode = "daily_full"
)

type Request struct {
	UserID   string
	DateFrom string
	DateTo   string
	Mode     RefreshMode
}

// SourceAccount keeps the real broker account identity outside every JSON DTO.
// Service replaces it with AccountRef before returning a result.
type SourceAccount struct {
	Identity string `json:"-"`
	Account  Account
}

type Source interface {
	Broker() string
	Fetch(ctx context.Context, request Request) (SourceAccount, error)
}

type Overview struct {
	Diagnostics   []SourceDiagnostic `json:"diagnostics,omitempty"`
	SchemaVersion int                `json:"schema_version"`
	AsOf          time.Time          `json:"as_of"`
	Accounts      []Account          `json:"accounts"`
	Errors        []AccountError     `json:"errors"`
}

type AccountError struct {
	Broker     string `json:"broker"`
	ErrorClass string `json:"error_class"`
	Message    string `json:"message"`
}

type Account struct {
	Diagnostics           []SourceDiagnostic     `json:"diagnostics,omitempty"`
	NativeCoverage        []NativeSourceCoverage `json:"native_coverage,omitempty"`
	FlowCoverage          *FlowCoverage          `json:"flow_coverage,omitempty"`
	Broker                string                 `json:"broker"`
	BrokerLabel           string                 `json:"broker_label"`
	AccountRef            string                 `json:"account_ref"`
	Profile               string                 `json:"profile"`
	AsOf                  time.Time              `json:"as_of"`
	ValuationStatus       string                 `json:"valuation_status"`
	Cash                  []CashBalance          `json:"cash"`
	Holdings              []Holding              `json:"holdings"`
	Transactions          []Transaction          `json:"transactions"`
	CashFlows             []CashFlow             `json:"cash_flows"`
	CashFlowCapability    string                 `json:"cash_flow_capability"`
	ReturnAdjustment      string                 `json:"return_adjustment"`
	Warnings              []string               `json:"warnings,omitempty"`
	BrokerCommissionRates []BrokerCommissionRate `json:"broker_commission_rates,omitempty"`
}

type BrokerCommissionRate struct {
	Market        string    `json:"market"`
	Rate          string    `json:"rate"`
	EffectiveFrom *string   `json:"effective_from,omitempty"`
	EffectiveTo   *string   `json:"effective_to,omitempty"`
	ObservedAt    time.Time `json:"observed_at"`
}

type CashBalance struct {
	Currency string  `json:"currency"`
	Amount   float64 `json:"amount"`
}

type Holding struct {
	BrokerPurchaseAmount        *string   `json:"broker_purchase_amount,omitempty"`
	Market                      string    `json:"market"`
	Symbol                      string    `json:"symbol"`
	Name                        string    `json:"name"`
	Exchange                    string    `json:"exchange,omitempty"`
	ListingBoard                string    `json:"listing_board,omitempty"`
	InstrumentType              string    `json:"instrument_type,omitempty"`
	Currency                    string    `json:"currency"`
	Quantity                    float64   `json:"quantity"`
	AveragePrice                float64   `json:"average_price"`
	CurrentPrice                float64   `json:"current_price"`
	PurchaseAmount              float64   `json:"purchase_amount"`
	EvaluationAmount            float64   `json:"evaluation_amount"`
	ProfitLoss                  float64   `json:"profit_loss"`
	UnrealizedPriceLogReturn    *float64  `json:"unrealized_price_log_return,omitempty"`
	UnrealizedReturnUnavailable string    `json:"unrealized_return_unavailable,omitempty"`
	CorporateActionUnadjusted   bool      `json:"corporate_action_unadjusted,omitempty"`
	BrokerProjectedCost         string    `json:"broker_projected_cost,omitempty"`
	BrokerProjectionPrice       string    `json:"broker_projection_price,omitempty"`
	BrokerProjectionQuantity    string    `json:"broker_projection_quantity,omitempty"`
	BrokerProjectionObservedAt  time.Time `json:"broker_projection_observed_at,omitempty"`
	BrokerProjectionMode        string    `json:"broker_projection_mode,omitempty"`
}

type Transaction struct {
	ID          string    `json:"id"`
	OccurredAt  time.Time `json:"occurred_at"`
	Kind        string    `json:"kind"`
	Description string    `json:"description"`
	Currency    string    `json:"currency"`
	Amount      float64   `json:"amount"`
	Symbol      string    `json:"symbol,omitempty"`
	Quantity    float64   `json:"quantity,omitempty"`
	UnitPrice   float64   `json:"unit_price,omitempty"`
	Fee         float64   `json:"fee,omitempty"`
	Tax         float64   `json:"tax,omitempty"`
	CostTotal   float64   `json:"cost_total,omitempty"`
	CostMode    string    `json:"cost_mode,omitempty"`
	External    bool      `json:"external_cash_flow"`
	// Optional for old caches; absence means missing/unknown, never a zero basis.
	TaxBasisEvidence *RawTaxEvidence `json:"tax_basis_evidence,omitempty"`
}

type CashFlow struct {
	TransactionID string    `json:"transaction_id"`
	OccurredAt    time.Time `json:"occurred_at"`
	Direction     string    `json:"direction"`
	Currency      string    `json:"currency"`
	Amount        float64   `json:"amount"`
}

type ExchangeRate struct {
	Source     string    `json:"source"`
	Base       string    `json:"base_currency"`
	Quote      string    `json:"quote_currency"`
	MidRate    float64   `json:"mid_rate"`
	ObservedAt time.Time `json:"observed_at"`
	ValidFrom  time.Time `json:"valid_from"`
	ValidUntil time.Time `json:"valid_until"`
	Fallback   bool      `json:"fallback"`
}

type MarketClose struct {
	Market         string    `json:"market"`
	TradingDate    string    `json:"trading_date"`
	ScheduledClose time.Time `json:"scheduled_close"`
	AsOf           time.Time `json:"as_of"`
	Confirmed      bool      `json:"confirmed"`
}

type Component struct {
	Market         string    `json:"market"`
	TradingDate    string    `json:"trading_date"`
	ScheduledClose time.Time `json:"scheduled_close"`
	AsOf           time.Time `json:"as_of"`
	Status         string    `json:"status"`
	Holiday        bool      `json:"holiday"`
}

type EvaluationPlan struct {
	LogicalDate string      `json:"logical_date"`
	Cutoff      time.Time   `json:"cutoff"`
	Eligible    bool        `json:"eligible"`
	Status      string      `json:"status"`
	Reason      string      `json:"reason,omitempty"`
	Components  []Component `json:"components"`
}

type Snapshot struct {
	// Projection-only continuity evidence; never changes persisted schema v1/v2.
	ContinuityReason string        `json:"-"`
	FlowCoverage     *FlowCoverage `json:"flow_coverage,omitempty"`
	SchemaVersion    int           `json:"schema_version"`
	Broker           string        `json:"broker"`
	AccountRef       string        `json:"account_ref"`
	Scope            string        `json:"scope"`
	LogicalDate      string        `json:"logical_date"`
	TS               time.Time     `json:"ts"`
	AsOf             time.Time     `json:"as_of"`
	NAVKRW           float64       `json:"nav_krw"`
	NAVBasis         string        `json:"nav_basis"`
	BreakBefore      bool          `json:"break_before"`
	Components       []Component   `json:"components"`
	ExchangeRate     ExchangeRate  `json:"exchange_rate"`
	CashFlows        []CashFlow    `json:"cash_flows"`
	AdjustmentStatus string        `json:"adjustment_status"`
}

type PerformancePoint struct {
	LogicalDate         string    `json:"logical_date"`
	TS                  time.Time `json:"ts"`
	NAVKRW              float64   `json:"nav_krw"`
	DailyReturn         *float64  `json:"daily_return,omitempty"`
	DailyLogReturn      *float64  `json:"daily_log_return,omitempty"`
	CumulativeLogReturn *float64  `json:"cumulative_log_return,omitempty"`
	Status              string    `json:"status"`
	Adjusted            bool      `json:"adjusted"`
	Reason              string    `json:"reason,omitempty"`
}

// NativeSourceCoverage proves each already-requested source leg separately.
// Missing in an old overview means unverified, not an empty successful balance.
type NativeSourceCoverage struct {
	Currency       string    `json:"currency"`
	HoldingsStatus string    `json:"holdings_status"`
	CashStatus     string    `json:"cash_status"`
	CashBasis      string    `json:"cash_basis"`
	AsOf           time.Time `json:"as_of"`
}
type FlowCoverage struct {
	Status string `json:"status"`
	From   string `json:"from"`
	To     string `json:"to"`
}

// Only bounded source coordinates enter private capture diagnostics. Raw errors,
// account numbers, passwords, rsp_msg and response bodies have no fields here.
type SourceDiagnostic struct {
	Broker         string `json:"broker"`
	TR             string `json:"tr"`
	BusinessStatus string `json:"business_status"`
	ResponseCode   string `json:"rsp_cd"`
	Reason         string `json:"reason"`
	Retryable      bool   `json:"retryable"`
}
