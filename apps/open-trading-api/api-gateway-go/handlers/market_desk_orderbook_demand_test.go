package handlers

import (
	"encoding/json"
	"os"
	"testing"
	"time"
)

func readDeskDemand(t *testing.T, d *Deps) deskOrderbookDemandFile {
	t.Helper()
	raw, err := os.ReadFile(realtimeDeskDemandPath(d))
	if err != nil {
		t.Fatal(err)
	}
	var file deskOrderbookDemandFile
	if err := json.Unmarshal(raw, &file); err != nil {
		t.Fatal(err)
	}
	return file
}

func TestDeskOrderbookDemandRecordsOpenSymbolsAndExpires(t *testing.T) {
	deskOrderbookDemand.mu.Lock()
	deskOrderbookDemand.until = map[string]time.Time{"us:OLD": time.Now().Add(-time.Second)}
	deskOrderbookDemand.mu.Unlock()
	d := &Deps{DataRoot: t.TempDir()}
	noteDeskOrderbookDemand(d, []string{"005930", "AAPL", "???"})
	file := readDeskDemand(t, d)
	if file.SchemaVersion != 1 || len(file.Symbols) != 2 || file.Symbols["kr:005930"] == "" || file.Symbols["us:AAPL"] == "" {
		t.Fatalf("file=%+v", file)
	}
	info, _ := os.Stat(realtimeDeskDemandPath(d))
	// A repeat within half the TTL does not rewrite the file.
	time.Sleep(10 * time.Millisecond)
	noteDeskOrderbookDemand(d, []string{"005930"})
	if again, _ := os.Stat(realtimeDeskDemandPath(d)); !again.ModTime().Equal(info.ModTime()) {
		t.Fatal("a fresh entry must not rewrite the demand file")
	}
	expires, err := time.Parse(time.RFC3339, file.Symbols["kr:005930"])
	if err != nil || time.Until(expires) > deskOrderbookDemandTTL || time.Until(expires) < deskOrderbookDemandTTL-5*time.Second {
		t.Fatalf("expiry=%v err=%v", expires, err)
	}
}
