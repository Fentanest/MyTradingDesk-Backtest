package ussession

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

// contractPath 는 Go/TS 공용 계약본이다. TS 쪽(us-session.test.ts)이 같은 파일을
// 읽으므로, 한쪽 시간표만 바뀌면 반대쪽 테스트가 깨진다 — 그게 이 파일의 목적이다.
const contractRelPath = "../../contracts/us-session-contract.json"

type contractWindow struct {
	Code     string `json:"code"`
	Label    string `json:"label"`
	StartMin int    `json:"start_min"`
	EndMin   int    `json:"end_min"`
}

type contractCase struct {
	Why         string `json:"why"`
	Instant     string `json:"instant"`
	ET          string `json:"et"`
	Code        string `json:"code"`
	TradingDate string `json:"trading_date"`
	Open        bool   `json:"open"`
}

type contractFile struct {
	Version  int              `json:"version"`
	Timezone string           `json:"timezone"`
	Windows  []contractWindow `json:"windows"`
	Cases    []contractCase   `json:"cases"`
}

func loadContract(t *testing.T) contractFile {
	t.Helper()
	raw, err := os.ReadFile(filepath.Clean(contractRelPath))
	if err != nil {
		// skip 하지 않는다 — 계약본이 사라지면 두 구현이 조용히 갈라진다.
		t.Fatalf("계약본을 읽지 못했다(%s): %v", contractRelPath, err)
	}
	var f contractFile
	if err := json.Unmarshal(raw, &f); err != nil {
		t.Fatalf("계약본 JSON 파싱 실패: %v", err)
	}
	if len(f.Windows) == 0 || len(f.Cases) == 0 {
		t.Fatal("계약본이 비어 있다")
	}
	return f
}

// 시간표 자체가 계약본과 같은가. 상수를 하나 옮기면 여기서 잡힌다.
func TestWindowsMatchContract(t *testing.T) {
	f := loadContract(t)
	if f.Timezone != ZoneName {
		t.Fatalf("timezone = %q, want %q", f.Timezone, ZoneName)
	}
	if len(Windows) != len(f.Windows) {
		t.Fatalf("창 개수 = %d, 계약본 %d", len(Windows), len(f.Windows))
	}
	for i, want := range f.Windows {
		got := Windows[i]
		if string(got.Code) != want.Code || got.Label != want.Label ||
			got.StartMin != want.StartMin || got.EndMin != want.EndMin {
			t.Fatalf("창[%d] = %+v, 계약본 %+v", i, got, want)
		}
	}
	// 표가 하루를 빈틈·겹침 없이 덮는가 — 덮지 않으면 어떤 분은 세션이 없다.
	if Windows[0].StartMin != 0 || Windows[len(Windows)-1].EndMin != minutesPerDay {
		t.Fatal("시간표가 00:00~24:00 을 덮지 않는다")
	}
	for i := 1; i < len(Windows); i++ {
		if Windows[i].StartMin != Windows[i-1].EndMin {
			t.Fatalf("창[%d] 시작 %d 이 앞 창 끝 %d 과 다르다", i, Windows[i].StartMin, Windows[i-1].EndMin)
		}
	}
}

// 계약본의 모든 케이스를 **고정 시각 주입**으로 검증한다(현재 시각 의존 없음).
// At(절대시각) 과 FromLocal(피드가 준 현지 시각) 두 경로가 같은 답을 내야 한다.
func TestContractCases(t *testing.T) {
	f := loadContract(t)
	for _, tc := range f.Cases {
		t.Run(tc.Why, func(t *testing.T) {
			instant, err := time.Parse(time.RFC3339, tc.Instant)
			if err != nil {
				t.Fatalf("instant 파싱 실패 %q: %v", tc.Instant, err)
			}

			got := At(instant)
			if got.ETDate+" "+got.ETTime != tc.ET {
				t.Fatalf("ET 벽시계 = %q, want %q", got.ETDate+" "+got.ETTime, tc.ET)
			}
			if string(got.Code) != tc.Code {
				t.Fatalf("At code = %q, want %q", got.Code, tc.Code)
			}
			if got.TradingDate != tc.TradingDate {
				t.Fatalf("At trading_date = %q, want %q", got.TradingDate, tc.TradingDate)
			}
			if got.Open != tc.Open {
				t.Fatalf("At open = %v, want %v", got.Open, tc.Open)
			}

			// 피드 경로: ovsdate/trdtm 문자열만으로 같은 판정이 나와야 한다.
			etDate := tc.ET[:10]
			etTime := tc.ET[11:]
			local, ok := FromLocal(etDate, etTime)
			if !ok {
				t.Fatalf("FromLocal(%q,%q) 파싱 실패", etDate, etTime)
			}
			if local.Code != got.Code || local.TradingDate != got.TradingDate || local.Open != got.Open {
				t.Fatalf("FromLocal = %+v, At = %+v (두 경로가 갈라졌다)", local, got)
			}
		})
	}
}

