package handlers

import (
	"os"
	"testing"
	"time"
)

// `?points=N` 이 없던 시절 미장 워치리스트 응답이 1.2MB 였고, 사이드바 곡선은
// 그중 수십 점만 썼다. 30초 폴이 그 1.2MB 를 통째로 반복 수신하던 것이 이
// 파라미터를 만든 이유다(CLAUDE.md 7).
func TestParseTrendPointLimit(t *testing.T) {
	cases := []struct {
		raw  string
		want int
	}{
		{"", 0},      // 미지정 = 제한 없음(기존 소비자 무영향)
		{"0", 0},     // 0 도 제한 없음
		{"-5", 0},    // 음수는 무시 — 조용히 곡선이 잘리는 것보다 전량이 안전
		{"abc", 0},   // 해석 불가도 무시
		{" 72 ", 72}, // 공백 허용
		{"72", 72},
		{"999999", marketTrendMaxPoints}, // 상한으로 접는다
	}
	for _, c := range cases {
		if got := parseTrendPointLimit(c.raw); got != c.want {
			t.Fatalf("parseTrendPointLimit(%q) = %d, want %d", c.raw, got, c.want)
		}
	}
}

// 자르는 쪽은 **최근**이어야 한다. 곡선의 오른쪽 끝(최신가)이 잘리면
// 사이드바가 현재가와 어긋난 끝점을 그린다.
func TestTrimTrendSeriesPointsKeepsMostRecent(t *testing.T) {
	mk := func(n int) []MarketTrendPoint {
		out := make([]MarketTrendPoint, n)
		for i := range out {
			out[i] = MarketTrendPoint{Timestamp: int64(i), Price: float64(1000 + i)}
		}
		return out
	}
	series := []marketTrendSeriesFile{
		{Symbol: "A005930", Points: mk(500)},
		{Symbol: "A000660", Points: mk(10)}, // 상한보다 짧으면 그대로
	}
	out := trimTrendSeriesPoints(series, 72)

	if len(out[0].Points) != 72 {
		t.Fatalf("긴 계열 길이 = %d, want 72", len(out[0].Points))
	}
	last := out[0].Points[len(out[0].Points)-1]
	if last.Timestamp != 499 || last.Price != 1499 {
		t.Fatalf("최신 점이 잘렸다: %+v", last)
	}
	if first := out[0].Points[0]; first.Timestamp != 428 {
		t.Fatalf("최근 72개가 아니다: 첫 점 %+v", first)
	}
	if len(out[1].Points) != 10 {
		t.Fatalf("짧은 계열을 건드렸다: %d", len(out[1].Points))
	}
}

// 빈 계열/빈 포인트에서 패닉하지 않는다.
func TestTrimTrendSeriesPointsHandlesEmpty(t *testing.T) {
	if got := trimTrendSeriesPoints(nil, 10); got != nil {
		t.Fatalf("nil 입력에 %v", got)
	}
	out := trimTrendSeriesPoints([]marketTrendSeriesFile{{Symbol: "A", Points: nil}}, 10)
	if len(out) != 1 || len(out[0].Points) != 0 {
		t.Fatalf("빈 포인트 처리 실패: %+v", out)
	}
}

// 상한이 하루를 덮어야 한다. 30초 간격 × 24시간 = 2,880.
// 종전 2,000(16.7시간)에서는 미장이 매일 상한에 닿아 곡선 왼쪽 끝이 세션 시작이
// 아니게 됐다 — 미장은 KST 기준 닫힌 구간이 09:00~10:00 한 시간뿐이라
// 하루 약 23시간(2,760점)을 기록한다.
func TestMarketTrendMaxPointsCoversAFullDay(t *testing.T) {
	const perDay = int(24 * time.Hour / marketTrendTickInterval)
	if marketTrendMaxPoints < perDay {
		t.Fatalf("marketTrendMaxPoints = %d, 하루치 %d 점을 못 담는다", marketTrendMaxPoints, perDay)
	}
	// 미장 실측 기록 구간(약 23시간)도 상한 안이어야 한다.
	const overseasPerDay = int(23 * time.Hour / marketTrendTickInterval)
	if marketTrendMaxPoints < overseasPerDay {
		t.Fatalf("미장 하루 %d 점이 상한 %d 을 넘는다", overseasPerDay, marketTrendMaxPoints)
	}
}

