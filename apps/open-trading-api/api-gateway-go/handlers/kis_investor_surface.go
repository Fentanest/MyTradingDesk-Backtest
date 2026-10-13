package handlers

// KIS investor surface — narrowly-scoped automatic market-data exception.
//
// Conclusion (user decisions 2026-09-01, canonical W1 2026-09-02): four official
// domestic investor TR tuples are automatic: FHPTJ04030000 (HTS 0403 market
// snapshot), FHKST644400C0 (HTS 0433 foreign-member intraday), HHPTJ04160200
// (four investor estimate slots used by the reconstructed 0442 card), and
// FHPTJ04400000 (the sole official 0440 tuple, also used to reconstruct 0441).
// The KIS transport repeats the
// exact method/path/TR allowlist, so this module cannot grant itself broader
// access by changing a context tag.
//
// Rejected alternatives: 0403 has no timestamp/history output, so drawing one
// returned snapshot across an opening-to-current axis is false.  We persist one
// truthful snapshot per minute and reload the same KST trading-day file after a
// restart.  Official examples only establish 999+S001/S301 on KRX; KOSPI200,
// NXT and unified are not guessed and remain on their existing LS axes.

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	kisInvestorMarketPath       = "/uapi/domestic-stock/v1/quotations/inquire-investor-time-by-market"
	kisInvestorMarketTRID       = "FHPTJ04030000"
	kisForeignMemberTrendPath   = "/uapi/domestic-stock/v1/quotations/frgnmem-pchs-trend"
	kisForeignMemberTrendTRID   = "FHKST644400C0"
	kisInvestorEstimatePath     = "/uapi/domestic-stock/v1/quotations/investor-trend-estimate"
	kisInvestorRecorderInterval = time.Minute
	kisInvestorRefreshFloor     = 45 * time.Second
	kisInvestorFailureBackoff   = 5 * time.Minute
	kisInvestorSeriesVersion    = 1
)

var kisInvestorMarkets = map[string]string{
	"kospi":  "S001",
	"kosdaq": "S301",
}

type kisInvestorBreakdown struct {
	Individual       int64 `json:"individual"`
	ForeignTotal     int64 `json:"foreign_total"`
	InstitutionTotal int64 `json:"institution_total"`
	Securities       int64 `json:"securities"`
	InvestTrust      int64 `json:"invest_trust"`
	PrivateFund      int64 `json:"private_fund"`
	Bank             int64 `json:"bank"`
	Insurance        int64 `json:"insurance"`
	MerchantBank     int64 `json:"merchant_bank"`
	PensionFund      int64 `json:"pension_fund"`
	OtherCorp        int64 `json:"other_corp"`
	StateOrg         int64 `json:"state_org"`
}

type kisInvestorTimeRow struct {
	Time      string               `json:"time"`
	Label     string               `json:"label"`
	Investors kisInvestorBreakdown `json:"investors"`
}

type kisInvestorSeriesFile struct {
	Version   int                  `json:"version"`
	Source    string               `json:"source"`
	TRID      string               `json:"tr"`
	Market    string               `json:"market"`
	Exchange  string               `json:"exchange"`
	Date      string               `json:"date"`
	Unit      string               `json:"unit"`
	UpdatedAt string               `json:"updated_at"`
	Rows      []kisInvestorTimeRow `json:"rows"`
}

// KISInvestorRecorder owns the shared, account-independent 0403 history.  Its
// mutex covers refresh+append so the background ticker and an HTTP cold read do
// not duplicate KIS calls or race an atomic file replacement.
type KISInvestorRecorder struct {
	deps       *Deps
	root       string
	mu         sync.Mutex
	retryAfter map[string]time.Time
	lastError  map[string]string
}

func NewKISInvestorRecorder(d *Deps) *KISInvestorRecorder {
	root := "/app/data"
	if d != nil {
		root = defaultDataRootValue(d.DataRoot)
	}
	return &KISInvestorRecorder{
		deps:       d,
		root:       filepath.Join(root, "shared", "market-trends", "investor-kis"),
		retryAfter: map[string]time.Time{},
		lastError:  map[string]string{},
	}
}

