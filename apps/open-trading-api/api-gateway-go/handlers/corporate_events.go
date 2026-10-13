package handlers

// 기업행위(감자·재상장) 원장 — core-engine 일일 갱신이
// candle-store/corporate-events.json 으로 다시 쓴다(전 종목 일봉 스캔:
// 인접 종가 0.5x~2.0x 이탈 = 상하한가 ±30% 로는 불가능한 점프).
//
// 유니버스 프리필터가 이걸 읽어 **최근 이벤트 종목을 자동매매 대상에서
// 제외**한다. 감자 종목은 대부분 관리종목/한계기업이고, 가격만 보는
// 신호·백테스트가 점프를 손익으로 오인한다(실측: 9:1 감자를 +800% 로).

import (
	"encoding/json"
	"log"
	"os"
	"path/filepath"
	"sync"
	"time"
)

type corporateEvent struct {
	Ts    int64   `json:"ts"`
	Ratio float64 `json:"ratio"`
}

// 최근 이벤트만 제외한다 — 80~00년대 딥 히스토리 이벤트(182종목)까지 다
// 빼면 유니버스가 이유 없이 준다. 감자 후 정상화에 걸리는 시간 감각으로 3년.
const corporateEventExclusionWindow = 3 * 365 * 24 * time.Hour

var corporateEventCache struct {
	sync.Mutex
	loadedAt time.Time
	modTime  time.Time
	codes    map[string]bool
}

// recentCorporateEventCodes returns codes with a jump event inside the exclusion
// window. Failures degrade to "no exclusions" — the ledger is a quality filter,
// not a correctness gate, so a missing file must not break universe resolution.
func recentCorporateEventCodes(dataRoot string) map[string]bool {
	path := filepath.Join(dataRoot, "candle-store", "corporate-events.json")
	st, err := os.Stat(path)
	if err != nil {
		return nil
	}

	corporateEventCache.Lock()
	defer corporateEventCache.Unlock()
	// mtime 이 그대로면 캐시 재사용(원장은 하루 한 번 바뀐다).
	if corporateEventCache.codes != nil && st.ModTime().Equal(corporateEventCache.modTime) {
		return corporateEventCache.codes
	}

	raw, err := os.ReadFile(path)
	if err != nil {
		return corporateEventCache.codes
	}
	var ledger map[string][]corporateEvent
	if err := json.Unmarshal(raw, &ledger); err != nil {
		log.Printf("corporate-events ledger parse failed: %v", err)
		return corporateEventCache.codes
	}
	cutoff := time.Now().Add(-corporateEventExclusionWindow).Unix()
	codes := make(map[string]bool)
	for code, events := range ledger {
		for _, ev := range events {
			if ev.Ts >= cutoff {
				codes[code] = true
				break
			}
		}
	}
	corporateEventCache.codes = codes
	corporateEventCache.modTime = st.ModTime()
	corporateEventCache.loadedAt = time.Now()
	return codes
}
