// Package handlers wires HTTP routes to auth/kis/proxy logic.

package handlers

import (
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kiwoom"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	pricingmodel "github.com/koreainvestment/open-trading-api/api-gateway-go/pricing"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
)

// Deps groups shared dependencies passed to every handler factory.
type Deps struct {
	Auth          *auth.Manager
	KIS           *kis.Client
	Kiwoom        *kiwoom.Client
	LS            *lsbroker.Client
	Toss          *toss.Client
	RustEngine    string // base URL e.g. http://core-engine:2998
	LeanBacktest  string // base URL e.g. http://lean-backtester:8002
	LSCoordinator string // base URL e.g. http://ls-coordinator:2996
	LSMarketFeed  string // explicit health API only; no Docker socket discovery
	DataRoot      string // gateway app root with exact shared/candle/diagnostics mounts
	RetiredRoutes *RetiredRoutes
	Trends        *MarketTrendRecorder
	InvestorKIS   *KISInvestorRecorder // exact user-approved KIS investor surface recorder
	// ProductMarketData is deliberately separate from AccountBroker: normalized
	// public market-data reads must not inherit order/account selection semantics.
	ProductMarketData ProductMarketDataAdapter
	// HistoricalProductMarket is the store-only chart boundary. It deliberately
	// has no broker client and is not a fallback behind ProductMarketData.
	HistoricalProductMarket HistoricalProductMarketReader
	// MarketData is the LS realtime bus (Redis). Nil when REDIS_URL is unset;
	// market-data routes then fail closed while explicit broker execution remains.
	MarketData *marketdata.Client
	// The POST candle batch remains unavailable until an E0-reviewed policy is
	// explicitly loaded; the legacy GET contract does not depend on this seam.
	CandleBatchReader CandleBatchReader
	CandleBatchPolicy *CandleBatchPolicy
	// LastKnownQuotes reads only the feed-owned narrow durable mount.
	LastKnownQuotes *marketdata.LastKnownReader
	// Operator is the optional, startup-loaded control-plane principal. Its
	// absence must not affect gateway readiness; protected mutations fail closed.
	Operator                    *OperatorControl
	CredentialRecorder          *credentialstatus.Recorder
	OperatorCredentialValidator OperatorCredentialValidator
	// Portfolio is the Fiber-free all-account read model. PortfolioSnapshots
	// writes only under the gateway-private DATA_ROOT.
	Portfolio           *portfoliomodel.Service
	PortfolioSnapshots  *portfoliomodel.Store
	PortfolioOverview   *portfoliomodel.OverviewStore
	PortfolioRefresh    *portfoliomodel.RefreshCoordinator
	PortfolioAutomation *PortfolioAutomation
	PortfolioGeneration *PortfolioGeneration
	PricingContract     *pricingmodel.Contract
	PricingSettings     *pricingmodel.Store
	// MarketCalendar owns durable provider evidence and is the only calendar
	// boundary read by product freshness checks.
	MarketCalendar *MarketCalendarService
	OrderAuthority *OrderAuthority
}
