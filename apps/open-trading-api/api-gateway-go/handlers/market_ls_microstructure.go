package handlers

// LS 미세구조 정규 경로. generated KIS quote surface는 explorer/manual 호환으로
// 남기되 자동 context/TradingAgents 소비자는 이 세 경로만 사용한다.

import (
	"net/url"
	"strings"

	"github.com/gofiber/fiber/v2"
)

func marketShortLoanLS(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		code := normalizeStockCode(c.Params("code"))
		if code == "" {
			return errJSON(c, fiber.StatusBadRequest, "stock code required")
		}
		query := url.Values{}
		if value := strings.TrimSpace(c.Query("from")); value != "" {
			query.Set("from", value)
		}
		if value := strings.TrimSpace(c.Query("to")); value != "" {
			query.Set("to", value)
		}
		path := "/api/ls/short-loan/" + url.PathEscape(code)
		if encoded := query.Encode(); encoded != "" {
			path += "?" + encoded
		}
		payload, err := fetchCoreLSPayload(d, c, path)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		return c.JSON(payload)
	}
}

func marketDomesticFutureSummaryLS(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		path := "/api/ls/domestic-future/summary"
		if contract := strings.TrimSpace(c.Query("contract")); contract != "" {
			path += "?contract=" + url.QueryEscape(contract)
		}
		payload, err := fetchCoreLSPayload(d, c, path)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		return c.JSON(payload)
	}
}

func marketOverseasFutureProxyLS(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		product := strings.ToUpper(strings.TrimSpace(c.Params("product")))
		if product != "NQ" && product != "ES" {
			return errJSON(c, fiber.StatusBadRequest, "product must be NQ or ES")
		}
		path := "/api/ls/overseas-future-proxy/" + url.PathEscape(product)
		if contract := strings.TrimSpace(c.Query("contract")); contract != "" {
			path += "?contract=" + url.QueryEscape(contract)
		}
		payload, err := fetchCoreLSPayload(d, c, path)
		if err != nil {
			return writeErrorEnvelope(
				c,
				fiber.StatusServiceUnavailable,
				err.Error(),
				map[string]any{"credential_identity": overseasFutureCredentialIdentity(d)},
			)
		}
		payload["credential_identity"] = overseasFutureCredentialIdentity(d)
		return c.JSON(payload)
	}
}

func overseasFutureCredentialIdentity(d *Deps) map[string]any {
	if d == nil || d.LS == nil {
		return map[string]any{"account_identifier": map[string]any{
			"present": false, "length": 0, "redacted_characters": 0,
		}}
	}
	return map[string]any{"account_identifier": d.LS.AccountIdentity("prod")}
}

func RegisterLSFutureMarketData(domesticFO, overseasFO fiber.Router, d *Deps) {
	domesticFO.Get("/ls-summary", marketDomesticFutureSummaryLS(d))
	overseasFO.Get("/ls-proxy/:product", marketOverseasFutureProxyLS(d))
}
