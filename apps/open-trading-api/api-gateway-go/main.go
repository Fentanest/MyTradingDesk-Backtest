// Go API Gateway for the KIS Open Trading API stack.
// - Collects candles/calendar evidence and serves backtest clients.
// - WTS module code remains compiled, with no startup registration (P5-s).
//
// Track D conclusion: `/app/data` is the gateway-private root and shared/candle/
// diagnostics/backtester domains are exact sub-mounts. A monolithic legacy bind
// and compatibility path probing are rejected. A configured credential-file
// boundary is startup-fatal on validation failure; warning-and-continue would
// turn a bad secret mount into a partially configured live gateway.
package main

import (
	"log"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/cors"
	"github.com/gofiber/fiber/v2/middleware/logger"
	"github.com/gofiber/fiber/v2/middleware/recover"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

func main() {
	cfg, err := config.LoadConfig()
	if err != nil {
		if os.Getenv("API_GATEWAY_CREDENTIALS_DIR") != "" {
			log.Fatalf("credential-file startup validation failed: %v", err)
		}
		log.Printf("WARN: KIS environment load failed: %v", err)
	}

	dataRoot := defaultDataRoot()
	credentialRecorder := credentialstatus.New(dataRoot)
	authMgr := auth.NewManagerWithTokenCache(cfg, filepath.Join(dataRoot, "kis-runtime-tokens"))
	kisClient := kis.NewClient(authMgr)
	authMgr.SetOutboundObserver(kisClient.ObserveAuthOutbound)
	lsClient := lsbroker.NewClient(cfg)
	recordCredential := func(logicalCredential, operationClass, resultClass string) {
		if err := credentialRecorder.Record("api-gateway", logicalCredential, operationClass, resultClass); err != nil {
			log.Printf("credential observation recorder failed: %v", err)
		}
	}
	kisClient.SetCredentialObserver(recordCredential)
	operatorTokenFile := envDefault("OPERATOR_TOKEN_FILE", "/run/secrets/api-gateway/operator-token")

	deps := &handlers.Deps{
		Auth:               authMgr,
		KIS:                kisClient,
		LS:                 lsClient,
		RustEngine:         envDefault("RUST_ENGINE_URL", "http://core-engine:2998"),
		LeanBacktest:       envDefault("LEAN_BACKTESTER_URL", "http://lean-backtester:8002"),
		LSCoordinator:      envDefault("LS_COORDINATOR_URL", "http://ls-coordinator:2996"),
		DataRoot:           dataRoot,
		Operator:           handlers.NewOperatorControl(operatorTokenFile, dataRoot),
		CredentialRecorder: credentialRecorder,
	}
	deps.MarketCalendar = handlers.NewMarketCalendarService(deps)
	deps.MarketCalendar.Start()
	app := fiber.New(fiber.Config{
		AppName:     "open-trading-api gateway",
		ReadTimeout: 30 * time.Second,
		// 실시간 시세·호가·투자자 SSE는 장중 내내 열린다. 전역 WriteTimeout을
		// 30초로 두면 heartbeat가 정상이어도 fasthttp가 본문을 강제로 끊어
		// 브라우저가 REST fallback/reconnect를 반복한다. 개별 상류 REST 호출의
		// timeout은 handlers의 HTTP client에서 별도로 제한한다.
		WriteTimeout:          0,
		DisableStartupMessage: false,
	})

	app.Use(handlers.StandardizeHTTPErrors)
	app.Use(recover.New())
	app.Use(logger.New())
	app.Use(gatewayCORS())
	app.Use(handlers.RejectLegacyTradeMode)
	handlers.RegisterHealth(app, deps, cfg != nil)
	app.Get("/metrics", func(c *fiber.Ctx) error {
		c.Set(fiber.HeaderContentType, "text/plain; version=0.0.4; charset=utf-8")
		return c.SendString(kisClient.Metrics())
	})

	api := app.Group("/api")
	handlers.RegisterMarketCalendarQuery(api, deps)
	handlers.RegisterAuth(api.Group("/auth"), deps)
	handlers.RegisterStrategies(api.Group("/strategies"), deps)
	handlers.RegisterFiles(api.Group("/files"), deps)
	handlers.RegisterSymbols(api.Group("/symbols"), deps)
	handlers.RegisterSymbolMasterCollections(api, deps)
	handlers.RegisterBacktest(api.Group("/backtest"), deps)
	handlers.RegisterWorkspaceState(api.Group("/workspace"), deps)
	handlers.RegisterCandleIngestionPublic(api.Group("/candles/ingestion"), deps)
	handlers.RegisterCollectionTargets(api.Group("/collection-targets"), deps)
	handlers.RegisterSystem(api.Group("/system"), deps, cfg != nil)
	// Authentication is installed on the entire operator group once. Handlers
	// below it cannot accidentally expose a mutation or manual credential probe.
	handlers.RegisterSystemOps(api.Group("/system/ops", deps.Operator.RequireOperator), deps)

	// Core-owned ingestion writer provider adapters. These are service-private
	// read-only market-data routes and never live below /api.
	handlers.RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), deps)

	// Catch-all proxy: anything under /api/engine/* goes straight to Rust.
	app.All("/api/engine/*", func(c *fiber.Ctx) error {
		path := c.Path()[len("/api/engine"):]
		if path == "" {
			path = "/"
		}
		return forwardEngine(c, deps.RustEngine, path)
	})

	port := envDefault("PORT", "2997")
	log.Printf("Starting Go API Gateway on :%s", port)
	log.Printf("  RUST_ENGINE_URL=%s", deps.RustEngine)
	log.Printf("  LEAN_BACKTESTER_URL=%s", deps.LeanBacktest)
	log.Printf("  LS_COORDINATOR_URL=%s", deps.LSCoordinator)
	log.Printf("  DATA_ROOT=%s", deps.DataRoot)
	if deps.Operator.Available() {
		log.Printf("  operator control: enabled (startup-loaded; rotation requires restart)")
	} else {
		log.Printf("  operator control: unavailable (protected mutations fail closed)")
	}
	if cfg == nil {
		log.Printf("  config: NOT LOADED — only health & cached endpoints work")
	}
	go func() {
		stop := make(chan os.Signal, 1)
		signal.Notify(stop, syscall.SIGINT, syscall.SIGTERM)
		defer signal.Stop(stop)
		<-stop
		_ = app.Shutdown()
	}()
	if err := app.Listen(":" + port); err != nil {
		log.Fatal(err)
	}
}

