package handlers

import (
	"math"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/gofiber/fiber/v2"
	"gopkg.in/yaml.v3"
)

var strategyCategoryLabels = map[string]string{
	"trend":          "추세",
	"momentum":       "모멘텀",
	"mean_reversion": "평균 회귀",
	"volatility":     "변동성",
	"oscillator":     "오실레이터",
	"composite":      "복합",
	"custom":         "커스텀",
}

type strategyFileDoc struct {
	Version  string                 `yaml:"version"`
	Metadata strategyFileMetadata   `yaml:"metadata"`
	Strategy strategyFileDefinition `yaml:"strategy"`
	Risk     any                    `yaml:"risk"`
	WatchBot strategyFileWatchBot   `yaml:"watch_bot"`
}

type strategyFileMetadata struct {
	Name        string   `yaml:"name"`
	Description string   `yaml:"description"`
	Author      string   `yaml:"author"`
	Tags        []string `yaml:"tags"`
}

type strategyFileDefinition struct {
	ID          string                      `yaml:"id"`
	Category    string                      `yaml:"category"`
	Version     int                         `yaml:"version"`
	BuilderMode string                      `yaml:"builder_mode"`
	ParamGroups any                         `yaml:"param_groups"`
	Params      map[string]strategyParamDef `yaml:"params"`
	State       strategyFileState           `yaml:"state"`
	Graph       strategyFileGraph           `yaml:"graph"`
	Indicators  any                         `yaml:"indicators"`
	Entry       any                         `yaml:"entry"`
	Exit        any                         `yaml:"exit"`
}

type strategyFileState struct {
	Variables []strategyFileStateVariable `yaml:"variables"`
}

type strategyFileStateVariable struct {
	ID   string `yaml:"id"`
	Name string `yaml:"name"`
}

type strategyFileGraph struct {
	EntryTrigger string                        `yaml:"entry_trigger"`
	EntryPoints  []strategyFileGraphEntrypoint `yaml:"entrypoints"`
	Nodes        []strategyFileGraphNode       `yaml:"nodes"`
	Edges        []strategyFileGraphEdge       `yaml:"edges"`
}

type strategyFileGraphEntrypoint struct {
	ID      string `yaml:"id"`
	Trigger string `yaml:"trigger"`
}

type strategyFileGraphNode struct {
	ID   string         `yaml:"id"`
	Kind string         `yaml:"kind"`
	Data map[string]any `yaml:"data"`
}

type strategyFileGraphEdge struct {
	ID     string `yaml:"id"`
	Source string `yaml:"source"`
	Target string `yaml:"target"`
	Branch string `yaml:"branch"`
}

type strategyFileWatchBot struct {
	SignalTimeframe string                     `yaml:"signal_timeframe"`
	TimeWindow      strategyFileTimeWindow     `yaml:"time_window"`
	ExecutionCosts  strategyFileExecutionCosts `yaml:"execution_costs"`
	Note            string                     `yaml:"note"`
}

type strategyFileTimeWindow struct {
	AllowEntryAfterHHMM  string `yaml:"allow_entry_after_hhmm"`
	AllowEntryBeforeHHMM string `yaml:"allow_entry_before_hhmm"`
	ForceExitAtHHMM      string `yaml:"force_exit_at_hhmm"`
	AllowOvernight       *bool  `yaml:"allow_overnight"`
}

type strategyFileExecutionCosts struct {
	CommissionRatePct *float64 `yaml:"commission_rate_pct"`
	TaxRatePct        *float64 `yaml:"tax_rate_pct"`
	SlippageRatePct   *float64 `yaml:"slippage_rate_pct"`
}

type strategyWatchBotDefaults struct {
	AllowEntryAfterHHMM  string `json:"allow_entry_after_hhmm,omitempty"`
	AllowEntryBeforeHHMM string `json:"allow_entry_before_hhmm,omitempty"`
	ForceExitAtHHMM      string `json:"force_exit_at_hhmm,omitempty"`
	AllowOvernight       *bool  `json:"allow_overnight,omitempty"`
	Note                 string `json:"note,omitempty"`
}

