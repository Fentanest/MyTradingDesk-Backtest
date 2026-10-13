package handlers

// N14-A KIS holiday-calendar pagination insurance.
//
// The official sample proves how continuation cursors are wired, but the
// repository does not yet contain an original terminal response.  Therefore
// this bounded, crash-resumable campaign is compiled and fixture-tested while
// production activation remains false.  Treating every non-M/F header as a
// terminal value, resetting a same-day budget on revision changes, and hiding
// a physical retry inside the KIS client were rejected.
// N14-A repair: authentication precedes the durable before-send hook. Charging
// OAuth to SentCount or changing continuation identity on retry was rejected.

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

const (
	kisCalendarCampaignRevision = "n14a-kis-calendar-campaign-v1"
	kisCampaignMaxSends         = 10
	kisCampaignMaxRows          = 1000
	kisCampaignWall             = 180 * time.Second
	kisCampaignRequestTimeout   = 15 * time.Second
	kisCampaignMinimumSpacing   = time.Second
)

// Production stays on the legacy one-page collector until a preserved raw
// response establishes the exact terminal header/cursor policy.
func reviewedKISCalendarTerminalPolicy() kisCalendarTerminalPolicy { return nil }

type kisCalendarTerminalPolicy func(trCont, cursorFK, cursorNK string) bool

type kisCalendarCampaignSender func(
	context.Context, map[string]string, map[string]string, func() error,
) ([]byte, http.Header, error)

type kisCalendarCampaignClaim struct {
	SchemaVersion      int               `json:"schema_version"`
	Provider           string            `json:"provider"`
	Date               string            `json:"date"`
	CampaignRevision   string            `json:"campaign_revision"`
	RevisionHistory    []string          `json:"revision_history"`
	StartedAt          string            `json:"started_at"`
	SentCount          int               `json:"sent_count"`
	AppliedSendCount   int               `json:"applied_send_count"`
	RowsTotal          int               `json:"rows_total"`
	CursorFK           string            `json:"cursor_fk"`
	CursorNK           string            `json:"cursor_nk"`
	NextTRCont         string            `json:"next_tr_cont"`
	LastSentAt         string            `json:"last_sent_at,omitempty"`
	PageAttempts       map[string]int    `json:"page_attempts"`
	SeenCursors        map[string]bool   `json:"seen_cursors"`
	Days               map[string]string `json:"days"`
	PageRequestHashes  []string          `json:"page_request_hashes"`
	PageResponseHashes []string          `json:"page_response_hashes"`
	PageRawRefs        []string          `json:"page_raw_response_refs"`
	Completed          bool              `json:"completed"`
	Stopped            bool              `json:"stopped"`
	EndProof           string            `json:"end_proof,omitempty"`
	ErrorClass         string            `json:"error_class,omitempty"`
	Error              string            `json:"error,omitempty"`
}

type kisCalendarCampaignPage struct {
	SchemaVersion  int                   `json:"schema_version"`
	Date           string                `json:"date"`
	SendNumber     int                   `json:"send_number"`
	CursorFK       string                `json:"cursor_fk"`
	CursorNK       string                `json:"cursor_nk"`
	RequestHash    string                `json:"request_hash"`
	ResponseHash   string                `json:"response_hash,omitempty"`
	RawResponseRef string                `json:"raw_response_ref,omitempty"`
	HTTPStatus     int                   `json:"http_status"`
	TRCont         string                `json:"tr_cont"`
	TRContKey      string                `json:"tr_cont_key"`
	NextCursorFK   string                `json:"next_cursor_fk"`
	NextCursorNK   string                `json:"next_cursor_nk"`
	Days           []calendarDayEvidence `json:"days,omitempty"`
	SchemaOK       bool                  `json:"schema_ok"`
	ErrorClass     string                `json:"error_class,omitempty"`
	Error          string                `json:"error,omitempty"`
}

func (s *MarketCalendarService) collectKRCampaign(
	ctx context.Context,
	now time.Time,
	terminal kisCalendarTerminalPolicy,
) error {
	if terminal == nil {
		return fmt.Errorf("KIS calendar pagination terminal evidence is unavailable")
	}
	if s.deps == nil || s.deps.KIS == nil || s.deps.Auth == nil || s.deps.Auth.Config() == nil {
		return s.runKRCampaign(ctx, now, terminal, func(context.Context, map[string]string, map[string]string, func() error) ([]byte, http.Header, error) {
			return nil, nil, &kis.CalendarCallError{Stage: kis.CalendarStageAuth, Err: fmt.Errorf("calendar authentication configuration unavailable")}
		})
	}
	sender := func(callCtx context.Context, query, headers map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
		return s.deps.KIS.CallCalendarOnceBeforeSend(
			auth.WithKISOrigin(callCtx, "calendar"), "market-calendar", "prod", http.MethodGet,
			krCalendarPath, krCalendarTR, query, headers, beforeSend,
		)
	}
	return s.runKRCampaign(ctx, now, terminal, sender)
}

