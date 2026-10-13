package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

// writeUSMaster lays down a us-symbols.json like the core-engine collector does.
func writeUSMaster(t *testing.T, rows []map[string]any) string {
	t.Helper()
	root := t.TempDir()
	raw, err := json.Marshal(rows)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	path := newUSSymbolStore(root).path()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatalf("mkdir: %v", err)
	}
	if err := os.WriteFile(path, raw, 0o600); err != nil {
		t.Fatalf("write: %v", err)
	}
	return root
}

// **회귀 고정: `@US`/`@ALL` 는 실시간 구독 목록이 아니라 미장 마스터 전종목이다.**
//
// 종전에는 `lsConfiguredOverseasSymbols()`(env 23종)만 반환해 `@US`=23,
// `@ALL`=4,391 이 나왔다. 마스터에 12,228종을 갖고 있는데도 그랬다.
func TestOverseasUniverseComesFromTheMasterNotTheFeedSubscription(t *testing.T) {
	root := writeUSMaster(t, []map[string]any{
		// active=false 가 대다수다. 그 필드는 "실시간 구독 중인가"라서
		// 필터로 쓰면 고치려던 증상으로 되돌아간다.
		{"symbol": "F", "exchange": "NYS", "name_en": "FORD MOTOR", "name_ko": "포드", "active": false},
		{"symbol": "T", "exchange": "NYS", "name_en": "AT&T INC", "name_ko": "AT&T", "active": false},
		{"symbol": "AAPL", "exchange": "NAS", "name_en": "APPLE INC", "name_ko": "애플", "active": true},
	})
	store := newUSSymbolStore(root)

	members, total := store.overseasUniverseMembers(0)
	codes := map[string]bool{}
	for _, m := range members {
		codes[m.Code] = true
	}
	if !codes["F"] || !codes["T"] {
		t.Fatalf("구독하지 않는 마스터 종목도 포함해야 한다: %v", codes)
	}
	// 구독 목록(기본 23종)과 마스터의 합집합이므로 3보다 크다.
	if total <= 3 {
		t.Fatalf("구독 목록과 마스터의 합집합이어야 한다, total=%d", total)
	}
	if len(members) != total {
		t.Fatalf("cap 0 이면 자르지 않는다: %d vs %d", len(members), total)
	}
}

// 실시간 구독 종목이 앞에 온다 — cap 으로 잘릴 때 따라갈 수 있는 종목이 남아야 한다.
func TestOverseasUniversePutsSubscribedSymbolsFirst(t *testing.T) {
	root := writeUSMaster(t, []map[string]any{
		{"symbol": "ZZZZ", "exchange": "NAS", "name_en": "ZZZ CORP", "active": false},
	})
	store := newUSSymbolStore(root)

	members, total := store.overseasUniverseMembers(3)
	if len(members) != 3 {
		t.Fatalf("cap 3 이면 3개만: %d", len(members))
	}
	if total <= 3 {
		t.Fatalf("자르기 전 총계를 알려줘야 한다: %d", total)
	}
	// 기본 구독 목록의 첫 종목이 AAPL 이다.
	if members[0].Code != "AAPL" {
		t.Fatalf("구독 종목이 먼저 와야 한다, got %s", members[0].Code)
	}
	for _, m := range members {
		if m.Code == "ZZZZ" {
			t.Fatalf("cap 안에서는 구독 종목이 마스터 꼬리보다 우선이다")
		}
	}
}

// 중복 제거 — 구독 목록과 마스터에 같은 종목이 있어도 한 번만.
func TestOverseasUniverseDedupesSubscribedAndMaster(t *testing.T) {
	root := writeUSMaster(t, []map[string]any{
		{"symbol": "AAPL", "exchange": "NAS", "name_en": "APPLE INC", "active": true},
	})
	members, _ := newUSSymbolStore(root).overseasUniverseMembers(0)
	count := 0
	for _, m := range members {
		if m.Code == "AAPL" {
			count++
		}
	}
	if count != 1 {
		t.Fatalf("AAPL 이 %d 번 나왔다", count)
	}
}

// 마스터 파일이 없으면 구독 목록으로 폴백한다(유니버스가 비지 않는다).
func TestOverseasUniverseFallsBackWhenMasterMissing(t *testing.T) {
	members, total := newUSSymbolStore(t.TempDir()).overseasUniverseMembers(0)
	if len(members) == 0 || total == 0 {
		t.Fatalf("마스터가 없어도 구독 목록은 나와야 한다")
	}
}
