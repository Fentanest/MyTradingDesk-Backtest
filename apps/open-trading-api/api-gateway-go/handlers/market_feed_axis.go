package handlers

import (
	"context"
	"strings"
	"sync"
	"time"
)

// LS 실시간 버스의 **축(venue)** 판정 한 곳.
//
// 왜 필요한가: `md:last:{code}` / `md:orderbook:{code}` / `md:candle:{code}:1m` 은
// 코드당 단일 키라 **venue 차원이 없다**. 그 값이 어느 축인지는 피드가 어떤 TR 을
// 구독했는지(`LS_FEED_MARKET_MODE`)로만 결정되고, 피드는 그걸 `md:feed:status` 의
// `feed_mode` 로 게시한다(ls-market-feed/config.go, universe.go:
// unified→US3/UH1, krx→S3_/H1_, nxt→NS3/NH1).
//
// CLAUDE.md 12 는 "NX/UN 캐시를 J 캐시와 섞어 재사용해 다른 세션 값을 덮어쓰는
// 회귀"를 금지한다. 그래서 버스를 읽는 경로는 전부 "이 스냅샷의 축"을 먼저 물어보고,
// **요청 축과 다르면 그 값을 쓰지 않는다**. 다른 축 값을 그 축인 척 내보내지 않고,
// 축이 어긋나면 LS REST의 명시 `exchgubun`을 사용하거나 정직하게
// "이 세션 데이터 없음"으로 남긴다. KIS 시세로 보강하지 않는다.
const (
	feedAxisCacheTTL = 5 * time.Second
	// feedAxisFallback: `md:feed:status` 를 못 읽었을 때의 가정. 배포 기본값이
	// `LS_FEED_MARKET_MODE=unified`(docker-compose.yml)라 통합으로 본다. 이 가정이
	// 틀리면 J/NX 가 통합값을 먹는 게 아니라 **통합이 굶는** 쪽으로 틀리므로 안전하다.
	feedAxisFallback = "unified"
)

var (
	feedAxisMu   sync.Mutex
	feedAxisVal  string
	feedAxisAt   time.Time
	feedAxisOnce bool
)

// normalizeFeedModeToVenue maps ls-market-feed 의 feed_mode 를 캔들스토어 venue
// 어휘(krx|nxt|unified)로 옮긴다.
func normalizeFeedModeToVenue(feedMode string) string {
	switch strings.ToLower(strings.TrimSpace(feedMode)) {
	case "krx", "k", "j":
		return "krx"
	case "nxt", "nx", "n":
		return "nxt"
	case "unified", "un", "u":
		return "unified"
	default:
		return ""
	}
}

// lsBusVenue 는 지금 LS 실시간 버스가 싣고 있는 축을 돌려준다(krx|nxt|unified).
// 5초 캐시 — 분봉/시세/호가 요청마다 HGETALL 을 치지 않기 위해서다. 피드 모드는
// 컨테이너 기동 시 고정되는 값이라 이 정도 지연은 무해하다.
func lsBusVenue(ctx context.Context, d *Deps) string {
	feedAxisMu.Lock()
	if feedAxisOnce && time.Since(feedAxisAt) < feedAxisCacheTTL {
		v := feedAxisVal
		feedAxisMu.Unlock()
		return v
	}
	feedAxisMu.Unlock()

	venue := feedAxisFallback
	if d != nil && d.MarketData != nil {
		if status, err := d.MarketData.FeedStatus(ctx); err == nil {
			if v := normalizeFeedModeToVenue(status["feed_mode"]); v != "" {
				venue = v
			}
		}
	}

	feedAxisMu.Lock()
	feedAxisVal, feedAxisAt, feedAxisOnce = venue, time.Now(), true
	feedAxisMu.Unlock()
	return venue
}

// lsBusServesVenue: 요청한 venue 를 LS 버스 스냅샷으로 채워도 되는가.
func lsBusServesVenue(ctx context.Context, d *Deps, venue string) bool {
	return lsBusVenue(ctx, d) == venue
}
