package marketdata

// LastKnownReader is a bounded, exact-key reader for the LS feed's local
// journal. It has no network client. Reload is atomic: a corrupt replacement
// cannot erase an already validated in-memory generation.

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const (
	LastKnownSchema       = "n14-last-known-quote-v1"
	lastKnownMaxKeys      = 200_000
	lastKnownMaxRecord    = 4 << 10
	lastKnownMaxDirectory = 1 << 30
)

type LastKnownRecord struct {
	SchemaVersion  string            `json:"schema_version"`
	AssetKind      string            `json:"asset_kind"`
	Market         string            `json:"market"`
	Symbol         string            `json:"symbol"`
	QuoteAxis      string            `json:"quote_axis"`
	RecordKind     string            `json:"record_kind"`
	OriginalMarket string            `json:"original_market"`
	PriceDate      string            `json:"price_date"`
	QuotedAt       *string           `json:"quoted_at"`
	ObservedAt     string            `json:"observed_at"`
	DurableAt      string            `json:"durable_at"`
	Payload        map[string]string `json:"payload"`
}

func (r LastKnownRecord) key() string {
	return strings.Join([]string{r.AssetKind, r.Market, r.Symbol, r.QuoteAxis, r.RecordKind}, "\x00")
}

type lastKnownFingerprint struct {
	checkpointSize, journalSize int64
	checkpointTime, journalTime time.Time
}

type LastKnownReader struct {
	root        string
	mu          sync.Mutex
	records     map[string]LastKnownRecord
	fingerprint lastKnownFingerprint
	loaded      bool
}

func NewLastKnownReader(root string) *LastKnownReader {
	return &LastKnownReader{root: filepath.Clean(strings.TrimSpace(root)), records: map[string]LastKnownRecord{}}
}

func (r *LastKnownReader) Read(assetKind, market, symbol, axis, recordKind string) (LastKnownRecord, bool, error) {
	if r == nil {
		return LastKnownRecord{}, false, errors.New("last-known reader unavailable")
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	reloadErr := r.reloadLocked()
	key := strings.Join([]string{strings.ToLower(assetKind), strings.ToLower(market), strings.ToUpper(symbol), strings.ToLower(axis), strings.ToLower(recordKind)}, "\x00")
	record, ok := r.records[key]
	return record, ok, reloadErr
}

func (r *LastKnownReader) reloadLocked() error {
	info, err := os.Lstat(r.root)
	if err != nil {
		return err
	}
	if !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return errors.New("last-known root is not a regular directory")
	}
	fingerprint, total, err := r.statLocked()
	if err != nil {
		return err
	}
	if total > lastKnownMaxDirectory {
		return errors.New("last-known directory cap exceeded")
	}
	if r.loaded && fingerprint == r.fingerprint {
		return nil
	}
	next := map[string]LastKnownRecord{}
	for _, name := range []string{"checkpoint.jsonl", "journal.jsonl"} {
		err := readLastKnownReaderFile(filepath.Join(r.root, name), func(record LastKnownRecord) error {
			if current, ok := next[record.key()]; !ok || lastKnownReaderRecordAfter(record, current) {
				next[record.key()] = record
			}
			if len(next) > lastKnownMaxKeys {
				return errors.New("last-known key cap exceeded")
			}
			return nil
		})
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			return fmt.Errorf("%s: %w", name, err)
		}
	}
	r.records, r.fingerprint, r.loaded = next, fingerprint, true
	return nil
}

func lastKnownReaderRecordAfter(candidate, current LastKnownRecord) bool {
	if candidate.QuotedAt != nil && current.QuotedAt != nil {
		candidateTime, candidateErr := time.Parse(time.RFC3339Nano, *candidate.QuotedAt)
		currentTime, currentErr := time.Parse(time.RFC3339Nano, *current.QuotedAt)
		if candidateErr == nil && currentErr == nil {
			return !candidateTime.Before(currentTime)
		}
	}
	if candidate.PriceDate != current.PriceDate {
		return candidate.PriceDate > current.PriceDate
	}
	if candidate.QuotedAt != nil && current.QuotedAt == nil {
		return true
	}
	if candidate.QuotedAt == nil && current.QuotedAt != nil {
		return false
	}
	return true
}

func (r *LastKnownReader) statLocked() (lastKnownFingerprint, int64, error) {
	var fp lastKnownFingerprint
	var total int64
	entries, err := os.ReadDir(r.root)
	if err != nil {
		return fp, 0, err
	}
	for _, entry := range entries {
		info, e := entry.Info()
		if e != nil {
			return fp, 0, e
		}
		if !info.Mode().IsRegular() {
			return fp, 0, errors.New("non-regular last-known entry")
		}
		total += info.Size()
		switch entry.Name() {
		case "checkpoint.jsonl":
			fp.checkpointSize, fp.checkpointTime = info.Size(), info.ModTime()
		case "journal.jsonl":
			fp.journalSize, fp.journalTime = info.Size(), info.ModTime()
		}
	}
	return fp, total, nil
}

func readLastKnownReaderFile(path string, accept func(LastKnownRecord) error) error {
	info, err := os.Lstat(path)
	if err != nil {
		return err
	}
	if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 {
		return errors.New("store file is not regular")
	}
	file, err := os.Open(path)
	if err != nil {
		return err
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, lastKnownMaxRecord), lastKnownMaxRecord)
	for scanner.Scan() {
		if len(scanner.Bytes()) == 0 || len(scanner.Bytes())+1 > lastKnownMaxRecord {
			return errors.New("invalid record size")
		}
		var record LastKnownRecord
		if json.Unmarshal(scanner.Bytes(), &record) != nil || !validLastKnownReaderRecord(record) {
			return errors.New("invalid record")
		}
		if err := accept(record); err != nil {
			return err
		}
	}
	return scanner.Err()
}

func validLastKnownReaderRecord(r LastKnownRecord) bool {
	if r.SchemaVersion != LastKnownSchema || r.AssetKind != "equity" || (r.Market != "kr" && r.Market != "us") || r.Symbol == "" || (r.RecordKind != "trade" && r.RecordKind != "orderbook") || r.Payload == nil {
		return false
	}
	if r.Market == "kr" && r.QuoteAxis != "krx" && r.QuoteAxis != "nxt" && r.QuoteAxis != "unified" {
		return false
	}
	if r.Market == "us" && r.QuoteAxis != "daytime" && r.QuoteAxis != "premarket" && r.QuoteAxis != "regular" && r.QuoteAxis != "after" {
		return false
	}
	if _, err := time.Parse(time.RFC3339Nano, r.ObservedAt); err != nil {
		return false
	}
	if _, err := time.Parse(time.RFC3339Nano, r.DurableAt); err != nil {
		return false
	}
	if _, err := time.Parse("2006-01-02", r.PriceDate); err != nil {
		return false
	}
	if r.QuotedAt != nil {
		if _, err := time.Parse(time.RFC3339Nano, *r.QuotedAt); err != nil {
			return false
		}
	}
	return r.Payload["shcode"] == r.Symbol && r.Payload["kind"] == r.RecordKind
}