type parsedStrategyFile struct {
	Raw                   map[string]any
	Doc                   strategyFileDoc
	YAML                  string
	StorageID             string
	ResponseID            string
	Name                  string
	Description           string
	Category              string
	Tags                  []string
	Params                []strategyParam
	StrategyVersion       int
	BuilderMode           string
	ParamGroupCount       int
	StateVariableCount    int
	GraphSummary          *strategyGraphSummary
	RecommendedTimeframe  string
	WatchBotDefaults      *strategyWatchBotDefaults
	RiskDefaults          *strategyRiskDefaults
	ExecutionCostDefaults *strategyExecutionCostDefaults
	Path                  string
}

type strategyGraphSummary struct {
	EntryTrigger             string   `json:"entry_trigger,omitempty"`
	EntrypointCount          int      `json:"entrypoint_count"`
	NodeCount                int      `json:"node_count"`
	EdgeCount                int      `json:"edge_count"`
	TriggerCount             int      `json:"trigger_count"`
	IndicatorCount           int      `json:"indicator_count"`
	ConditionCount           int      `json:"condition_count"`
	StateCount               int      `json:"state_count"`
	ActionCount              int      `json:"action_count"`
	RiskCount                int      `json:"risk_count"`
	FlowCount                int      `json:"flow_count"`
	ExpressionConditionCount int      `json:"expression_condition_count"`
	StateWriteCount          int      `json:"state_write_count"`
	LoopEdgeCount            int      `json:"loop_edge_count"`
	EntryTriggers            []string `json:"entry_triggers,omitempty"`
}

type strategyRiskDefaults struct {
	// LegacyKeyRemoved is set (alone) when the document still carries a risk key
	// removed in contract 1.2; the other defaults are not projected from it.
	LegacyKeyRemoved string   `json:"legacy_key_removed,omitempty"`
	StopLossPct      *float64 `json:"stop_loss_pct,omitempty"`
	// StopLossBasis is risk.stop_loss.basis (entry_pct | equity_pct); empty = entry_pct.
	StopLossBasis                   string                             `json:"stop_loss_basis,omitempty"`
	TakeProfitPct                   *float64                           `json:"take_profit_pct,omitempty"`
	TrailingStopPct                 *float64                           `json:"trailing_stop_pct,omitempty"`
	TrailingStopBullPct             *float64                           `json:"trailing_stop_bull_pct,omitempty"`
	TrailingStopActivationProfitPct *float64                           `json:"trailing_stop_activation_profit_pct,omitempty"`
	TimeStop                        *strategyRiskTimeStopDefaults      `json:"time_stop,omitempty"`
	EntryWindow                     *strategyRiskEntryWindowDefaults   `json:"entry_window,omitempty"`
	ProfitProtect                   *strategyRiskProfitProtectDefaults `json:"profit_protect,omitempty"`
	RegimeGuard                     *strategyRiskRegimeGuardDefaults   `json:"regime_guard,omitempty"`
	MaxDailyBuysPerSymbol           *int                               `json:"max_daily_buys_per_symbol,omitempty"`
}

type strategyRiskTimeStopDefaults struct {
	ForceExitAtHHMM string `json:"force_exit_at_hhmm,omitempty"`
}

type strategyRiskEntryWindowDefaults struct {
	AllowEntryAfterHHMM  string `json:"allow_entry_after_hhmm,omitempty"`
	AllowEntryBeforeHHMM string `json:"allow_entry_before_hhmm,omitempty"`
	AllowOvernight       *bool  `json:"allow_overnight,omitempty"`
}

type strategyRiskProfitProtectDefaults struct {
	ActivationProfitPct *float64 `json:"activation_profit_pct,omitempty"`
	ProtectProfitPct    *float64 `json:"protect_profit_pct,omitempty"`
}

