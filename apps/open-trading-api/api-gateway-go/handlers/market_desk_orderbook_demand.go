package handlers

// F1 D3 — which symbols a desk has an orderbook open for.
//
// LS sessions subscribe the orderbook of every symbol, but a KIS session keeps
// its orderbook slots for live bots and holds one reserved slot per session
// (40 − 39). The feed spends that slot on the desk's open symbol. The gateway
// is the only place that sees desk orderbook requests, so it records them in a
// short-lived file the feed polls. An entry expires unless the desk keeps
// asking; the file is rewritten only when an entry is new or near expiry.

import (
	"os"
	"path/filepath"
	"regexp"
	"sync"
	"time"
)

const deskOrderbookDemandTTL = 90 * time.Second

var deskTickerPattern = regexp.MustCompile(`^[A-Z][A-Z0-9.\-]{0,11}$`)

type deskOrderbookDemandFile struct {
	SchemaVersion int               `json:"schema_version"`
	Symbols       map[string]string `json:"symbols"` // kr:CODE|us:TICKER -> expires_at (RFC3339)
}

var deskOrderbookDemand = struct {
	mu    sync.Mutex
	until map[string]time.Time
}{until: map[string]time.Time{}}

func realtimeDeskDemandPath(d *Deps) string {
	return filepath.Join(defaultDataRootValue(d.DataRoot), "shared", "market-feed", "desk-orderbook-demand.json")
}

// deskSymbolID maps a normalized realtime code to the feed's symbol identity.
func deskSymbolID(code string) string {
	switch {
	case realtimeSymbolIDPattern.MatchString("kr:" + code):
		return "kr:" + code
	case deskTickerPattern.MatchString(code):
		return "us:" + code
	}
	return ""
}

// noteDeskOrderbookDemand records codes as open on a desk. Failures to write are
// ignored: the file only lends a KIS orderbook slot, it never gates a response.
func noteDeskOrderbookDemand(d *Deps, codes []string) {
	if d == nil {
		return
	}
	now := time.Now()
	deskOrderbookDemand.mu.Lock()
	changed := false
	for id, until := range deskOrderbookDemand.until {
		if !until.After(now) {
			delete(deskOrderbookDemand.until, id)
			changed = true
		}
	}
	for _, code := range codes {
		id := deskSymbolID(code)
		if id == "" {
			continue
		}
		if deskOrderbookDemand.until[id].Sub(now) < deskOrderbookDemandTTL/2 {
			deskOrderbookDemand.until[id] = now.Add(deskOrderbookDemandTTL)
			changed = true
		}
	}
	if !changed {
		deskOrderbookDemand.mu.Unlock()
		return
	}
	file := deskOrderbookDemandFile{SchemaVersion: 1, Symbols: map[string]string{}}
	for id, until := range deskOrderbookDemand.until {
		file.Symbols[id] = until.UTC().Format(time.RFC3339)
	}
	// Written under the lock so an older snapshot never lands after a newer one.
	defer deskOrderbookDemand.mu.Unlock()
	path := realtimeDeskDemandPath(d)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return
	}
	_ = writeJSONAtomically(path, file)
}