func gatewayCORS() fiber.Handler {
	return cors.New(cors.Config{
		AllowOrigins:     "*",
		AllowMethods:     "GET,POST,PUT,DELETE,PATCH,OPTIONS",
		AllowHeaders:     "Origin,Content-Type,Accept,Authorization,X-User-Id,X-Trade-Mode,X-Execution-Broker,X-Execution-Profile",
		AllowCredentials: false,
	})
}

func registerObservedUnusedTRRoutes(app *fiber.App, deps *handlers.Deps) {
	if deps.RetiredRoutes.Mode() != "observe" {
		return
	}
	// LS routes need the same CORS/legacy gates because they run before the
	// catch-all. Retired routes intentionally do not run those gates.
	api := app.Group("/api")
	handlers.RegisterLSFutureMarketData(
		api.Group("/domestic-fo/quote", onlyLSPath("/api/domestic-fo/quote/ls-summary", gatewayCORS()), onlyLSPath("/api/domestic-fo/quote/ls-summary", handlers.RejectLegacyTradeMode)),
		api.Group("/overseas-fo/quote", onlyLSPath("/api/overseas-fo/quote/ls-proxy/", gatewayCORS()), onlyLSPath("/api/overseas-fo/quote/ls-proxy/", handlers.RejectLegacyTradeMode)), deps,
	)
	for _, group := range []string{"domestic-bond", "domestic-fo", "overseas-fo", "elw", "etfetn"} {
		app.All("/api/"+group+"/*", deps.RetiredRoutes.Handler(group))
	}
}

func onlyLSPath(path string, next fiber.Handler) fiber.Handler {
	return func(c *fiber.Ctx) error {
		// Fiber matches using a case-folded path without trailing slashes
		// unless these routing options are enabled. Ctx.Path() is unmodified.
		config := c.App().Config()
		actual := c.Path()
		expected := path
		if !config.CaseSensitive {
			actual = strings.ToLower(actual)
			expected = strings.ToLower(expected)
		}
		if !config.StrictRouting {
			actual = strings.TrimRight(actual, "/")
		}
		if (!strings.HasSuffix(expected, "/") && actual == expected) || (strings.HasSuffix(expected, "/") && strings.HasPrefix(actual, expected) && len(actual) > len(expected) && !strings.Contains(actual[len(expected):], "/")) {
			return next(c)
		}
		return c.Next()
	}
}

// This call sequence is the pre-switch registration order in register mode.
func registerUnusedTRRoutes(api fiber.Router, deps *handlers.Deps) {
	if deps.RetiredRoutes.Mode() != "register" {
		return
	}
	domesticBond := api.Group("/domestic-bond")
	handlers.RegisterDomesticBondQuoteGenerated(domesticBond.Group("/quote"), deps)
	domesticFO := api.Group("/domestic-fo")
	overseasFO := api.Group("/overseas-fo")
	handlers.RegisterLSFutureMarketData(domesticFO.Group("/quote"), overseasFO.Group("/quote"), deps)
	handlers.RegisterDomesticFutureoptionQuoteGenerated(domesticFO.Group("/quote"), deps)
	handlers.RegisterOverseasFutureoptionQuoteGenerated(overseasFO.Group("/quote"), deps)
	elw := api.Group("/elw")
	handlers.RegisterElwQuoteGenerated(elw.Group("/quote"), deps)
	etfetn := api.Group("/etfetn")
	handlers.RegisterEtfetnQuoteGenerated(etfetn.Group("/quote"), deps)
}

func envDefault(key, def string) string {
	v := os.Getenv(key)
	if v == "" {
		return def
	}
	return v
}

func defaultDataRoot() string {
	if v := os.Getenv("DATA_ROOT"); v != "" {
		return v
	}
	if err := os.MkdirAll("/app/data", 0o755); err == nil {
		return "/app/data"
	}
	if _, err := os.Stat("../backtester/templates"); err == nil {
		return filepath.Clean("../.data")
	}
	return filepath.Clean(".data")
}

// forwardEngine is a tiny pass-through proxy used by /api/engine/*.
func forwardEngine(c *fiber.Ctx, base, path string) error {
	if base == "" {
		return c.Status(fiber.StatusBadGateway).JSON(fiber.Map{"error": "no upstream"})
	}
	url := base + path
	if q := c.Request().URI().QueryString(); len(q) > 0 {
		url += "?" + string(q)
	}
	c.Request().Header.Set(fiber.HeaderHost, "")
	return c.Redirect(url, fiber.StatusTemporaryRedirect)
}
