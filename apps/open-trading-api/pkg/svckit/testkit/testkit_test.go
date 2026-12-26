package testkit

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"
)

func TestWaitLimitContract(t *testing.T) {
	limit := WaitLimit(t)
	if limit <= 0 || limit > time.Hour {
		t.Fatalf("WaitLimit = %v, want (0, 1h]", limit)
	}
	if ms := WaitLimitMS(t); ms <= 0 {
		t.Fatalf("WaitLimitMS = %d, want > 0", ms)
	}
}

func TestManualDeadlineExpiresOnlyOnSignal(t *testing.T) {
	parent, cancel := context.WithCancel(context.Background())
	defer cancel()
	deadline := NewManualDeadline(parent)
	if deadline.Err() != nil {
		t.Fatalf("fresh Err = %v, want nil", deadline.Err())
	}
	select {
	case <-deadline.Done():
		t.Fatal("fresh Done closed")
	default:
	}
	deadline.Expire()
	deadline.Expire()
	select {
	case <-deadline.Done():
	default:
		t.Fatal("Done not closed after Expire")
	}
	if deadline.Err() != context.DeadlineExceeded {
		t.Fatalf("Err = %v, want DeadlineExceeded", deadline.Err())
	}
}

func TestTimeHelpers(t *testing.T) {
	at := MustRFC3339(t, "2026-09-25T08:50:00+09:00")
	if at.UTC().Format(time.RFC3339) != "2026-09-24T23:50:00Z" {
		t.Fatalf("MustRFC3339 = %v", at)
	}
	k := KST(2026, time.September, 25, 8, 50, 0)
	if k.Format(time.RFC3339) != "2026-09-25T08:50:00+09:00" || k.Location().String() != "KST" {
		t.Fatalf("KST = %v (%s)", k, k.Location())
	}
	summer := ET(t, 2026, time.July, 6, 10, 0, 0)
	if summer.Format(time.RFC3339) != "2026-07-06T10:00:00-04:00" {
		t.Fatalf("ET summer = %s", summer.Format(time.RFC3339))
	}
	winter := ET(nil, 2026, time.January, 6, 10, 0, 0)
	if winter.Format(time.RFC3339) != "2026-01-06T10:00:00-05:00" {
		t.Fatalf("ET winter = %s", winter.Format(time.RFC3339))
	}
}

func TestJSONAndFileHelpers(t *testing.T) {
	value := map[string]any{"ok": true, "n": 2}
	raw := MustJSONString(t, value)
	if raw != `{"n":2,"ok":true}` {
		t.Fatalf("MustJSONString = %s", raw)
	}
	decoded := DecodeJSON(t, MustJSON(t, value))
	if decoded["ok"] != true || decoded["n"] != float64(2) {
		t.Fatalf("DecodeJSON = %#v", decoded)
	}
	if got := ReadBody(t, strings.NewReader("payload")); got != "payload" {
		t.Fatalf("ReadBody = %q", got)
	}

	path := filepath.Join(t.TempDir(), "rules.json")
	if err := os.WriteFile(path, []byte("{\"state\":\"old\"}"), 0600); err != nil {
		t.Fatal(err)
	}
	before, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	stamp := time.Date(2026, 9, 25, 9, 0, 0, 0, time.UTC)
	next := []byte("{\"state\":\"new\"}")
	ReplaceFileContent(t, path, next, stamp)
	after, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != string(next) || !after.ModTime().Equal(stamp) {
		t.Fatalf("ReplaceFileContent content=%s mtime=%v", data, after.ModTime())
	}
	if os.SameFile(before, after) {
		t.Fatal("ReplaceFileContent kept the same inode")
	}
}

func TestRedisFixtureValidationAndWindow(t *testing.T) {
	addr, db, err := parseRedisFixtureURL("redis://:secret@127.0.0.1:6380/15?protocol=2")
	if err != nil || addr != "127.0.0.1:6380" || db != 15 {
		t.Fatalf("parseRedisFixtureURL = %q db=%d err=%v", addr, db, err)
	}
	if _, _, err := parseRedisFixtureURL("http://127.0.0.1:6380/15"); err == nil {
		t.Fatal("non-redis scheme accepted")
	}
	if _, _, err := parseRedisFixtureURL("redis://127.0.0.1:6380/notadb"); err == nil {
		t.Fatal("invalid db accepted")
	}
	start, end := FixtureExecutionWindow()
	if start != 1767225600 || end != 1798761600 {
		t.Fatalf("FixtureExecutionWindow = %d..%d", start, end)
	}
	t.Run("skip-without-url", func(t *testing.T) {
		t.Setenv("REDIS_TEST_URL", "")
		RedisURL(t)
		t.Fatal("RedisURL did not skip")
	})
}

