package handlers

// V1c 결론: t8424는 코드·이름 catalog일 뿐 가격 목록이 아니며, t1511은 사용자가
// 고른 업종 한 건의 quote다. 시장 root 001/101/301을 t1511로 조회해 업종 행처럼
// 복제하던 계약은 대표지수와 중복되므로 폐기했다. 전체 업종 가격 fan-out은 paced
// materialized store가 생기기 전까지 만들지 않고, catalog와 명시적 미구현 상태만
// 반환한다. 2026-09-03 t8424 252행 실측 범위(002..030, 111..122,
// 303..346)를 쓰며 catalog 실제 포함 여부도 함께 확인한다. KIS식 4자리 범위
// (1000..1999/2000..2999)를 재사용하는 안은 LS upcode가 3자리라 기각했다.

import (
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const domesticIndexCategoryPriceTRID = "FHPUP02140000"

const (
	indexCategoryCacheTTL      = 60 * time.Second
	indexCategoryCacheStaleTTL = 12 * time.Hour
)

// marketIndexCategoryPrice exposes the t8424 catalog for one representative
// market group. output2 intentionally stays empty: it is a price-list field and
// must not be populated with representative root quotes.
func marketIndexCategoryPrice(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		params := map[string]string{
			"FID_COND_MRKT_DIV_CODE": strings.TrimSpace(c.Query("FID_COND_MRKT_DIV_CODE", c.Query("fid_cond_mrkt_div_code"))),
			"FID_INPUT_ISCD":         strings.TrimSpace(c.Query("FID_INPUT_ISCD", c.Query("fid_input_iscd"))),
			"FID_COND_SCR_DIV_CODE":  strings.TrimSpace(c.Query("FID_COND_SCR_DIV_CODE", c.Query("fid_cond_scr_div_code"))),
			"FID_MRKT_CLS_CODE":      strings.TrimSpace(c.Query("FID_MRKT_CLS_CODE", c.Query("fid_mrkt_cls_code"))),
			"FID_BLNG_CLS_CODE":      strings.TrimSpace(c.Query("FID_BLNG_CLS_CODE", c.Query("fid_blng_cls_code"))),
		}
		for key, value := range params {
			if value == "" {
				return errJSON(c, fiber.StatusBadRequest, "missing required query parameter: "+key)
			}
		}

		requestedCode := params["FID_INPUT_ISCD"]
		root := lsUpcodeForKISIndexCode(requestedCode)
		if root == "" {
			return indexCategoryUnavailable(c, "only catalog-confirmed KOSPI, KOSDAQ, and KOSPI200 roots are supported")
		}

		cacheKey := marketCacheKey("index-category-catalog-v1c", root)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}

		payload, err := fetchCoreLSPayload(d, c, "/api/ls/index-category")
		if err != nil || !lsIndexCatalogContains(asArray(payload["categories"]), root) {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale["stale"] = true
				stale["stale_reason"] = "LS t8424 catalog is unavailable or does not contain the requested root"
				return c.JSON(stale)
			}
			return indexCategoryUnavailable(c, "LS t8424 catalog is unavailable or does not contain the requested root")
		}

		catalog := lsIndexCatalogForRoot(asArray(payload["categories"]), root)
		result := fiber.Map{
			"rt_cd":               "0",
			"msg_cd":              "LS8424_CATALOG",
			"msg1":                "업종 세부 시세 미구현",
			"source":              "ls-t8424",
			"catalog":             catalog,
			"catalog_count":       len(catalog),
			"output2":             []any{},
			"detail_price_status": "unimplemented",
		}
		storeMarketCache(cacheKey, domesticIndexCategoryPriceTRID, result, indexCategoryCacheTTL, indexCategoryCacheStaleTTL)
		return c.JSON(cloneMarketPayload(result))
	}
}