func (r *KISInvestorRecorder) Start() {
	if r == nil {
		return
	}
	if err := os.MkdirAll(r.root, 0o755); err != nil {
		log.Printf("KIS investor recorder mkdir failed: %v", err)
		return
	}
	go func() {
		r.recordOnce(time.Now())
		ticker := time.NewTicker(kisInvestorRecorderInterval)
		defer ticker.Stop()
		for at := range ticker.C {
			r.recordOnce(at)
		}
	}()
}

func (r *KISInvestorRecorder) recordOnce(at time.Time) {
	if r == nil || !kisInvestorRecordingWindow(at) {
		return
	}
	for _, market := range []string{"kospi", "kosdaq"} {
		r.mu.Lock()
		err := r.refreshMarketLocked(context.Background(), market, at)
		r.mu.Unlock()
		if err != nil {
			log.Printf("KIS investor recorder %s failed: %v", market, err)
		}
	}
}

// Snapshot returns a success-shaped but explicitly unavailable payload when no
// truthful sample exists.  A failed live refresh may serve only persisted KIS
// rows from the same day, marked stale; it never substitutes another exchange.
func (r *KISInvestorRecorder) Snapshot(ctx context.Context, market string) fiber.Map {
	return r.snapshotAt(ctx, market, time.Now())
}

func (r *KISInvestorRecorder) snapshotAt(ctx context.Context, market string, at time.Time) fiber.Map {
	market = strings.ToLower(strings.TrimSpace(market))
	if r == nil {
		return unavailableKISInvestorSnapshot(market, "KIS investor recorder is unavailable")
	}

	r.mu.Lock()
	defer r.mu.Unlock()

	file, _ := r.loadLocked(market, kisInvestorDate(at))
	var refreshErr error
	if kisInvestorRecordingWindow(at) && kisInvestorNeedsRefresh(file, at) {
		refreshErr = r.refreshMarketLocked(ctx, market, at)
		if refreshed, ok := r.loadLocked(market, kisInvestorDate(at)); ok {
			file = refreshed
		}
	}
	if len(file.Rows) == 0 {
		reason := "no KIS 0403 samples were recorded for the current KST trading day"
		if refreshErr != nil {
			reason = refreshErr.Error()
		}
		return unavailableKISInvestorSnapshot(market, reason)
	}

	result := kisInvestorSnapshotPayload(file)
	if refreshErr != nil {
		result["stale"] = true
		result["stale_reason"] = refreshErr.Error()
	}
	return result
}

func (r *KISInvestorRecorder) refreshMarketLocked(ctx context.Context, market string, at time.Time) error {
	if retryAt := r.retryAfter[market]; retryAt.After(at) {
		return fmt.Errorf("KIS 0403 %s refresh is in bounded backoff until %s: %s", market, retryAt.In(kisInvestorKST()).Format(time.RFC3339), r.lastError[market])
	}
	err := r.recordMarketLocked(ctx, market, at)
	if err != nil {
		r.retryAfter[market] = at.Add(kisInvestorFailureBackoff)
		r.lastError[market] = err.Error()
		return err
	}
	delete(r.retryAfter, market)
	delete(r.lastError, market)
	return nil
}