type strategyRiskRegimeGuardDefaults struct {
	BullFloor        *float64 `json:"bull_floor,omitempty"`
	RegimeLookback   *int     `json:"regime_lookback,omitempty"`
	RSIPeriod        *int     `json:"rsi_period,omitempty"`
	TrendPeriod      *int     `json:"trend_period,omitempty"`
	BullSellFraction *float64 `json:"bull_sell_fraction,omitempty"`
}

type strategyExecutionCostDefaults struct {
	CommissionRatePct *float64 `json:"commission_rate_pct,omitempty"`
	TaxRatePct        *float64 `json:"tax_rate_pct,omitempty"`
	SlippageRatePct   *float64 `json:"slippage_rate_pct,omitempty"`
}

func isCustomStrategyID(id string) bool {
	return strings.HasPrefix(id, "custom_") || strings.HasPrefix(id, "custom:")
}

func strategyResponseID(id string) string {
	if strings.HasPrefix(id, "custom_") {
		return "custom:" + strings.TrimPrefix(id, "custom_")
	}
	return id
}

func strategyStorageIDs(id string) []string {
	id = strings.TrimSpace(id)
	if id == "" {
		return nil
	}
	out := []string{id}
	if strings.HasPrefix(id, "custom:") {
		out = append(out, "custom_"+strings.TrimPrefix(id, "custom:"))
	}
	if strings.HasPrefix(id, "custom_") {
		out = append(out, "custom:"+strings.TrimPrefix(id, "custom_"))
	}
	return slicesCompactStrings(out)
}

func slicesCompactStrings(items []string) []string {
	seen := map[string]struct{}{}
	out := make([]string, 0, len(items))
	for _, item := range items {
		if item == "" {
			continue
		}
		if _, ok := seen[item]; ok {
			continue
		}
		seen[item] = struct{}{}
		out = append(out, item)
	}
	return out
}

func parseStrategyFile(path string) (parsedStrategyFile, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return parsedStrategyFile{}, err
	}
	return parseStrategyBytes(raw, path)
}

// parseStrategyBytes parses strategy YAML already held in memory. path is only
// used for the StorageID fallback (basename minus extension when strategy.id is
// absent) and the returned Path field; no file is read or written.
func parseStrategyBytes(raw []byte, path string) (parsedStrategyFile, error) {
	var doc strategyFileDoc
	if err := yaml.Unmarshal(raw, &doc); err != nil {
		return parsedStrategyFile{}, err
	}
	var rawDoc map[string]any
	if err := yaml.Unmarshal(raw, &rawDoc); err != nil {
		return parsedStrategyFile{}, err
	}

	storageID := strings.TrimSpace(doc.Strategy.ID)
	if storageID == "" {
		storageID = strings.TrimSuffix(filepath.Base(path), ".kis.yaml")
		storageID = strings.TrimSuffix(storageID, ".yaml")
	}
	name := strings.TrimSpace(doc.Metadata.Name)
	if name == "" {
		name = strategyResponseID(storageID)
	}

	return parsedStrategyFile{
		Raw:                   rawDoc,
		Doc:                   doc,
		YAML:                  string(raw),
		StorageID:             storageID,
		ResponseID:            strategyResponseID(storageID),
		Name:                  name,
		Description:           strings.TrimSpace(doc.Metadata.Description),
		Category:              strings.TrimSpace(doc.Strategy.Category),
		Tags:                  append([]string{}, doc.Metadata.Tags...),
		Params:                normalizeStrategyParams(doc.Strategy.Params),
		StrategyVersion:       doc.Strategy.Version,
		BuilderMode:           strings.TrimSpace(doc.Strategy.BuilderMode),
		ParamGroupCount:       countStrategyParamGroups(doc.Strategy.ParamGroups),
		StateVariableCount:    len(doc.Strategy.State.Variables),
		GraphSummary:          normalizeStrategyGraphSummary(doc.Strategy.Graph),
		RecommendedTimeframe:  strings.TrimSpace(doc.WatchBot.SignalTimeframe),
		WatchBotDefaults:      normalizeStrategyWatchBotDefaults(doc.WatchBot),
		RiskDefaults:          normalizeStrategyRiskDefaults(rawDoc["risk"]),
		ExecutionCostDefaults: normalizeStrategyExecutionCostDefaults(doc.WatchBot),
		Path:                  filepath.Base(path),
	}, nil
}

