package handlers

// N2 live session projection consumes the N1 evidence grade and the shared
// order/session declaration. Candle overrides replace active windows; omitted
// special-day premarket and unproved order-only gaps never regain normal hours.
// The confirmed-only candle reader is deliberately a separate N1 seam.
import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

type LiveCalendarReader interface {
	MarketLiveEntry(market, venue, date string) (marketCalendarLedgerEntry, error)
}
type SessionVenueProjection struct {
	State   string `json:"state"`
	Basis   string `json:"basis"`
	Phase   string `json:"phase"`
	ProofID string `json:"proof_id"`
	Reason  string `json:"reason,omitempty"`
}
type AuctionWindow struct {
	Phase string    `json:"phase"`
	Start time.Time `json:"start"`
	End   time.Time `json:"end"`
}

type MarketSessionProjection struct {
	AuctionWindows      map[string][]AuctionWindow        `json:"auction_windows,omitempty"`
	NextBoundary        map[string]time.Time              `json:"next_boundary,omitempty"`
	Market              string                            `json:"market"`
	MarketTradingDate   string                            `json:"market_trading_date"`
	ConfirmationScopeID string                            `json:"confirmation_scope_id"`
	CalendarState       string                            `json:"calendar_state"`
	Basis               string                            `json:"basis"`
	Venues              map[string]SessionVenueProjection `json:"venues"`
	Revision            string                            `json:"revision"`
}
type sessionDeclaration struct {
	Boundaries        map[string]int `json:"boundaries"`
	EffectiveSelector struct {
		Rules []struct {
			EffectiveFrom string `json:"effective_from"`
		} `json:"rules"`
		LegacyOverrides struct {
			Boundaries map[string]int `json:"boundaries"`
			KrxPhase   struct {
				Phase string `json:"phase"`
				Start string `json:"start_boundary"`
				End   string `json:"end_boundary"`
			} `json:"krx_phase"`
		} `json:"legacy_overrides"`
	} `json:"effective_selector"`
	Projections struct {
		Venues map[string][]struct {
			Phase string `json:"phase"`
			Start string `json:"start_boundary"`
			End   string `json:"end_boundary"`
		} `json:"venue_phase_windows"`
	} `json:"projections"`
}

func calendarProjectionDigest(value any) string {
	raw, err := json.Marshal(value)
	if err != nil {
		return ""
	}
	return calendarHash(raw)
}
func confirmationScopeAt(now time.Time, zone *time.Location, boundary int) string {
	n := now.In(zone)
	date := time.Date(n.Year(), n.Month(), n.Day(), 0, 0, 0, 0, zone)
	if n.Hour()*3600+n.Minute()*60+n.Second() < boundary {
		date = date.AddDate(0, 0, -1)
	}
	return date.Format("20060102")
}