func (r *KISInvestorRecorder) recordMarketLocked(ctx context.Context, market string, at time.Time) error {
	sector, ok := kisInvestorMarkets[market]
	if !ok {
		return fmt.Errorf("KIS 0403 market %q is not allowlisted", market)
	}
	raw, err := callKISInvestorSurface(r.deps, ctx, kisInvestorMarketPath, kisInvestorMarketTRID, map[string]string{
		"FID_INPUT_ISCD":   "999",
		"FID_INPUT_ISCD_2": sector,
	})
	if err != nil {
		return fmt.Errorf("KIS 0403 %s: %w", market, err)
	}
	payload := map[string]any{}
	if err := json.Unmarshal(raw, &payload); err != nil {
		return fmt.Errorf("KIS 0403 %s decode: %w", market, err)
	}
	if err := ensureKISInvestorResult(payload); err != nil {
		return fmt.Errorf("KIS 0403 %s: %w", market, err)
	}
	rows := kisOutputRows(payload, "output")
	if len(rows) == 0 {
		return fmt.Errorf("KIS 0403 %s returned empty output", market)
	}
	if !hasKISInvestorBreakdownFields(rows[len(rows)-1]) {
		return fmt.Errorf("KIS 0403 %s output is missing investor net-value fields", market)
	}

	kst := at.In(kisInvestorKST())
	row := kisInvestorTimeRow{
		Time:      kst.Format("1504") + "00",
		Label:     kst.Format("15:04"),
		Investors: parseKISInvestorBreakdown(rows[len(rows)-1]),
	}
	date := kst.Format("20060102")
	file, _ := r.loadLocked(market, date)
	if file.Version == 0 {
		file = kisInvestorSeriesFile{
			Version:  kisInvestorSeriesVersion,
			Source:   "kis",
			TRID:     kisInvestorMarketTRID,
			Market:   market,
			Exchange: "K",
			Date:     date,
			Unit:     "value",
			Rows:     []kisInvestorTimeRow{},
		}
	}
	replaced := false
	for index := range file.Rows {
		if file.Rows[index].Label == row.Label {
			file.Rows[index] = row
			replaced = true
			break
		}
	}
	if !replaced {
		file.Rows = append(file.Rows, row)
	}
	sort.Slice(file.Rows, func(i, j int) bool { return file.Rows[i].Time < file.Rows[j].Time })
	file.UpdatedAt = kst.Format(time.RFC3339)
	if err := os.MkdirAll(filepath.Dir(r.path(market, date)), 0o755); err != nil {
		return err
	}
	return writeJSONAtomically(r.path(market, date), file)
}

func (r *KISInvestorRecorder) loadLocked(market, date string) (kisInvestorSeriesFile, bool) {
	if _, ok := kisInvestorMarkets[market]; !ok {
		return kisInvestorSeriesFile{}, false
	}
	raw, err := os.ReadFile(r.path(market, date))
	if err != nil {
		return kisInvestorSeriesFile{}, false
	}
	var file kisInvestorSeriesFile
	if err := json.Unmarshal(raw, &file); err != nil ||
		file.Version != kisInvestorSeriesVersion ||
		file.Source != "kis" ||
		file.TRID != kisInvestorMarketTRID ||
		file.Market != market ||
		file.Exchange != "K" ||
		file.Date != date ||
		file.Unit != "value" ||
		len(file.Rows) > 600 {
		return kisInvestorSeriesFile{}, false
	}
	return file, true
}

func (r *KISInvestorRecorder) path(market, date string) string {
	return filepath.Join(r.root, market, date+".json")
}

func kisInvestorSnapshotPayload(file kisInvestorSeriesFile) fiber.Map {
	summary := kisInvestorBreakdown{}
	if len(file.Rows) > 0 {
		summary = file.Rows[len(file.Rows)-1].Investors
	}
	return fiber.Map{
		"available":  true,
		"source":     file.Source,
		"tr":         file.TRID,
		"market":     file.Market,
		"exchange":   file.Exchange,
		"date":       file.Date,
		"unit":       file.Unit,
		"unit_label": "백만원",
		"day":        "today",
		"mode":       "persisted_intraday_snapshots",
		"count":      len(file.Rows),
		"truncated":  false,
		"summary":    summary,
		"rows":       file.Rows,
		"updated_at": file.UpdatedAt,
	}
}

func unavailableKISInvestorSnapshot(market, reason string) fiber.Map {
	return fiber.Map{
		"available":          false,
		"source":             "kis",
		"tr":                 kisInvestorMarketTRID,
		"market":             market,
		"exchange":           "K",
		"unit":               "value",
		"unit_label":         "백만원",
		"day":                "today",
		"mode":               "persisted_intraday_snapshots",
		"count":              0,
		"truncated":          false,
		"summary":            kisInvestorBreakdown{},
		"rows":               []kisInvestorTimeRow{},
		"unavailable_reason": reason,
	}
}

