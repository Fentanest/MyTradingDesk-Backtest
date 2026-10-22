// Package handlers wires HTTP routes to auth/kis/proxy logic.

package handlers

import (
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

// Deps groups shared dependencies passed to every handler factory.
//
// P1 (2026-10-22) removed the WTS-only fields (Kiwoom/Toss clients, portfolio,
// pricing, order authority, product market data, realtime desk readers). The
// three fields below the system-status comment are still read only by
// /api/system/status and are never set by main; P2 removes them with that probe.
type Deps struct {
	Auth          *auth.Manager
	KIS           *kis.Client
	LS            *lsbroker.Client
	RustEngine    string // base URL e.g. http://core-engine:2998
	LeanBacktest  string // base URL e.g. http://lean-backtester:8002
	LSCoordinator string // base URL e.g. http://ls-coordinator:2996
	DataRoot      string // gateway app root with exact shared/candle/diagnostics mounts
	// Operator is the optional, startup-loaded control-plane principal. Its
	// absence must not affect gateway readiness; protected mutations fail closed.
	Operator           *OperatorControl
	CredentialRecorder *credentialstatus.Recorder
	// OperatorCredentialValidator replaces the live credential probe in tests.
	OperatorCredentialValidator OperatorCredentialValidator
	// MarketCalendar owns durable provider evidence and is the only calendar
	// boundary read by product freshness checks.
	MarketCalendar *MarketCalendarService

	// System-status only (P2 scope).
	LSMarketFeed  string // explicit health API only; no Docker socket discovery
	RetiredRoutes *RetiredRoutes
	MarketData    *marketdata.Client
}