func normalizeStrategyWatchBotDefaults(src strategyFileWatchBot) *strategyWatchBotDefaults {
	out := &strategyWatchBotDefaults{
		AllowEntryAfterHHMM:  strings.TrimSpace(src.TimeWindow.AllowEntryAfterHHMM),
		AllowEntryBeforeHHMM: strings.TrimSpace(src.TimeWindow.AllowEntryBeforeHHMM),
		ForceExitAtHHMM:      strings.TrimSpace(src.TimeWindow.ForceExitAtHHMM),
		AllowOvernight:       src.TimeWindow.AllowOvernight,
		Note:                 strings.TrimSpace(src.Note),
	}
	if out.AllowEntryAfterHHMM == "" &&
		out.AllowEntryBeforeHHMM == "" &&
		out.ForceExitAtHHMM == "" &&
		out.AllowOvernight == nil &&
		out.Note == "" {
		return nil
	}
	return out
}

func countStrategyParamGroups(raw any) int {
	switch typed := raw.(type) {
	case []any:
		return len(typed)
	case map[string]any:
		return len(typed)
	default:
		return 0
	}
}

func normalizeStrategyGraphSummary(graph strategyFileGraph) *strategyGraphSummary {
	if len(graph.Nodes) == 0 && len(graph.Edges) == 0 && len(graph.EntryPoints) == 0 && strings.TrimSpace(graph.EntryTrigger) == "" {
		return nil
	}
	summary := &strategyGraphSummary{
		EntryTrigger:    strings.TrimSpace(graph.EntryTrigger),
		EntrypointCount: len(graph.EntryPoints),
		NodeCount:       len(graph.Nodes),
		EdgeCount:       len(graph.Edges),
	}
	seenTriggers := map[string]struct{}{}
	for _, entrypoint := range graph.EntryPoints {
		trigger := strings.TrimSpace(entrypoint.Trigger)
		if trigger == "" {
			continue
		}
		if _, exists := seenTriggers[trigger]; exists {
			continue
		}
		seenTriggers[trigger] = struct{}{}
		summary.EntryTriggers = append(summary.EntryTriggers, trigger)
	}
	if summary.EntryTrigger == "" && len(summary.EntryTriggers) > 0 {
		summary.EntryTrigger = summary.EntryTriggers[0]
	}
	if len(summary.EntryTriggers) == 0 && summary.EntryTrigger != "" {
		summary.EntryTriggers = []string{summary.EntryTrigger}
	}
	for _, node := range graph.Nodes {
		switch strings.TrimSpace(node.Kind) {
		case "trigger":
			summary.TriggerCount++
		case "indicator":
			summary.IndicatorCount++
		case "condition":
			summary.ConditionCount++
			if strings.TrimSpace(asString(node.Data["mode"])) == "expression" {
				summary.ExpressionConditionCount++
			}
		case "state":
			summary.StateCount++
			if strings.TrimSpace(asString(node.Data["state_action"])) == "write" {
				summary.StateWriteCount++
			}
		case "action":
			summary.ActionCount++
		case "risk":
			summary.RiskCount++
		case "flow":
			summary.FlowCount++
		}
	}
	for _, edge := range graph.Edges {
		if strings.TrimSpace(edge.Branch) == "loop" {
			summary.LoopEdgeCount++
		}
	}
	return summary
}