func (s *MarketCalendarService) runKRCampaign(
	ctx context.Context,
	now time.Time,
	terminal kisCalendarTerminalPolicy,
	sender kisCalendarCampaignSender,
) error {
	if terminal == nil || sender == nil {
		return fmt.Errorf("KIS calendar campaign policy/sender is unavailable")
	}
	date := now.In(kstZone).Format("20060102")
	// A legacy claim already represents an ambiguous same-day physical send.
	// It is never converted into a fresh campaign budget.
	if _, err := os.Stat(s.attemptPath("kis-kr", date)); err == nil {
		return nil
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	claimPath := s.kisCampaignClaimPath(date)
	claim, err := s.loadOrCreateKISCampaignClaim(claimPath, date, now)
	if err != nil {
		return err
	}
	if claim.Completed || claim.Stopped {
		return nil
	}

	for {
		if err := ctx.Err(); err != nil {
			return s.stopKISCampaign(claimPath, &claim, "context", err.Error())
		}
		if err := s.applyDurableKISCampaignPages(claimPath, &claim, terminal); err != nil {
			return err
		}
		if claim.Completed || claim.Stopped {
			return s.publishKISCampaign(date, claim)
		}
		startedAt, err := time.Parse(time.RFC3339Nano, claim.StartedAt)
		if err != nil || !s.kisNow().Before(startedAt.Add(kisCampaignWall)) {
			return s.stopAndPublishKISCampaign(claimPath, date, &claim, "wall_limit", "KIS calendar campaign exceeded 180 seconds")
		}
		if claim.SentCount >= kisCampaignMaxSends {
			return s.stopAndPublishKISCampaign(claimPath, date, &claim, "send_limit", "KIS calendar campaign exhausted ten physical sends")
		}
		if claim.RowsTotal >= kisCampaignMaxRows {
			return s.stopAndPublishKISCampaign(claimPath, date, &claim, "row_limit", "KIS calendar campaign reached 1000 rows")
		}
		cursorKey := kisCampaignCursorKey(claim.CursorFK, claim.CursorNK)
		if claim.PageAttempts[cursorKey] >= 2 {
			// This also closes the crash seam where a second ambiguous send was
			// durable in the claim but no response page existed to stop on resume.
			return s.stopAndPublishKISCampaign(claimPath, date, &claim, "page_retry_limit", "KIS calendar page exhausted its one retry")
		}
		if claim.LastSentAt != "" {
			last, parseErr := time.Parse(time.RFC3339Nano, claim.LastSentAt)
			if parseErr != nil {
				return s.stopAndPublishKISCampaign(claimPath, date, &claim, "claim_schema", "KIS calendar campaign has an invalid last send time")
			}
			if remaining := kisCampaignMinimumSpacing - s.kisNow().Sub(last); remaining > 0 {
				if err := s.kisWait(ctx, remaining); err != nil {
					return s.stopKISCampaign(claimPath, &claim, "context", err.Error())
				}
			}
		}

		query := map[string]string{
			"BASS_DT": date, "CTX_AREA_FK": claim.CursorFK, "CTX_AREA_NK": claim.CursorNK,
		}
		extraHeaders := map[string]string{}
		if claim.NextTRCont == "N" {
			extraHeaders["tr_cont"] = "N"
		}
		// Both token preparation and business I/O share the smaller of the
		// per-request budget and the original (including crash time) wall budget.
		wallRemaining := startedAt.Add(kisCampaignWall).Sub(s.kisNow())
		requestContext, cancel := context.WithTimeout(ctx, min(kisCampaignRequestTimeout, wallRemaining))
		sent := false
		raw, headers, callErr := sender(requestContext, query, extraHeaders, func() error {
			if sent {
				return fmt.Errorf("calendar sender invoked before-send hook twice")
			}
			if err := requestContext.Err(); err != nil {
				return err
			}
			claim.SentCount++
			claim.PageAttempts[cursorKey]++
			claim.LastSentAt = s.kisNow().UTC().Format(time.RFC3339Nano)
			if err := writeCalendarAtomic(claimPath, claim); err != nil {
				return err
			}
			sent = true
			return nil
		})
		cancel()
		if !sent {
			var stageError *kis.CalendarCallError
			if errors.As(callErr, &stageError) && stageError.Stage == kis.CalendarStageAuth {
				return s.stopAndPublishKISCampaign(claimPath, date, &claim, "auth", "KIS calendar authentication preparation failed")
			}
			if callErr != nil {
				return callErr
			}
			return fmt.Errorf("KIS calendar sender returned without its durable before-send hook")
		}
		page := makeKISCampaignPage(date, claim.SentCount, claim.CursorFK, claim.CursorNK, query, raw, headers, callErr)
		if err := s.persistKISCampaignPage(date, page, raw); err != nil {
			return err
		}
		if err := s.applyDurableKISCampaignPages(claimPath, &claim, terminal); err != nil {
			return err
		}
		if claim.Completed || claim.Stopped {
			return s.publishKISCampaign(date, claim)
		}
		if callErr != nil && claim.PageAttempts[cursorKey] >= 2 {
			return s.stopAndPublishKISCampaign(claimPath, date, &claim, "page_retry_limit", "KIS calendar page failed twice")
		}
	}
}

func (s *MarketCalendarService) loadOrCreateKISCampaignClaim(path, date string, now time.Time) (kisCalendarCampaignClaim, error) {
	var claim kisCalendarCampaignClaim
	raw, err := os.ReadFile(path)
	if err == nil {
		if json.Unmarshal(raw, &claim) != nil || claim.SchemaVersion != 1 || claim.Provider != "kis-kr" || claim.Date != date || claim.StartedAt == "" {
			return claim, fmt.Errorf("KIS calendar campaign claim identity mismatch")
		}
		if claim.PageAttempts == nil || claim.SeenCursors == nil || claim.Days == nil {
			return claim, fmt.Errorf("KIS calendar campaign claim state is incomplete")
		}
		if claim.CampaignRevision != kisCalendarCampaignRevision {
			if claim.CampaignRevision != "" && !containsString(claim.RevisionHistory, claim.CampaignRevision) {
				claim.RevisionHistory = append(claim.RevisionHistory, claim.CampaignRevision)
			}
			claim.CampaignRevision = kisCalendarCampaignRevision
			if !containsString(claim.RevisionHistory, kisCalendarCampaignRevision) {
				claim.RevisionHistory = append(claim.RevisionHistory, kisCalendarCampaignRevision)
			}
			if err := writeCalendarAtomic(path, claim); err != nil {
				return claim, err
			}
		}
		return claim, nil
	}
	if !errors.Is(err, os.ErrNotExist) {
		return claim, err
	}
	claim = kisCalendarCampaignClaim{
		SchemaVersion: 1, Provider: "kis-kr", Date: date,
		CampaignRevision: kisCalendarCampaignRevision,
		RevisionHistory:  []string{kisCalendarCampaignRevision},
		StartedAt:        now.UTC().Format(time.RFC3339Nano),
		PageAttempts:     map[string]int{}, SeenCursors: map[string]bool{}, Days: map[string]string{},
	}
	claim.SeenCursors[kisCampaignCursorKey("", "")] = true
	if err := writeCalendarAtomic(path, claim); err != nil {
		return claim, err
	}
	return claim, nil
}

func makeKISCampaignPage(
	date string,
	sendNumber int,
	cursorFK, cursorNK string,
	query map[string]string,
	raw []byte,
	headers http.Header,
	callErr error,
) kisCalendarCampaignPage {
	record := newCalendarProviderRecord("kis", "kr", "krx", date, krCalendarPath, krCalendarTR, query, time.Now())
	fillKISRecord(&record, raw, headers, callErr)
	page := kisCalendarCampaignPage{
		SchemaVersion: 1, Date: date, SendNumber: sendNumber, CursorFK: cursorFK, CursorNK: cursorNK,
		RequestHash: record.RequestHash, HTTPStatus: record.HTTPStatus,
		TRCont: record.TRCont, TRContKey: record.TRContKey,
	}
	if len(raw) > 0 {
		page.ResponseHash = calendarHash(raw)
		page.RawResponseRef = filepath.ToSlash(filepath.Join("shared", "market-calendar", "provider-raw", page.ResponseHash+".json"))
	}
	var payload map[string]any
	if json.Unmarshal(raw, &payload) == nil {
		page.NextCursorFK = mapString(payload, "ctx_area_fk")
		page.NextCursorNK = mapString(payload, "ctx_area_nk")
	}
	if callErr != nil {
		page.ErrorClass = classifyKISCampaignCallError(record, callErr)
		page.Error = sanitizeCalendarError(callErr)
		return page
	}
	// Campaign pages validate their own schema; later pages need not repeat BASS_DT.
	days, err := parseKRCalendarPage(raw)
	if err != nil {
		page.ErrorClass, page.Error = "schema", err.Error()
		return page
	}
	page.Days = days
	page.SchemaOK = true
	return page
}

func classifyKISCampaignCallError(record calendarProviderRecord, callErr error) string {
	var stageError *kis.CalendarCallError
	if errors.As(callErr, &stageError) && stageError.Stage == kis.CalendarStageAuth {
		return "auth"
	}
	if record.HTTPStatus == http.StatusTooManyRequests {
		return "rate_limit"
	}
	if record.HTTPStatus == http.StatusUnauthorized || record.HTTPStatus == http.StatusForbidden {
		return "auth"
	}
	providerText := strings.ToLower(record.ProviderCode + " " + record.ProviderMessage)
	if strings.Contains(providerText, "token") || strings.Contains(providerText, "auth") || strings.Contains(providerText, "인증") {
		return "auth"
	}
	if record.HTTPStatus >= 300 && record.HTTPStatus < 400 {
		return "redirect"
	}
	return "transient"
}

func (s *MarketCalendarService) persistKISCampaignPage(date string, page kisCalendarCampaignPage, raw []byte) error {
	if len(raw) > 0 {
		if err := s.persistRaw(page.ResponseHash, raw); err != nil {
			return err
		}
	}
	return writeCalendarAtomic(s.kisCampaignPagePath(date, page.SendNumber), page)
}

func (s *MarketCalendarService) applyDurableKISCampaignPages(
	claimPath string,
	claim *kisCalendarCampaignClaim,
	terminal kisCalendarTerminalPolicy,
) error {
	for claim.AppliedSendCount < claim.SentCount {
		next := claim.AppliedSendCount + 1
		raw, err := os.ReadFile(s.kisCampaignPagePath(claim.Date, next))
		if errors.Is(err, os.ErrNotExist) {
			// The send was ambiguous or the process died before the response was
			// durable. Its physical budget remains spent and a bounded retry may run
			// from the unchanged cursor.
			claim.AppliedSendCount = next
			return writeCalendarAtomic(claimPath, claim)
		}
		if err != nil {
			return err
		}
		var page kisCalendarCampaignPage
		if json.Unmarshal(raw, &page) != nil || page.SchemaVersion != 1 || page.Date != claim.Date || page.SendNumber != next || page.CursorFK != claim.CursorFK || page.CursorNK != claim.CursorNK {
			return s.stopKISCampaign(claimPath, claim, "page_manifest", "KIS calendar page manifest identity mismatch")
		}
		claim.AppliedSendCount = next
		claim.PageRequestHashes = append(claim.PageRequestHashes, page.RequestHash)
		claim.PageResponseHashes = append(claim.PageResponseHashes, page.ResponseHash)
		claim.PageRawRefs = append(claim.PageRawRefs, page.RawResponseRef)
		if page.ErrorClass != "" {
			if page.ErrorClass == "rate_limit" || page.ErrorClass == "auth" || page.ErrorClass == "redirect" {
				claim.Stopped = true
				claim.ErrorClass = page.ErrorClass
				claim.Error = page.Error
			}
			if err := writeCalendarAtomic(claimPath, claim); err != nil {
				return err
			}
			return nil
		}
		if !page.SchemaOK {
			claim.Stopped = true
			claim.ErrorClass = "schema"
			claim.Error = "KIS calendar page schema is invalid"
			return writeCalendarAtomic(claimPath, claim)
		}
		if claim.RowsTotal+len(page.Days) > kisCampaignMaxRows {
			claim.Stopped = true
			claim.ErrorClass = "row_limit"
			claim.Error = "KIS calendar campaign exceeded 1000 rows"
			return writeCalendarAtomic(claimPath, claim)
		}
		for _, day := range page.Days {
			if previous, exists := claim.Days[day.Date]; exists && previous != day.OpenYN {
				claim.Stopped = true
				claim.ErrorClass = "conflicting_duplicate"
				claim.Error = "KIS calendar campaign returned a conflicting duplicate date"
				return writeCalendarAtomic(claimPath, claim)
			}
			claim.Days[day.Date] = day.OpenYN
		}
		claim.RowsTotal += len(page.Days)
		if kisHasMore(page.TRCont) {
			if page.NextCursorFK == "" && page.NextCursorNK == "" {
				claim.Stopped = true
				claim.ErrorClass = "missing_cursor"
				claim.Error = "KIS calendar continuation lacks a cursor"
				return writeCalendarAtomic(claimPath, claim)
			}
			cursorKey := kisCampaignCursorKey(page.NextCursorFK, page.NextCursorNK)
			if claim.SeenCursors[cursorKey] {
				claim.Stopped = true
				claim.ErrorClass = "repeated_cursor"
				claim.Error = "KIS calendar continuation repeated a cursor"
				return writeCalendarAtomic(claimPath, claim)
			}
			claim.SeenCursors[cursorKey] = true
			claim.CursorFK = page.NextCursorFK
			claim.CursorNK = page.NextCursorNK
			claim.NextTRCont = "N"
		} else if terminal(page.TRCont, page.NextCursorFK, page.NextCursorNK) {
			claim.Completed = true
			claim.EndProof = "reviewed_terminal_header_and_cursor"
		} else {
			claim.Stopped = true
			claim.ErrorClass = "unknown_terminal"
			claim.Error = "KIS calendar page lacks a reviewed terminal proof"
		}
		if err := writeCalendarAtomic(claimPath, claim); err != nil {
			return err
		}
	}
	return nil
}

func (s *MarketCalendarService) publishKISCampaign(date string, claim kisCalendarCampaignClaim) error {
	if !claim.Completed {
		return nil
	}
	dates := make([]string, 0, len(claim.Days))
	for day := range claim.Days {
		dates = append(dates, day)
	}
	sort.Strings(dates)
	days := make([]calendarDayEvidence, 0, len(dates))
	for _, day := range dates {
		days = append(days, calendarDayEvidence{Date: day, OpenYN: claim.Days[day]})
	}
	record := newCalendarProviderRecord(
		"kis", "kr", "krx", date, krCalendarPath, krCalendarTR,
		map[string]string{"BASS_DT": date, "CTX_AREA_FK": "", "CTX_AREA_NK": ""},
		time.Now(),
	)
	record.SchemaOK = true
	record.Completed = true
	record.EndProof = claim.EndProof
	record.RowsTotal = claim.RowsTotal
	record.Days = days
	record.PageRequestHashes = append([]string(nil), claim.PageRequestHashes...)
	record.PageResponseHashes = append([]string(nil), claim.PageResponseHashes...)
	record.PageRawResponseRefs = append([]string(nil), claim.PageRawRefs...)
	return s.persistRecord("kis-kr", record, nil)
}

func (s *MarketCalendarService) stopKISCampaign(path string, claim *kisCalendarCampaignClaim, class, message string) error {
	claim.Stopped = true
	claim.ErrorClass = class
	claim.Error = strings.Join(strings.Fields(message), " ")
	return writeCalendarAtomic(path, claim)
}

func (s *MarketCalendarService) stopAndPublishKISCampaign(path, date string, claim *kisCalendarCampaignClaim, class, message string) error {
	if err := s.stopKISCampaign(path, claim, class, message); err != nil {
		return err
	}
	return s.publishKISCampaign(date, *claim)
}

func (s *MarketCalendarService) kisCampaignClaimPath(date string) string {
	return filepath.Join(s.root, "provider-cache", "kis-kr", date+".campaign.json")
}

func (s *MarketCalendarService) kisCampaignPagePath(date string, send int) string {
	return filepath.Join(s.root, "provider-cache", "kis-kr", date+".pages", fmt.Sprintf("send-%02d.json", send))
}

func (s *MarketCalendarService) kisNow() time.Time {
	if s.kisCampaignNow != nil {
		return s.kisCampaignNow()
	}
	return time.Now()
}

func (s *MarketCalendarService) kisWait(ctx context.Context, duration time.Duration) error {
	if s.kisCampaignWait != nil {
		return s.kisCampaignWait(ctx, duration)
	}
	timer := time.NewTimer(duration)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-timer.C:
		return nil
	}
}

func kisCampaignCursorKey(fk, nk string) string { return fk + "\x00" + nk }

func containsString(values []string, target string) bool {
	for _, value := range values {
		if value == target {
			return true
		}
	}
	return false
}
