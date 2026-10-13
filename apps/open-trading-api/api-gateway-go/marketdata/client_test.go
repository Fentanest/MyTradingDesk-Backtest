package marketdata

import "testing"

func TestParseSnapshotExtractsFields(t *testing.T) {
	h := map[string]string{
		"market":     "kospi",
		"feed_mode":  "unified",
		"price":      "70100",
		"change_pct": "1.23",
		"acc_volume": "1234567",
		"open":       "69000",
		"session":    "본장",
		"recv_ts":    "1700000000000",
	}
	q := ParseSnapshot("005930", h)
	if !q.Present {
		t.Fatal("expected Present")
	}
	if q.Code != "005930" || q.Market != "kospi" {
		t.Fatalf("code/market wrong: %+v", q)
	}
	if q.FeedMode != "unified" {
		t.Fatalf("feed_mode wrong: %q", q.FeedMode)
	}
	if q.Price != 70100 || q.ChangePct != 1.23 || q.AccVolume != 1234567 || q.Open != 69000 {
		t.Fatalf("numeric parse wrong: %+v", q)
	}
	if q.Session != "본장" {
		t.Fatalf("session wrong: %q", q.Session)
	}
	if q.RecvTs != 1700000000000 {
		t.Fatalf("recv_ts wrong: %d", q.RecvTs)
	}
}

func TestParseSnapshotMissingIsNotPresent(t *testing.T) {
	q := ParseSnapshot("000660", map[string]string{})
	if q.Present {
		t.Fatal("empty hash should not be Present")
	}
	if q.Price != 0 {
		t.Fatalf("missing price should be 0, got %v", q.Price)
	}
}

func TestParseSnapshotToleratesGarbage(t *testing.T) {
	q := ParseSnapshot("005930", map[string]string{"price": "", "change_pct": "abc", "open": " 100 "})
	if q.Price != 0 || q.ChangePct != 0 {
		t.Fatalf("garbage numerics should be 0: %+v", q)
	}
	if q.Open != 100 {
		t.Fatalf("whitespace-padded number should parse: %v", q.Open)
	}
}

func TestNewEmptyURLReturnsNil(t *testing.T) {
	c, err := New("")
	if err != nil || c != nil {
		t.Fatalf("empty url should yield nil client, got c=%v err=%v", c, err)
	}
}

func TestParseVI(t *testing.T) {
	active := parseVI("005930", map[string]string{
		"market": "kospi", "active": "true", "vi_kind": "정적",
		"vi_gubun": "1", "trg_price": "70000", "static_ref": "63636", "vi_time": "091530",
	})
	if !active.Active || active.Kind != "정적" || active.TrgPrice != "70000" {
		t.Fatalf("active VI parse wrong: %+v", active)
	}
	released := parseVI("000660", map[string]string{"active": "false", "vi_gubun": "0"})
	if released.Active {
		t.Fatalf("released VI should be inactive: %+v", released)
	}
	empty := parseVI("035720", map[string]string{})
	if empty.Active {
		t.Fatalf("empty VI hash should be inactive: %+v", empty)
	}
}