// 서버 로컬 타임존이 무엇이든 같은 답이어야 한다. 종전 convertToTimezone 은
// LoadLocation 실패를 먹고 now 를 그대로 돌려줘 로컬 존으로 판정했다.
func TestAtIgnoresServerLocalZone(t *testing.T) {
	instant := time.Date(2026, 8, 7, 13, 30, 0, 0, time.UTC) // 09:30 EDT
	zones := []*time.Location{
		time.UTC,
		time.FixedZone("KST", 9*3600),
		time.FixedZone("PST", -8*3600),
	}
	for _, z := range zones {
		got := At(instant.In(z))
		if got.Code != Regular || got.TradingDate != "2026-08-07" {
			t.Fatalf("%s 에서 %+v", z, got)
		}
	}
}

// FromLocal 은 LS 가 실제로 주는 포맷(YYYYMMDD / HHMMSS)을 그대로 받아야 한다.
// 실측 md:last:AAPL 의 trade_time 이 "175952" 였다.
func TestFromLocalAcceptsFeedFormats(t *testing.T) {
	cases := []struct {
		date, clock string
		want        Code
	}{
		{"20260807", "175952", After},     // LS GSC 원본 포맷
		{"2026-08-07", "17:59:52", After}, // 구분자 포함
		{"20260807", "0930", Regular},     // 초 생략
		{"20260807", "093000", Regular},
		{"20260807", "092959", Premarket},
	}
	for _, tc := range cases {
		got, ok := FromLocal(tc.date, tc.clock)
		if !ok {
			t.Fatalf("FromLocal(%q,%q) 실패", tc.date, tc.clock)
		}
		if got.Code != tc.want {
			t.Fatalf("FromLocal(%q,%q) = %q, want %q", tc.date, tc.clock, got.Code, tc.want)
		}
	}
	for _, bad := range [][2]string{{"", "093000"}, {"20260807", ""}, {"2026080", "093000"}, {"20260807", "9x3000"}, {"20261307", "093000"}, {"20260807", "253000"}} {
		if _, ok := FromLocal(bad[0], bad[1]); ok {
			t.Fatalf("FromLocal(%q,%q) 이 통과했다", bad[0], bad[1])
		}
	}
}

func TestParseAcceptsDeskTabIDs(t *testing.T) {
	cases := map[string]Code{
		"pre": Premarket, "premarket": Premarket,
		"regular": Regular, "after": After,
		"daytime": Daytime, "day": Daytime,
		"  REGULAR  ": Regular,
	}
	for token, want := range cases {
		got, ok := Parse(token)
		if !ok || got != want {
			t.Fatalf("Parse(%q) = (%q,%v), want %q", token, got, ok, want)
		}
	}
	// 빈 값·미상은 "세션 미지정" 이어야 한다 — 호출부가 종전 동작을 유지한다.
	for _, token := range []string{"", "   ", "nxt", "unified", "J", "정규장"} {
		if got, ok := Parse(token); ok {
			t.Fatalf("Parse(%q) = %q (미지정이어야 한다)", token, got)
		}
	}
	if DeskID(Premarket) != "pre" || DeskID(Regular) != "regular" || DeskID(After) != "after" {
		t.Fatal("데스크 탭 id 매핑이 깨졌다")
	}
}