func normalizeStrategyExecutionCostDefaults(src strategyFileWatchBot) *strategyExecutionCostDefaults {
	out := &strategyExecutionCostDefaults{
		CommissionRatePct: src.ExecutionCosts.CommissionRatePct,
		TaxRatePct:        src.ExecutionCosts.TaxRatePct,
		SlippageRatePct:   src.ExecutionCosts.SlippageRatePct,
	}
	if out.CommissionRatePct == nil &&
		out.TaxRatePct == nil &&
		out.SlippageRatePct == nil {
		return nil
	}
	return out
}

// legacyRiskKeyPaths is contract 1.2 legacy_risk_key_rejection (same order).
var legacyRiskKeyPaths = [][2]string{
	{"adaptive_exit", ""},
	{"regime_guard", "inhibit_exit_when_bull"},
	{"regime_guard", "overheat_rsi"},
}

func legacyRiskKeyRemoved(root map[string]any) string {
	for _, path := range legacyRiskKeyPaths {
		value, ok := root[path[0]]
		if !ok {
			continue
		}
		if path[1] == "" {
			return "RISK_LEGACY_KEY_REMOVED: risk." + path[0]
		}
		if block, isMap := value.(map[string]any); isMap {
			if _, has := block[path[1]]; has {
				return "RISK_LEGACY_KEY_REMOVED: risk." + path[0] + "." + path[1]
			}
		}
	}
	return ""
}

func normalizeStrategyRiskDefaults(raw any) *strategyRiskDefaults {
	root, ok := raw.(map[string]any)
	if !ok {
		return nil
	}
	if removed := legacyRiskKeyRemoved(root); removed != "" {
		// 1.2 never converts removed keys; the document is rejected by every
		// execution path, so it must not seed job defaults either.
		return &strategyRiskDefaults{LegacyKeyRemoved: removed}
	}
	trailing := extractRiskBlock(root["trailing_stop"])
	out := &strategyRiskDefaults{
		StopLossPct:           extractRiskPercent(root["stop_loss"]),
		TakeProfitPct:         extractRiskPercent(root["take_profit"]),
		TrailingStopPct:       extractRiskPercent(root["trailing_stop"]),
		TimeStop:              extractRiskTimeStop(root["time_stop"]),
		EntryWindow:           extractRiskEntryWindow(root["entry_window"]),
		ProfitProtect:         extractRiskProfitProtect(root["profit_protect"]),
		RegimeGuard:           extractRiskRegimeGuard(root["regime_guard"]),
		MaxDailyBuysPerSymbol: extractIntValue(root["max_daily_buys_per_symbol"]),
	}
	if block := extractRiskBlock(root["stop_loss"]); block != nil {
		out.StopLossBasis = extractStringValue(block["basis"])
	}
	if trailing != nil {
		out.TrailingStopBullPct = extractFloatValue(trailing["bull_percent"])
		out.TrailingStopActivationProfitPct = extractFloatValue(trailing["activation_profit_pct"])
	}
	if out.StopLossPct == nil &&
		out.TakeProfitPct == nil &&
		out.TrailingStopPct == nil &&
		out.TrailingStopBullPct == nil &&
		out.TrailingStopActivationProfitPct == nil &&
		out.TimeStop == nil &&
		out.EntryWindow == nil &&
		out.ProfitProtect == nil &&
		out.RegimeGuard == nil &&
		out.MaxDailyBuysPerSymbol == nil {
		return nil
	}
	return out
}

func extractRiskPercent(raw any) *float64 {
	block := extractRiskBlock(raw)
	if block == nil {
		return nil
	}
	return extractFloatValue(block["percent"])
}

func extractRiskBlock(raw any) map[string]any {
	block, ok := raw.(map[string]any)
	if !ok {
		return nil
	}
	enabled, _ := block["enabled"].(bool)
	if !enabled {
		return nil
	}
	return block
}

func extractStringValue(raw any) string {
	typed, ok := raw.(string)
	if !ok {
		return ""
	}
	return strings.TrimSpace(typed)
}

func extractBoolValue(raw any) *bool {
	typed, ok := raw.(bool)
	if !ok {
		return nil
	}
	return &typed
}