func TestSnapshotConfigsDropsDormantEmptyProfiles(t *testing.T) {
	recorder := &MarketTrendRecorder{config: map[string]marketTrendWatchlistConfig{}}
	recorder.config["idle|prod"] = marketTrendWatchlistConfig{User: "idle", Mode: "prod"}
	recorder.config["active|prod"] = marketTrendWatchlistConfig{
		User: "active", Mode: "prod",
		Domestic: []DomesticTrendWatchlistEntry{{Code: "005930"}},
	}
	configs := recorder.snapshotConfigs()
	if len(configs) != 1 || configs[0].User != "active" {
		t.Fatalf("dormant config was not filtered: %+v", configs)
	}
}

// N9-6 수치 회귀: 하루치(2,880점) 파일의 다음 점 하나는 전체 JSON이 아니라
// 작은 journal record 하나만 써야 한다. 논리 조회 결과는 종전과 동일하게 최근
// 2,880점이며 가장 오래된 점 하나만 밀려난다.
func TestMarketTrendIncrementalWriteAvoidsWholeFileBurst(t *testing.T) {
	recorder := &MarketTrendRecorder{
		root:   t.TempDir(),
		config: map[string]marketTrendWatchlistConfig{},
		cache:  map[string]marketTrendSeriesFile{},
	}
	points := make([]MarketTrendPoint, marketTrendMaxPoints)
	for index := range points {
		points[index] = MarketTrendPoint{
			Timestamp: int64(index+1) * marketTrendBucketMS,
			Price:     100 + float64(index)/10_000,
		}
	}
	base := marketTrendSeriesFile{
		Market: "overseas", Symbol: "AAPL", Exchange: "NAS", Date: "2026-09-04",
		UpdatedAt: "2026-09-04T20:00:00-04:00", Points: points,
	}
	if err := recorder.storeSeriesFile("default", "prod", base); err != nil {
		t.Fatal(err)
	}
	path := recorder.seriesPath("default", "prod", "overseas", "", "NAS", "AAPL", "2026-09-04")
	baseStat, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	nextTimestamp := int64(marketTrendMaxPoints+1) * marketTrendBucketMS
	if err := recorder.appendSeriesPoint(
		"default", "prod", "overseas", "", "AAPL", "Apple", "NAS", "2026-09-04",
		time.UnixMilli(nextTimestamp), 222.25,
	); err != nil {
		t.Fatal(err)
	}
	journalStat, err := os.Stat(marketTrendSeriesJournalPath(path))
	if err != nil {
		t.Fatal(err)
	}
	if journalStat.Size()*20 >= baseStat.Size() {
		t.Fatalf("incremental write is not at least 20x smaller: base=%d journal=%d", baseStat.Size(), journalStat.Size())
	}
	t.Logf("N9-6 market trend write bytes: full=%d delta=%d reduction=%.2f%%", baseStat.Size(), journalStat.Size(), 100*(1-float64(journalStat.Size())/float64(baseStat.Size())))

	recorder.cache = map[string]marketTrendSeriesFile{}
	loaded, ok := recorder.loadSeriesFile("default", "prod", "overseas", "", "NAS", "AAPL", "2026-09-04")
	if !ok {
		t.Fatal("journal-backed series did not reload")
	}
	if len(loaded.Points) != marketTrendMaxPoints {
		t.Fatalf("logical point count=%d, want=%d", len(loaded.Points), marketTrendMaxPoints)
	}
	if loaded.Points[0].Timestamp != 2*marketTrendBucketMS {
		t.Fatalf("oldest point was not trimmed: %+v", loaded.Points[0])
	}
	last := loaded.Points[len(loaded.Points)-1]
	if last.Timestamp != nextTimestamp || last.Price != 222.25 {
		t.Fatalf("latest journal point mismatch: %+v", last)
	}
}
