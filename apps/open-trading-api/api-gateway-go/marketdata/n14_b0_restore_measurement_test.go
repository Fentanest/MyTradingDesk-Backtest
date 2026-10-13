// N14-B0 is a measurement-only reader harness for the proposed last-known
// quote store.
//
// Conclusion: restore cost and simultaneous checkpoint/journal/tmp disk use
// must be measured from the same full-catalog candidate used by the feed-side
// writer harness. Restore runs in fresh child processes so MaxRSS is not
// polluted by fixture generation in the parent test process.
//
// Rejected: restoring through Redis or feeding restored snapshots back through
// the live tick path. Both would measure a different contract and could mutate
// product state; this harness uses only files below testing.TempDir and local
// child processes.
package marketdata

import (
	"bufio"
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"syscall"
	"testing"
	"time"
)

const (
	n14B0RestoreEnv          = "N14_B0_RESTORE_CHECKPOINT"
	n14B0RestoreResultPrefix = "N14B0_RESTORE_RESULT "
	n14B0RestoreSeed         = 20260908
	n14B0RestoreKRCount      = 4306
	n14B0RestoreUSCount      = 12228
	n14B0RestoreExpectedKeys = (n14B0RestoreKRCount*3 + n14B0RestoreUSCount*4) * 2
	n14B0RestoreRepetitions  = 5
)

var n14B0RestoreUSSymbolLengths = []struct {
	width int
	count int
}{
	{width: 1, count: 21},
	{width: 2, count: 278},
	{width: 3, count: 2775},
	{width: 4, count: 8634},
	{width: 5, count: 520},
}

type n14B0RestoreCatalogSymbol struct {
	market         string
	originalMarket string
	symbol         string
}

type n14B0RestoreRecord struct {
	SchemaVersion  string            `json:"schema_version"`
	AssetKind      string            `json:"asset_kind"`
	Market         string            `json:"market"`
	Symbol         string            `json:"symbol"`
	QuoteAxis      string            `json:"quote_axis"`
	RecordKind     string            `json:"record_kind"`
	OriginalMarket string            `json:"original_market"`
	ObservedAt     string            `json:"observed_at"`
	DurableAt      string            `json:"durable_at"`
	Payload        map[string]string `json:"payload"`
}

type n14B0RestoreChildResult struct {
	Records      int    `json:"records"`
	ElapsedUS    int64  `json:"elapsed_us"`
	DigestSHA256 string `json:"digest_sha256"`
}

type n14B0RestoreIntStats struct {
	Count int   `json:"count"`
	P50   int64 `json:"p50"`
	P95   int64 `json:"p95"`
	Max   int64 `json:"max"`
}

func TestMain(m *testing.M) {
	if checkpoint := strings.TrimSpace(os.Getenv(n14B0RestoreEnv)); checkpoint != "" {
		if err := n14B0RunRestoreChild(checkpoint); err != nil {
			_, _ = fmt.Fprintf(os.Stderr, "n14-b0 restore child: %v\n", err)
			os.Exit(2)
		}
		os.Exit(0)
	}
	os.Exit(m.Run())
}

func n14B0RestoreKey(r n14B0RestoreRecord) string {
	return strings.Join([]string{r.AssetKind, r.Market, r.Symbol, r.QuoteAxis, r.RecordKind}, "\x00")
}

func n14B0RestoreAlphaSymbol(width, ordinal int) string {
	capacity := 1
	for range width {
		capacity *= 26
	}
	n := (n14B0RestoreSeed + ordinal) % capacity
	out := make([]byte, width)
	for i := width - 1; i >= 0; i-- {
		out[i] = byte('A' + n%26)
		n /= 26
	}
	return string(out)
}

func n14B0RestoreCatalog() []n14B0RestoreCatalogSymbol {
	out := make([]n14B0RestoreCatalogSymbol, 0, n14B0RestoreKRCount+n14B0RestoreUSCount)
	for i := 1; i <= n14B0RestoreKRCount; i++ {
		originalMarket := "kospi"
		if i > 2483 {
			originalMarket = "kosdaq"
		}
		out = append(out, n14B0RestoreCatalogSymbol{
			market:         "kr",
			originalMarket: originalMarket,
			symbol:         fmt.Sprintf("%06d", i),
		})
	}

	usOrdinal := 0
	for _, bucket := range n14B0RestoreUSSymbolLengths {
		for i := 0; i < bucket.count; i++ {
			originalMarket := "us-amex"
			switch {
			case usOrdinal < 4580:
				originalMarket = "us-amex"
			case usOrdinal < 4580+5234:
				originalMarket = "us-nasdaq"
			default:
				originalMarket = "us-nyse"
			}
			out = append(out, n14B0RestoreCatalogSymbol{
				market:         "us",
				originalMarket: originalMarket,
				symbol:         n14B0RestoreAlphaSymbol(bucket.width, i),
			})
			usOrdinal++
		}
	}
	return out
}

