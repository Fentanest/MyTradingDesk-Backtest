package handlers

// 커뮤니티 이미지 프록시 — **이것만 남았다.**
//
// 종전에 이 게이트웨이는 네이버·토스(국장)와 StockTwits·Reddit(미장) 커뮤니티를 **Go 로 직접
// 긁었다**(`market_community.go` 1,163줄 + `overseas_community.go` 437줄). 그 경로는 데스크가
// context-service 패널로 옮겨 가면서 죽었다 — 프런트 `live/community.ts` 주석이 이유를 남겼다:
// *"context-service 는 같은 두 소스에 씽크풀까지 이미 수집하므로, 패널을 쓰면 3열이 그대로
// 채워진다. 스크래퍼를 하나 더 만들지 않고 소스가 늘어난다."*
//
// 2026-08-19 철거 시점 실측: `getCommunity()`·`getOverseasCommunity()` **호출자 0곳**, 저장소
// 전체에서 `/quote/community/:code` 를 치는 코드 없음, 게이트웨이 로그의 호출 6건도 전부
// 진단용 curl 이었다.
//
// **이미지 프록시만 살아 있다.** 프런트 `lib/community.ts:97` 의 `getCommunityImageProxyUrl()`
// 이 이 라우트를 쓴다 — 커뮤니티 글의 이미지는 원본 호스트가 Referer 를 검사해 브라우저에서
// 직접 못 불러오기 때문이다(그래서 아래 `communityMediaReferer` 가 있다).

import (
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	communityHTTPTimeout   = 20 * time.Second
	maxCommunityMediaBytes = 12 << 20
)

var (
	communityHTTPClient = &http.Client{Timeout: communityHTTPTimeout}
	communityHeaders    = map[string]string{
		"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36",
	} // 이미지 프록시가 허용하는 원본 호스트. 커뮤니티 스크래퍼를 철거해도 **이 목록은 남는다**
	// — 프런트가 보여 주는 이미지의 출처가 여기이기 때문이다.
	communityMediaAllowedHosts = []string{
		"forum.tossinvest.com",
		"tossinvest.com",
		".tossinvest.com",
		"sec-discuss-phinf.pstatic.net",
		".pstatic.net",
		"i.redd.it",
		"preview.redd.it",
		"external-preview.redd.it",
		".redditmedia.com",
		"charts.stocktwits-cdn.com",
		"photos.stocktwits-cdn.com",
		"images.stocktwits-cdn.com",
		".stocktwits-cdn.com",
	}
)

func marketCommunityMedia() fiber.Handler {
	return func(c *fiber.Ctx) error {
		rawURL := strings.TrimSpace(c.Query("url"))
		if rawURL == "" {
			return errJSON(c, fiber.StatusBadRequest, "url required")
		}

		parsedURL, err := url.Parse(rawURL)
		if err != nil || parsedURL == nil || parsedURL.Hostname() == "" {
			return errJSON(c, fiber.StatusBadRequest, "invalid media url")
		}

		scheme := strings.ToLower(strings.TrimSpace(parsedURL.Scheme))
		if scheme != "https" && scheme != "http" {
			return errJSON(c, fiber.StatusBadRequest, "unsupported media url scheme")
		}
		if !isAllowedCommunityMediaHost(parsedURL.Hostname()) {
			return errJSON(c, fiber.StatusForbidden, "community media host not allowed")
		}

		req, err := http.NewRequestWithContext(c.Context(), http.MethodGet, parsedURL.String(), nil)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "community media request build failed")
		}
		for key, value := range communityHeaders {
			req.Header.Set(key, value)
		}
		req.Header.Set("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
		if referer := communityMediaReferer(parsedURL.Hostname()); referer != "" {
			req.Header.Set("Referer", referer)
		}

		resp, err := communityHTTPClient.Do(req)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, fmt.Sprintf("community media fetch failed: %v", err))
		}
		defer resp.Body.Close()

		if resp.StatusCode >= http.StatusBadRequest {
			return errJSON(c, fiber.StatusBadGateway, fmt.Sprintf("community media upstream returned HTTP %d", resp.StatusCode))
		}

		body, err := io.ReadAll(io.LimitReader(resp.Body, maxCommunityMediaBytes+1))
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "community media read failed")
		}
		if len(body) > maxCommunityMediaBytes {
			return errJSON(c, fiber.StatusBadGateway, "community media too large")
		}

		contentType := strings.TrimSpace(resp.Header.Get("Content-Type"))
		if contentType == "" {
			contentType = http.DetectContentType(body)
		}
		if !strings.HasPrefix(strings.ToLower(contentType), "image/") {
			return errJSON(c, fiber.StatusBadGateway, "community media is not an image")
		}

		c.Set(fiber.HeaderContentType, contentType)
		c.Set(fiber.HeaderCacheControl, "public, max-age=300")
		if etag := strings.TrimSpace(resp.Header.Get("ETag")); etag != "" {
			c.Set(fiber.HeaderETag, etag)
		}
		return c.Send(body)
	}
}

func isAllowedCommunityMediaHost(host string) bool {
	normalized := strings.ToLower(strings.TrimSpace(host))
	if normalized == "" {
		return false
	}
	for _, candidate := range communityMediaAllowedHosts {
		if candidate == normalized {
			return true
		}
		if strings.HasPrefix(candidate, ".") && strings.HasSuffix(normalized, candidate) {
			return true
		}
	}
	return false
}

func communityMediaReferer(host string) string {
	normalized := strings.ToLower(strings.TrimSpace(host))
	switch {
	case strings.Contains(normalized, "tossinvest.com"):
		return "https://www.tossinvest.com/"
	case strings.Contains(normalized, "pstatic.net"):
		return "https://finance.naver.com/"
	case strings.Contains(normalized, "redd.it") || strings.Contains(normalized, "reddit"):
		return "https://www.reddit.com/"
	case strings.Contains(normalized, "stocktwits"):
		return "https://stocktwits.com/"
	default:
		return ""
	}
}
