package handlers

import (
	"context"
	"github.com/gofiber/fiber/v2"
	authpkg "github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
)

func manualKISContext(c *fiber.Ctx) context.Context {
	return manualKISOperationContext(c.Context())
}

func manualKISOperationContext(ctx context.Context) context.Context {
	return authpkg.WithKISOrigin(ctx, "manual")
}

// ingestionKISContext is limited by the KIS client to the private candle tuples.
func ingestionKISContext(ctx context.Context) context.Context {
	return authpkg.WithKISOrigin(ctx, "ingestion")
}