func extractFloatValue(raw any) *float64 {
	switch typed := raw.(type) {
	case float64:
		return &typed
	case int:
		asFloat := float64(typed)
		return &asFloat
	default:
		return nil
	}
}

func extractRiskTimeStop(raw any) *strategyRiskTimeStopDefaults {
	block := extractRiskBlock(raw)
	if block == nil {
		return nil
	}
	out := &strategyRiskTimeStopDefaults{
		ForceExitAtHHMM: extractStringValue(block["force_exit_at_hhmm"]),
	}
	if out.ForceExitAtHHMM == "" {
		return nil
	}
	return out
}

func extractRiskEntryWindow(raw any) *strategyRiskEntryWindowDefaults {
	block := extractRiskBlock(raw)
	if block == nil {
		return nil
	}
	out := &strategyRiskEntryWindowDefaults{
		AllowEntryAfterHHMM:  extractStringValue(block["allow_entry_after_hhmm"]),
		AllowEntryBeforeHHMM: extractStringValue(block["allow_entry_before_hhmm"]),
		AllowOvernight:       extractBoolValue(block["allow_overnight"]),
	}
	if out.AllowEntryAfterHHMM == "" &&
		out.AllowEntryBeforeHHMM == "" &&
		out.AllowOvernight == nil {
		return nil
	}
	return out
}

// extractIntValue: contract 1.2 「정수」 = integral finite number (5 and 5.0 alike;
// yaml.v3 decodes 5.0 as float64). Fractional, non-finite or out-of-range values
// are not truncated into an int.
func extractIntValue(raw any) *int {
	switch typed := raw.(type) {
	case int:
		return &typed
	case float64:
		if math.IsInf(typed, 0) || math.IsNaN(typed) || math.Trunc(typed) != typed ||
			typed < math.MinInt64 || typed >= math.MaxInt64 {
			return nil
		}
		asInt := int(typed)
		return &asInt
	default:
		return nil
	}
}

func extractRiskProfitProtect(raw any) *strategyRiskProfitProtectDefaults {
	block := extractRiskBlock(raw)
	if block == nil {
		return nil
	}
	out := &strategyRiskProfitProtectDefaults{
		ActivationProfitPct: extractFloatValue(block["activation_profit_pct"]),
		ProtectProfitPct:    extractFloatValue(block["protect_profit_pct"]),
	}
	if out.ActivationProfitPct == nil && out.ProtectProfitPct == nil {
		return nil
	}
	return out
}

func extractRiskRegimeGuard(raw any) *strategyRiskRegimeGuardDefaults {
	block := extractRiskBlock(raw)
	if block == nil {
		return nil
	}
	out := &strategyRiskRegimeGuardDefaults{
		BullFloor:        extractFloatValue(block["bull_floor"]),
		RegimeLookback:   extractIntValue(block["regime_lookback"]),
		RSIPeriod:        extractIntValue(block["rsi_period"]),
		TrendPeriod:      extractIntValue(block["trend_period"]),
		BullSellFraction: extractFloatValue(block["bull_sell_fraction"]),
	}
	if out.BullFloor == nil && out.RegimeLookback == nil && out.RSIPeriod == nil &&
		out.TrendPeriod == nil && out.BullSellFraction == nil {
		return nil
	}
	return out
}

func strategyCategoryList(items []strategyMeta) []fiber.Map {
	seen := map[string]struct{}{}
	out := make([]fiber.Map, 0, len(items))
	for _, item := range items {
		category := strings.TrimSpace(item.Category)
		if category == "" {
			continue
		}
		if _, ok := seen[category]; ok {
			continue
		}
		seen[category] = struct{}{}
		name := strategyCategoryLabels[category]
		if name == "" {
			name = category
		}
		out = append(out, fiber.Map{
			"id":   category,
			"name": name,
		})
	}
	sort.Slice(out, func(i, j int) bool {
		return asString(out[i]["id"]) < asString(out[j]["id"])
	})
	return out
}
