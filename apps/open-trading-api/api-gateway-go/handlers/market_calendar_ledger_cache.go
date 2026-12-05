package handlers

import (
	"os"
	"slices"
	"syscall"
	"time"
)

// A generation includes every file actually consulted by ledger replay. Missing
// files matter too: a newly published source can change an unverified result.
// Like the rule projection cache, SameFile catches atomic inode replacement.
type marketLedgerFile struct {
	info    os.FileInfo
	missing bool
}

type marketLedgerGeneration struct {
	files     map[string]marketLedgerFile
	ledger    marketCalendarLedger
	expiresAt time.Time
	index     map[[3]string]marketLedgerLookup
	// Readiness is judged from this validated generation's metadata. Health
	// probes must not re-read the import bundle or walk every ledger row.
	importReadiness *importReadinessSnapshot
}

type marketLedgerLookup struct {
	entry     marketCalendarLedgerEntry
	duplicate bool
}

func (g *marketLedgerGeneration) unchanged() bool {
	if !g.expiresAt.IsZero() && !time.Now().Before(g.expiresAt) {
		return false
	}
	for path, before := range g.files {
		after, err := os.Stat(path)
		if before.missing {
			if !os.IsNotExist(err) {
				return false
			}
			continue
		}
		if before.info == nil || err != nil || !os.SameFile(before.info, after) || before.info.Size() != after.Size() ||
			!before.info.ModTime().Equal(after.ModTime()) || before.info.Mode() != after.Mode() {
			return false
		}
		if !sameLedgerCTime(before.info, after) {
			return false
		}
	}
	return true
}

func sameLedgerCTime(before, after os.FileInfo) bool {
	beforeStat, beforeOK := before.Sys().(*syscall.Stat_t)
	afterStat, afterOK := after.Sys().(*syscall.Stat_t)
	return beforeOK && afterOK && beforeStat != nil && afterStat != nil &&
		beforeStat.Ctim.Sec == afterStat.Ctim.Sec && beforeStat.Ctim.Nsec == afterStat.Ctim.Nsec
}

// Called only while ledgerMu is held. All replay file reads pass through here,
// preserving the replay's original missing-file and I/O error handling.
func (s *MarketCalendarService) readLedgerReplayFile(path string) ([]byte, error) {
	if s.ledgerLoading != nil {
		if _, seen := s.ledgerLoading.files[path]; !seen {
			info, err := os.Stat(path)
			s.ledgerLoading.files[path] = marketLedgerFile{info: info, missing: os.IsNotExist(err)}
		}
	}
	return os.ReadFile(path)
}

func cloneMarketLedger(source marketCalendarLedger) marketCalendarLedger {
	copy := source
	copy.Entries = make([]marketCalendarLedgerEntry, len(source.Entries))
	for i, entry := range source.Entries {
		copy.Entries[i] = cloneMarketLedgerEntry(entry)
	}
	return copy
}

func cloneMarketLedgerEntry(entry marketCalendarLedgerEntry) marketCalendarLedgerEntry {
	if entry.Proof.Official != nil {
		p := *entry.Proof.Official
		p.Entry = oc(p.Entry)
		if p.Observed != nil {
			observed := cloneMarketLedgerEntry(*p.Observed)
			p.Observed = &observed
		}
		entry.Proof.Official = &p
	}
	entry.Proof.ProviderRecordRefs = slices.Clone(entry.Proof.ProviderRecordRefs)
	entry.Proof.RawResponseRefs = slices.Clone(entry.Proof.RawResponseRefs)
	entry.Proof.RequestHashes = slices.Clone(entry.Proof.RequestHashes)
	entry.Proof.ResponseHashes = slices.Clone(entry.Proof.ResponseHashes)
	entry.Proof.EndProofs = slices.Clone(entry.Proof.EndProofs)
	entry.Proof.SourceRefs = slices.Clone(entry.Proof.SourceRefs)
	entry.Proof.SourceRowHashes = slices.Clone(entry.Proof.SourceRowHashes)
	if entry.BoundaryOverrides != nil {
		b := *entry.BoundaryOverrides
		b.SuppressedWindows = slices.Clone(b.SuppressedWindows)
		b.Windows = slices.Clone(b.Windows)
		entry.BoundaryOverrides = &b
	}
	if entry.HolidayObservation != nil {
		h := *entry.HolidayObservation
		h.Coverage.ObservedYears = slices.Clone(h.Coverage.ObservedYears)
		h.Coverage.CoverageYears = slices.Clone(h.Coverage.CoverageYears)
		if h.RegularCloseLocal != nil {
			v := *h.RegularCloseLocal
			h.RegularCloseLocal = &v
		}
		if h.AfterCloseLocal != nil {
			v := *h.AfterCloseLocal
			h.AfterCloseLocal = &v
		}
		entry.HolidayObservation = &h
	}
	return entry
}