func parseKISInvestorBreakdown(row map[string]any) kisInvestorBreakdown {
	return kisInvestorBreakdown{
		Individual:       parseInt64Loose(row["prsn_ntby_tr_pbmn"]),
		ForeignTotal:     parseInt64Loose(row["frgn_ntby_tr_pbmn"]),
		InstitutionTotal: parseInt64Loose(row["orgn_ntby_tr_pbmn"]),
		Securities:       parseInt64Loose(row["scrt_ntby_tr_pbmn"]),
		InvestTrust:      parseInt64Loose(row["ivtr_ntby_tr_pbmn"]),
		PrivateFund:      parseInt64Loose(row["pe_fund_ntby_tr_pbmn"]),
		Bank:             parseInt64Loose(row["bank_ntby_tr_pbmn"]),
		Insurance:        parseInt64Loose(row["insu_ntby_tr_pbmn"]),
		MerchantBank:     parseInt64Loose(row["mrbn_ntby_tr_pbmn"]),
		PensionFund:      parseInt64Loose(row["fund_ntby_tr_pbmn"]),
		OtherCorp:        parseInt64Loose(row["etc_corp_ntby_tr_pbmn"]),
		StateOrg:         parseInt64Loose(row["etc_orgt_ntby_tr_pbmn"]),
	}
}

func hasKISInvestorBreakdownFields(row map[string]any) bool {
	for _, key := range []string{
		"prsn_ntby_tr_pbmn",
		"frgn_ntby_tr_pbmn",
		"orgn_ntby_tr_pbmn",
	} {
		if _, ok := row[key]; !ok {
			return false
		}
	}
	return true
}

func kisInvestorNeedsRefresh(file kisInvestorSeriesFile, at time.Time) bool {
	if len(file.Rows) == 0 {
		return true
	}
	updated, err := time.Parse(time.RFC3339, file.UpdatedAt)
	return err != nil || at.Sub(updated) >= kisInvestorRefreshFloor
}

func kisInvestorRecordingWindow(at time.Time) bool {
	kst := at.In(kisInvestorKST())
	if kst.Weekday() == time.Saturday || kst.Weekday() == time.Sunday {
		return false
	}
	minute := kst.Hour()*60 + kst.Minute()
	return minute >= 9*60 && minute <= 15*60+35
}

func kisInvestorDate(at time.Time) string {
	return at.In(kisInvestorKST()).Format("20060102")
}

func kisInvestorKST() *time.Location {
	location, err := time.LoadLocation("Asia/Seoul")
	if err != nil {
		panic("Asia/Seoul timezone data is required: " + err.Error())
	}
	return location
}

func kisOutputRows(payload map[string]any, key string) []map[string]any {
	rows := make([]map[string]any, 0)
	if row := asMap(payload[key]); row != nil {
		rows = append(rows, row)
		return rows
	}
	for _, item := range asArray(payload[key]) {
		if row := asMap(item); row != nil {
			rows = append(rows, row)
		}
	}
	return rows
}

func ensureKISInvestorResult(payload map[string]any) error {
	if strings.TrimSpace(asString(payload["rt_cd"])) == "" {
		return fmt.Errorf("KIS investor response is missing rt_cd")
	}
	return ensureKISResult(payload)
}