// marketIndexCategoryQuote is deliberately separate from the catalog endpoint:
// one explicit non-root upcode produces at most one t1511 quote.
func marketIndexCategoryQuote(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		upcode := strings.TrimSpace(c.Params("upcode"))
		root := lsCategoryRoot(upcode)
		if root == "" {
			return indexCategoryQuoteUnavailable(c, "upcode is not a selectable KOSPI, KOSDAQ, or KOSPI200 category")
		}

		cacheKey := marketCacheKey("index-category-quote-v1c", upcode)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}

		catalog, err := fetchCoreLSPayload(d, c, "/api/ls/index-category")
		if err != nil || !lsIndexCatalogContains(asArray(catalog["categories"]), upcode) {
			return indexCategoryQuoteUnavailable(c, "LS t8424 catalog does not contain the selected upcode")
		}
		quote, err := fetchCoreLSPayload(d, c, "/api/ls/index-quote/"+url.PathEscape(upcode))
		if err != nil || parseFloat64Loose(quote["index_value"]) == 0 {
			return indexCategoryQuoteUnavailable(c, "LS t1511 selected category quote is unavailable")
		}

		result := fiber.Map{
			"rt_cd":  "0",
			"msg_cd": "LS1511_SELECTED",
			"msg1":   "ls-selected-index-category-quote",
			"source": "ls-t1511",
			"root":   root,
			"output2": []any{map[string]any{
				"bstp_cls_code":       upcode,
				"hts_kor_isnm":        asString(quote["name"]),
				"bstp_nmix_prpr":      quote["index_value"],
				"bstp_nmix_prdy_vrss": quote["change"],
				"bstp_nmix_prdy_ctrt": quote["diff_pct"],
				"acml_vol":            quote["volume"],
				"ascn_issu_cnt":       quote["advancing"],
				"down_issu_cnt":       quote["declining"],
				"stnr_issu_cnt":       quote["flat"],
			}},
		}
		storeMarketCache(cacheKey, "LS-T1511", result, indexCategoryCacheTTL, indexCategoryCacheStaleTTL)
		return c.JSON(cloneMarketPayload(result))
	}
}

func lsIndexCatalogContains(categories []any, upcode string) bool {
	for _, item := range categories {
		if row := asMap(item); row != nil && asString(row["upcode"]) == upcode {
			return true
		}
	}
	return false
}

func lsIndexCatalogForRoot(categories []any, root string) []any {
	result := make([]any, 0)
	for _, item := range categories {
		row := asMap(item)
		if row == nil {
			continue
		}
		upcode := asString(row["upcode"])
		if lsCategoryRoot(upcode) != root {
			continue
		}
		result = append(result, map[string]any{
			"upcode": upcode,
			"name":   asString(row["name"]),
		})
	}
	return result
}

// lsCategoryRoot maps only the three revalidated t8424 industry buckets. The
// representative roots themselves are excluded and remain in the major-index UI.
func lsCategoryRoot(upcode string) string {
	if len(upcode) != 3 {
		return ""
	}
	numeric, err := strconv.Atoi(upcode)
	if err != nil {
		return ""
	}
	switch {
	case numeric >= 2 && numeric <= 30:
		return "001"
	case numeric >= 111 && numeric <= 122:
		return "101"
	case numeric >= 303 && numeric <= 346:
		return "301"
	default:
		return ""
	}
}

func indexCategoryUnavailable(c *fiber.Ctx, reason string) error {
	return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
		"rt_cd":               "1",
		"msg_cd":              "LS_UNAVAILABLE",
		"msg1":                reason,
		"source":              "ls-t8424",
		"output2":             []any{},
		"detail_price_status": "unavailable",
		"unavailable":         true,
		"unavailable_reason":  reason,
	})
}

func indexCategoryQuoteUnavailable(c *fiber.Ctx, reason string) error {
	return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
		"rt_cd":              "1",
		"msg_cd":             "LS_UNAVAILABLE",
		"msg1":               reason,
		"source":             "ls-t1511",
		"output2":            []any{},
		"unavailable":        true,
		"unavailable_reason": reason,
	})
}