func n14B0RestoreAxes(market string) []string {
	if market == "kr" {
		return []string{"krx", "nxt", "unified"}
	}
	return []string{"daytime", "premarket", "regular", "after"}
}

func n14B0RestoreSessionLabel(axis string) string {
	switch axis {
	case "krx", "regular":
		return "정규장"
	case "nxt":
		return "NXT"
	case "unified":
		return "통합"
	case "daytime":
		return "주간거래"
	case "premarket":
		return "프리마켓"
	default:
		return "애프터마켓"
	}
}

func n14B0RestoreTradePayload(s n14B0RestoreCatalogSymbol, axis string) map[string]string {
	payload := map[string]string{
		"shcode":           s.symbol,
		"market":           s.originalMarket,
		"feed_mode":        axis,
		"kind":             "trade",
		"session":          n14B0RestoreSessionLabel(axis),
		"session_code":     axis,
		"date":             "20260908",
		"recv_ts":          "1788796799999",
		"price":            "99999999.999999",
		"sign":             "5",
		"change":           "-99999999.999999",
		"change_pct":       "-999.99",
		"trade_volume":     "9999999999",
		"acc_volume":       "999999999999999",
		"open":             "99999999.999999",
		"high":             "99999999.999999",
		"low":              "99999999.999999",
		"trade_time":       "235959",
		"last_trade_venue": "NXT",
	}
	if s.market == "us" {
		payload["tz"] = "America/New_York"
		payload["kor_date"] = "20260909"
		payload["kor_time"] = "125959"
		delete(payload, "last_trade_venue")
	} else {
		payload["tz"] = "Asia/Seoul"
		payload["open_time"] = "080000"
		payload["turnover"] = "999999999999000000"
		payload["strength"] = "999999.99"
	}
	return payload
}

func n14B0RestoreRepeated(value string) string {
	values := make([]string, 10)
	for i := range values {
		values[i] = value
	}
	return "[" + strings.Join(values, ",") + "]"
}

func n14B0RestoreBookPayload(s n14B0RestoreCatalogSymbol, axis string) map[string]string {
	price := "9999999"
	volume := "999999999"
	total := "999999999"
	if s.market == "us" {
		price = "99999999.999999"
		volume = "9999999999"
		total = "9999999999"
	}
	askPrices := n14B0RestoreRepeated(price)
	bidPrices := n14B0RestoreRepeated(price)
	askVolumes := n14B0RestoreRepeated(volume)
	bidVolumes := n14B0RestoreRepeated(volume)
	payload := map[string]string{
		"shcode":           s.symbol,
		"market":           s.originalMarket,
		"feed_mode":        axis,
		"kind":             "orderbook",
		"ask_prices":       askPrices,
		"bid_prices":       bidPrices,
		"ask_volumes":      askVolumes,
		"bid_volumes":      bidVolumes,
		"total_ask_volume": total,
		"total_bid_volume": total,
		"hotime":           "235959",
		"date":             "20260908",
		"recv_ts":          "1788796799999",
		"axis":             axis,
		"axes":             axis,
	}
	if s.market == "us" {
		payload["tz"] = "America/New_York"
		payload["kor_time"] = "125959"
	} else {
		payload["tz"] = "Asia/Seoul"
		payload[axis+"_ask_volumes"] = askVolumes
		payload[axis+"_bid_volumes"] = bidVolumes
		payload[axis+"_total_ask_volume"] = total
		payload[axis+"_total_bid_volume"] = total
		payload[axis+"_donsigubun"] = "1"
	}
	return payload
}

func n14B0RestoreForEachRecord(fn func(n14B0RestoreRecord, []byte) error) error {
	for _, symbol := range n14B0RestoreCatalog() {
		for _, axis := range n14B0RestoreAxes(symbol.market) {
			for _, kind := range []string{"trade", "orderbook"} {
				payload := n14B0RestoreTradePayload(symbol, axis)
				if kind == "orderbook" {
					payload = n14B0RestoreBookPayload(symbol, axis)
				}
				record := n14B0RestoreRecord{
					SchemaVersion:  "n14-last-known-quote-candidate-v1",
					AssetKind:      "equity",
					Market:         symbol.market,
					Symbol:         symbol.symbol,
					QuoteAxis:      axis,
					RecordKind:     kind,
					OriginalMarket: symbol.originalMarket,
					ObservedAt:     "2026-09-08T23:59:59.999999999Z",
					DurableAt:      "2026-09-09T00:00:00.999999999Z",
					Payload:        payload,
				}
				raw, err := json.Marshal(record)
				if err != nil {
					return err
				}
				if err := fn(record, raw); err != nil {
					return err
				}
			}
		}
	}
	return nil
}