func TestMeasurementFixture(t *testing.T) {
	catalog := MeasurementCatalog()
	if len(catalog) != MeasurementKRCount+MeasurementUSCount {
		t.Fatalf("catalog len = %d", len(catalog))
	}
	if catalog[0].Market != "kr" || catalog[0].Symbol != "000001" || catalog[0].OriginalMarket != "kospi" {
		t.Fatalf("first catalog entry = %+v", catalog[0])
	}
	if catalog[MeasurementKRCount].Market != "us" || catalog[len(catalog)-1].OriginalMarket != "us-nyse" {
		t.Fatalf("us catalog boundaries = %+v / %+v", catalog[MeasurementKRCount], catalog[len(catalog)-1])
	}
	if got := MeasurementAxes("kr"); len(got) != 3 || got[0] != "krx" {
		t.Fatalf("kr axes = %v", got)
	}
	if got := MeasurementAxes("us"); len(got) != 4 || got[3] != "after" {
		t.Fatalf("us axes = %v", got)
	}
	if MeasurementSessionLabel("krx") != "정규장" || MeasurementSessionLabel("other") != "애프터마켓" {
		t.Fatal("session labels changed")
	}
	if alpha := MeasurementAlphaSymbol(2, 0); len(alpha) != 2 {
		t.Fatalf("alpha symbol = %q", alpha)
	}
	if repeated := MeasurementRepeated("1"); repeated != "[1,1,1,1,1,1,1,1,1,1]" {
		t.Fatalf("repeated = %s", repeated)
	}
	symbol := MeasurementCatalogSymbol{Market: "us", OriginalMarket: "us-nyse", Symbol: "AAPL"}
	if MeasurementTradePayload(symbol, "regular")["tz"] != "America/New_York" {
		t.Fatal("US trade payload tz missing")
	}
	if MeasurementBookPayload(symbol, "regular")["tz"] != "America/New_York" {
		t.Fatal("US book payload tz missing")
	}
	kr := MeasurementCatalogSymbol{Market: "kr", OriginalMarket: "kospi", Symbol: "005930"}
	if MeasurementTradePayload(kr, "krx")["tz"] != "Asia/Seoul" || MeasurementBookPayload(kr, "krx")["krx_donsigubun"] != "1" {
		t.Fatal("KR payloads changed")
	}

	count := 0
	seen := make(map[string]struct{}, MeasurementExpectedTotalKeys)
	if err := ForEachMeasurementRecord(func(record MeasurementRecord, raw []byte) error {
		key := MeasurementKey(record)
		if _, exists := seen[key]; exists {
			t.Fatalf("duplicate key %q", key)
		}
		seen[key] = struct{}{}
		if count < 4 {
			var decoded MeasurementRecord
			if err := json.Unmarshal(raw, &decoded); err != nil {
				return err
			}
			if !reflect.DeepEqual(decoded, record) {
				return os.ErrInvalid
			}
		}
		count++
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	if count != MeasurementExpectedTotalKeys || len(seen) != MeasurementExpectedTotalKeys {
		t.Fatalf("records = %d unique=%d want %d", count, len(seen), MeasurementExpectedTotalKeys)
	}
	if stats := MeasurementStatsInt([]int{1, 2, 3, 4, 5}); stats.Count != 5 || stats.P50 != 3 || stats.P95 != 5 || stats.Max != 5 {
		t.Fatalf("MeasurementStatsInt = %+v", stats)
	}
	if stats := MeasurementStats64([]int64{10, 20, 30}); stats.Count != 3 || stats.P50 != 20 || stats.Max != 30 {
		t.Fatalf("MeasurementStats64 = %+v", stats)
	}
	LogMetric(t, "TESTKIT_METRIC", map[string]any{"ok": true})
}