func ProjectMarketSession(reader LiveCalendarReader, market string, now time.Time) MarketSessionProjection {
	p := MarketSessionProjection{Market: market, CalendarState: "Unknown", Basis: "unverified", Venues: map[string]SessionVenueProjection{}}
	zone := kstZone
	date := now.In(zone).Format("20060102")
	axes := []string{"krx", "nxt"}
	if market == "us" {
		zone = ussession.Location()
		date = strings.ReplaceAll(ussession.TradingDateAt(now), "-", "")
		axes = []string{"regular"}
	} else if market != "kr" {
		return p
	}
	p.MarketTradingDate = date
	contract, err := loadSlotContract()
	if err != nil || reader == nil {
		return p
	}
	var declaration sessionDeclaration
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), contract.Sources["kr"].File))
	if err != nil || json.Unmarshal(raw, &declaration) != nil || len(declaration.EffectiveSelector.Rules) != 1 {
		return p
	}
	effectiveDate := strings.ReplaceAll(declaration.EffectiveSelector.Rules[0].EffectiveFrom, "-", "")
	boundarySecond := func(name string) int {
		if date < effectiveDate {
			if value, ok := declaration.EffectiveSelector.LegacyOverrides.Boundaries[name]; ok {
				return value
			}
		}
		return declaration.Boundaries[name]
	}
	boundary := declaration.Boundaries["nxt_pre_open"]
	if market == "us" {
		for _, window := range ussession.Windows {
			if window.Code == ussession.Premarket {
				boundary = window.StartMin * 60
			}
		}
	}
	anyOpen, allClosed, projected := false, true, false
	scopeKnown := false
	for _, axis := range axes {
		v := SessionVenueProjection{State: "Unknown", Basis: "unverified", Phase: "unknown"}
		e, err := reader.MarketLiveEntry(market, axis, date)
		if err != nil {
			v.Reason = err.Error()
			allClosed = false
			p.Venues[axis] = v
			continue
		}
		if e.Market != market || e.Venue != axis || e.Date != date || e.Proof.ProofID == "" {
			v.Reason = "calendar_coordinate_or_proof_mismatch"
			allClosed = false
			p.Venues[axis] = v
			continue
		}
		// Native official replay has already established this exact NXT
		// continuous schedule. Use it locally; never persist a legacy proof cast.
		if officialAdmitted(e) && axis == "nxt" && strings.HasSuffix(e.State, "open") {
			var windows []boundaryWindow
			_ = json.Unmarshal(oj(e.Proof.Official.Entry["windows"]), &windows)
			e.BoundaryOverrides = &boundaryOverrides{Timezone: "Asia/Seoul", Windows: windows}
		}
		basis := "confirmed"
		if e.State == calendarRuleOpen || e.State == calendarRuleClosed {
			basis = "rule_projected"
		}
		if e.State != calendarConfirmedOpen && e.State != calendarConfirmedClosed && e.State != calendarRuleOpen && e.State != calendarRuleClosed || e.Basis != "" && e.Basis != basis || basis == "rule_projected" && e.Basis != basis {
			v.Reason = "calendar_unverified"
			allClosed = false
			p.Venues[axis] = v
			continue
		}
		v.Basis = basis
		v.ProofID = calendarProjectionDigest(e)
		v.State = "KnownClosed"
		v.Phase = "closed"
		if e.State == calendarConfirmedOpen || e.State == calendarRuleOpen {
			// A confirmed date without boundary history is insufficient for KRX/US
			// order phases. Verified rule projection explicitly authorizes normal
			// future KRX hours; NXT ordinary dates already have this N1 contract.
			if basis == "confirmed" && e.BoundaryOverrides == nil && !(market == "kr" && axis == "nxt") {
				v.State, v.Basis, v.Phase, v.Reason = "Unknown", "unverified", "unknown", "boundary_history_unverified"
				allClosed = false
				p.Venues[axis] = v
				continue
			}
			v.State = "KnownOpen"
			anyOpen = true
			allClosed = false
			n := now.In(zone)
			seconds := n.Hour()*3600 + n.Minute()*60 + n.Second()
			if e.BoundaryOverrides == nil {
				if market == "kr" {
					windows := declaration.Projections.Venues[axis]
					if axis == "krx" && date < effectiveDate {
						legacy := declaration.EffectiveSelector.LegacyOverrides.KrxPhase
						for i := range windows {
							if windows[i].Phase == "krx_aftermarket" {
								windows[i].Phase, windows[i].Start, windows[i].End = legacy.Phase, legacy.Start, legacy.End
							}
						}
					}
					for _, window := range windows {
						if boundarySecond(window.Start) <= seconds && seconds < boundarySecond(window.End) {
							v.Phase = window.Phase
							break
						}
					}
				} else {
					v.Phase = string(ussession.At(now).Code)
				}
				if axis == "nxt" || market == "us" {
					scopeKnown = true
				}
			} else {
				for _, window := range e.BoundaryOverrides.Windows {
					start, _ := boundaryClock(window.Start)
					end, _ := boundaryClock(window.End)
					if axis == "nxt" && window.WindowCode == "pre" || market == "us" && window.WindowCode == "premarket" {
						boundary = start
						scopeKnown = true
					}
					if start <= seconds && seconds < end {
						v.Phase = window.WindowCode
						if axis == "nxt" && window.WindowCode == "after_execution" {
							v.Phase = "after"
						}
						if strings.HasPrefix(window.WindowCode, "daytime_") {
							v.Phase = "daytime"
						}
					}
				}
				for _, code := range e.BoundaryOverrides.SuppressedWindows {
					if v.Phase == code {
						v.Phase = "closed"
					}
				}
			}
		}
		if market == "kr" && v.State != "Unknown" {
			if p.AuctionWindows == nil {
				p.AuctionWindows = map[string][]AuctionWindow{}
				p.NextBoundary = map[string]time.Time{}
			}
			windows := []AuctionWindow{}
			midnight, _ := time.ParseInLocation("20060102", date, kstZone)
			add := func(phase string, start, end int) {
				if phase != "opening_auction" && phase != "closing_auction" {
					return
				}
				if start >= end {
					return
				}
				w := AuctionWindow{phase, midnight.Add(time.Duration(start) * time.Second), midnight.Add(time.Duration(end) * time.Second)}
				windows = append(windows, w)
				for _, edge := range []time.Time{w.Start, w.End} {
					if edge.After(now) && (p.NextBoundary[axis].IsZero() || edge.Before(p.NextBoundary[axis])) {
						p.NextBoundary[axis] = edge
					}
				}
			}
			if v.State == "KnownOpen" {
				if e.BoundaryOverrides == nil {
					for _, w := range declaration.Projections.Venues[axis] {
						add(w.Phase, boundarySecond(w.Start), boundarySecond(w.End))
					}
				} else {
					for _, w := range e.BoundaryOverrides.Windows {
						suppressed := false
						for _, phase := range e.BoundaryOverrides.SuppressedWindows {
							if phase == w.WindowCode {
								suppressed = true
							}
						}
						start, e1 := boundaryClock(w.Start)
						end, e2 := boundaryClock(w.End)
						if !suppressed && e1 == nil && e2 == nil {
							add(w.WindowCode, start, end)
						}
					}
				}
			}
			p.AuctionWindows[axis] = windows
			// UYS uses the same authoritative KRX auction windows; values are never copied across venues.
			if axis == "krx" {
				p.AuctionWindows["unified"] = windows
				if edge, ok := p.NextBoundary[axis]; ok {
					p.NextBoundary["unified"] = edge
				}
			}
		}
		if v.Basis == "rule_projected" {
			projected = true
		}
		p.Venues[axis] = v
	}
	if anyOpen {
		p.CalendarState = "KnownOpen"
	} else if allClosed {
		p.CalendarState = "KnownClosed"
	}
	if p.CalendarState != "Unknown" {
		p.Basis = "confirmed"
		if projected {
			p.Basis = "rule_projected"
		}
	}
	if anyOpen && scopeKnown {
		p.ConfirmationScopeID = market + ":" + confirmationScopeAt(now, zone, boundary)
	}
	// An unverified date never grants a venue. Its clock window may still
	// invalidate a pending confirmation at the shared US routing boundary.
	clockWindow := ""
	if market == "us" {
		clockWindow = string(ussession.At(now).Code)
	}
	p.Revision = calendarProjectionDigest([]any{contract.hash, p, clockWindow})
	return p
}