func n14B0WriteCheckpoint(path string) (int64, string, error) {
	file, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
	if err != nil {
		return 0, "", err
	}
	buffered := bufio.NewWriterSize(file, 1<<20)
	digest := sha256.New()
	count := 0
	writeErr := n14B0RestoreForEachRecord(func(_ n14B0RestoreRecord, raw []byte) error {
		if _, err := buffered.Write(raw); err != nil {
			return err
		}
		if err := buffered.WriteByte('\n'); err != nil {
			return err
		}
		_, _ = digest.Write(raw)
		_, _ = digest.Write([]byte{'\n'})
		count++
		return nil
	})
	if writeErr == nil {
		writeErr = buffered.Flush()
	}
	if writeErr == nil {
		writeErr = file.Sync()
	}
	closeErr := file.Close()
	if writeErr != nil {
		return 0, "", writeErr
	}
	if closeErr != nil {
		return 0, "", closeErr
	}
	if count != n14B0RestoreExpectedKeys {
		return 0, "", fmt.Errorf("checkpoint records = %d, want %d", count, n14B0RestoreExpectedKeys)
	}
	info, err := os.Stat(path)
	if err != nil {
		return 0, "", err
	}
	return info.Size(), hex.EncodeToString(digest.Sum(nil)), nil
}

func n14B0CopyAndSync(source, destination string) (int64, error) {
	in, err := os.Open(source)
	if err != nil {
		return 0, err
	}
	defer in.Close()
	out, err := os.OpenFile(destination, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
	if err != nil {
		return 0, err
	}
	written, copyErr := io.Copy(out, in)
	if copyErr == nil {
		copyErr = out.Sync()
	}
	closeErr := out.Close()
	if copyErr != nil {
		return 0, copyErr
	}
	if closeErr != nil {
		return 0, closeErr
	}
	return written, nil
}

func n14B0AllocatedBytes(path string) (int64, error) {
	var stat syscall.Stat_t
	if err := syscall.Stat(path, &stat); err != nil {
		return 0, err
	}
	return stat.Blocks * 512, nil
}

func n14B0RunRestoreChild(checkpoint string) error {
	startedAt := time.Now()
	file, err := os.Open(checkpoint)
	if err != nil {
		return err
	}
	defer file.Close()

	restored := make(map[string]n14B0RestoreRecord, n14B0RestoreExpectedKeys)
	digest := sha256.New()
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 64<<10), 2<<20)
	for scanner.Scan() {
		raw := scanner.Bytes()
		var record n14B0RestoreRecord
		if err := json.Unmarshal(raw, &record); err != nil {
			return err
		}
		key := n14B0RestoreKey(record)
		if key == "" {
			return fmt.Errorf("empty restore key")
		}
		if _, exists := restored[key]; exists {
			return fmt.Errorf("duplicate restore key %q", key)
		}
		restored[key] = record
		_, _ = digest.Write(raw)
		_, _ = digest.Write([]byte{'\n'})
	}
	if err := scanner.Err(); err != nil {
		return err
	}
	if len(restored) != n14B0RestoreExpectedKeys {
		return fmt.Errorf("restored records = %d, want %d", len(restored), n14B0RestoreExpectedKeys)
	}
	result := n14B0RestoreChildResult{
		Records:      len(restored),
		ElapsedUS:    time.Since(startedAt).Microseconds(),
		DigestSHA256: hex.EncodeToString(digest.Sum(nil)),
	}
	raw, err := json.Marshal(result)
	if err != nil {
		return err
	}
	_, err = fmt.Printf("%s%s\n", n14B0RestoreResultPrefix, raw)
	return err
}

func n14B0ParseRestoreOutput(output []byte) (n14B0RestoreChildResult, error) {
	for _, line := range bytes.Split(output, []byte{'\n'}) {
		if !bytes.HasPrefix(line, []byte(n14B0RestoreResultPrefix)) {
			continue
		}
		var result n14B0RestoreChildResult
		if err := json.Unmarshal(bytes.TrimPrefix(line, []byte(n14B0RestoreResultPrefix)), &result); err != nil {
			return n14B0RestoreChildResult{}, err
		}
		return result, nil
	}
	return n14B0RestoreChildResult{}, fmt.Errorf("restore result missing from %q", output)
}