func fetchKISForeignMemberTrend(d *Deps, c *fiber.Ctx, code string) ([]fiber.Map, error) {
	raw, err := callKISInvestorSurface(d, c.Context(), kisForeignMemberTrendPath, kisForeignMemberTrendTRID, map[string]string{
		"FID_COND_MRKT_DIV_CODE": "J",
		"FID_INPUT_ISCD":         code,
		"FID_INPUT_ISCD_2":       "99999",
	})
	if err != nil {
		return nil, err
	}
	payload := map[string]any{}
	if err := json.Unmarshal(raw, &payload); err != nil {
		return nil, fmt.Errorf("KIS 0433 decode: %w", err)
	}
	if err := ensureKISInvestorResult(payload); err != nil {
		return nil, err
	}
	trend := make([]fiber.Map, 0)
	for _, row := range kisOutputRows(payload, "output") {
		rawTime := normalizeKISTime(asString(row["bsop_hour"]))
		if rawTime == "" {
			continue
		}
		sign := asString(row["prdy_vrss_sign"])
		trend = append(trend, fiber.Map{
			"time":                      rawTime,
			"label":                     rawTime[0:2] + ":" + rawTime[2:4],
			"current_price":             parseInt64Loose(row["stck_prpr"]),
			"change":                    signedIntBySign(sign, parseInt64Loose(row["prdy_vrss"])),
			"change_pct":                signedFloatBySign(sign, row["prdy_ctrt"]),
			"volume":                    parseInt64Loose(row["acml_vol"]),
			"foreign_sell_volume":       parseInt64Loose(row["frgn_seln_vol"]),
			"foreign_buy_volume":        parseInt64Loose(row["frgn_shnu_vol"]),
			"global_net_buy_qty":        parseInt64Loose(row["glob_ntby_qty"]),
			"foreign_net_buy_qty_delta": parseInt64Loose(row["frgn_ntby_qty_icdc"]),
		})
	}
	sortFiberMaps(trend, func(left, right fiber.Map) bool {
		return asString(left["time"]) < asString(right["time"])
	})
	if len(trend) == 0 {
		return nil, fmt.Errorf("KIS 0433 returned empty output")
	}
	return trend, nil
}

func normalizeKISTime(value string) string {
	digits := strings.NewReplacer(":", "", " ", "").Replace(strings.TrimSpace(value))
	if len(digits) < 4 {
		return ""
	}
	if len(digits) == 4 {
		digits += "00"
	} else {
		digits = digits[:6]
	}
	for _, char := range digits {
		if char < '0' || char > '9' {
			return ""
		}
	}
	return digits
}

func callKISInvestorSurface(d *Deps, ctx context.Context, path, trID string, query map[string]string) ([]byte, error) {
	if d == nil || d.KIS == nil {
		return nil, fmt.Errorf("KIS client is unavailable")
	}
	if !validKISInvestorQuery(path, trID, query) {
		return nil, fmt.Errorf("KIS investor query is outside the exact automatic allowlist (path=%s, tr_id=%s)", path, trID)
	}
	waitInvestorFlowCallSlot()
	return d.KIS.Call(
		marketDataKISContext(ctx),
		"default",
		"prod",
		http.MethodGet,
		path,
		trID,
		query,
		nil,
	)
}

func validKISInvestorQuery(path, trID string, query map[string]string) bool {
	switch {
	case path == kisInvestorMarketPath && trID == kisInvestorMarketTRID:
		sector := query["FID_INPUT_ISCD_2"]
		return len(query) == 2 && query["FID_INPUT_ISCD"] == "999" && (sector == "S001" || sector == "S301")
	case path == kisForeignMemberTrendPath && trID == kisForeignMemberTrendTRID:
		return len(query) == 3 && query["FID_COND_MRKT_DIV_CODE"] == "J" && sixDigitStockCode(query["FID_INPUT_ISCD"]) && query["FID_INPUT_ISCD_2"] == "99999"
	case path == kisInvestorEstimatePath && trID == investorTrendEstimateTRID:
		return len(query) == 1 && sixDigitStockCode(query["MKSC_SHRN_ISCD"])
	case path == kisInvestorAggregatePath && trID == kisInvestorAggregateTRID:
		inputCode := query["FID_INPUT_ISCD"]
		return len(query) == 6 &&
			query["FID_COND_MRKT_DIV_CODE"] == "V" &&
			query["FID_COND_SCR_DIV_CODE"] == "16449" &&
			(inputCode == "0001" || inputCode == "1001" || inputCode == "2001") &&
			(query["FID_DIV_CLS_CODE"] == "0" || query["FID_DIV_CLS_CODE"] == "1") &&
			(query["FID_RANK_SORT_CLS_CODE"] == "0" || query["FID_RANK_SORT_CLS_CODE"] == "1") &&
			(query["FID_ETC_CLS_CODE"] == "0" || query["FID_ETC_CLS_CODE"] == "2")
	default:
		return false
	}
}

func sixDigitStockCode(value string) bool {
	if len(value) != 6 {
		return false
	}
	for _, char := range value {
		if char < '0' || char > '9' {
			return false
		}
	}
	return true
}