func n14B0RestoreStats(values []int64) n14B0RestoreIntStats {
	sort.Slice(values, func(i, j int) bool { return values[i] < values[j] })
	percentile := func(p int) int64 {
		index := (len(values)*p + 99) / 100
		if index < 1 {
			index = 1
		}
		return values[index-1]
	}
	return n14B0RestoreIntStats{
		Count: len(values),
		P50:   percentile(50),
		P95:   percentile(95),
		Max:   values[len(values)-1],
	}
}

func TestN14B0ConcurrentDiskAndRestore(t *testing.T) {
	root := t.TempDir()
	checkpoint := filepath.Join(root, "checkpoint.jsonl")
	journal := filepath.Join(root, "journal.jsonl")
	temporary := filepath.Join(root, "checkpoint.tmp")

	checkpointBytes, fixtureDigest, err := n14B0WriteCheckpoint(checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	journalBytes, err := n14B0CopyAndSync(checkpoint, journal)
	if err != nil {
		t.Fatal(err)
	}
	temporaryBytes, err := n14B0CopyAndSync(checkpoint, temporary)
	if err != nil {
		t.Fatal(err)
	}
	checkpointAllocated, err := n14B0AllocatedBytes(checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	journalAllocated, err := n14B0AllocatedBytes(journal)
	if err != nil {
		t.Fatal(err)
	}
	temporaryAllocated, err := n14B0AllocatedBytes(temporary)
	if err != nil {
		t.Fatal(err)
	}

	restoreTimes := make([]int64, 0, n14B0RestoreRepetitions)
	maxRSSBytes := make([]int64, 0, n14B0RestoreRepetitions)
	for i := 0; i < n14B0RestoreRepetitions; i++ {
		cmd := exec.Command(os.Args[0], "-test.run=^$")
		cmd.Env = append(os.Environ(), n14B0RestoreEnv+"="+checkpoint, "GOMAXPROCS=1")
		output, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("restore repetition %d: %v\n%s", i+1, err, output)
		}
		result, err := n14B0ParseRestoreOutput(output)
		if err != nil {
			t.Fatal(err)
		}
		if result.Records != n14B0RestoreExpectedKeys || result.DigestSHA256 != fixtureDigest {
			t.Fatalf("restore repetition %d mismatch: %+v digest want %s", i+1, result, fixtureDigest)
		}
		usage, ok := cmd.ProcessState.SysUsage().(*syscall.Rusage)
		if !ok {
			t.Fatalf("restore repetition %d: Rusage unavailable", i+1)
		}
		restoreTimes = append(restoreTimes, result.ElapsedUS)
		// Linux ru_maxrss is KiB. The completion report records this host/OS
		// condition so the unit conversion is not silently reused elsewhere.
		maxRSSBytes = append(maxRSSBytes, usage.Maxrss*1024)
	}

	metric := map[string]any{
		"schema":      "n14-b0-measurement-v1",
		"measurement": "concurrent_disk_restore",
		"fixture": map[string]any{
			"seed":                    n14B0RestoreSeed,
			"expanded_records_sha256": fixtureDigest,
			"records":                 n14B0RestoreExpectedKeys,
			"candidate_format":        "uncompressed-jsonl",
			"external_or_redis_calls": 0,
		},
		"simultaneous_disk_bytes": map[string]any{
			"logical": map[string]any{
				"checkpoint": checkpointBytes,
				"journal":    journalBytes,
				"tmp":        temporaryBytes,
				"total":      checkpointBytes + journalBytes + temporaryBytes,
			},
			"allocated": map[string]any{
				"checkpoint": checkpointAllocated,
				"journal":    journalAllocated,
				"tmp":        temporaryAllocated,
				"total":      checkpointAllocated + journalAllocated + temporaryAllocated,
				"unit_basis": "st_blocks*512",
			},
		},
		"restore": map[string]any{
			"repetitions":               n14B0RestoreRepetitions,
			"elapsed_us_samples":        restoreTimes,
			"elapsed_us":                n14B0RestoreStats(restoreTimes),
			"process_max_rss_b_samples": maxRSSBytes,
			"process_max_rss_b":         n14B0RestoreStats(maxRSSBytes),
		},
	}
	raw, err := json.Marshal(metric)
	if err != nil {
		t.Fatal(err)
	}
	t.Logf("N14B0_METRIC %s", raw)
}
