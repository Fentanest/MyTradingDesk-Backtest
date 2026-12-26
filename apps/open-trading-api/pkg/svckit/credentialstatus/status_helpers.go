package credentialstatus

import (
	"encoding/json"
	"sort"
	"strings"

	"github.com/fentanest/mytradingdesk/pkg/svckit/convutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/sanitize"
)

// StrategyParamOption describes one selectable option for a strategy parameter.
type StrategyParamOption struct {
	Value any    `yaml:"value" json:"value"`
	Label string `yaml:"label" json:"label,omitempty"`
}

// StrategyParam is the normalized API representation of a strategy parameter.
type StrategyParam struct {
	Name        string                `json:"name"`
	Label       string                `json:"label"`
	Description string                `json:"description,omitempty"`
	Type        string                `json:"type,omitempty"`
	Min         float64               `json:"min"`
	Max         float64               `json:"max"`
	Default     any                   `json:"default"`
	Step        float64               `json:"step"`
	Options     []StrategyParamOption `json:"options,omitempty"`
}

// StrategyParamDef is the raw YAML/JSON definition of a strategy parameter.
type StrategyParamDef struct {
	Default     any                   `yaml:"default"`
	Min         float64               `yaml:"min"`
	Max         float64               `yaml:"max"`
	Step        float64               `yaml:"step"`
	Type        string                `yaml:"type"`
	Label       string                `yaml:"label"`
	Description string                `yaml:"description"`
	Options     []StrategyParamOption `yaml:"options"`
}

// WorkspaceStoredStock is a persisted workspace watchlist stock entry.
type WorkspaceStoredStock struct {
	Code string `json:"code"`
	Name string `json:"name"`
}

// NormalizeStrategyParams converts a parameter definition map into a sorted
// slice of normalized StrategyParam entries.
func NormalizeStrategyParams(src map[string]StrategyParamDef) []StrategyParam {
	if len(src) == 0 {
		return []StrategyParam{}
	}
	out := make([]StrategyParam, 0, len(src))
	for name, def := range src {
		label := strings.TrimSpace(def.Label)
		if label == "" {
			label = strings.TrimSpace(def.Description)
		}
		if label == "" {
			label = name
		}
		step := def.Step
		if step == 0 {
			if strings.EqualFold(def.Type, "float") {
				step = 0.1
			} else {
				step = 1
			}
		}
		out = append(out, StrategyParam{
			Name:        name,
			Label:       label,
			Description: strings.TrimSpace(def.Description),
			Type:        strings.TrimSpace(def.Type),
			Min:         def.Min,
			Max:         def.Max,
			Default:     def.Default,
			Step:        step,
			Options:     def.Options,
		})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out
}

// NormalizeWorkspaceStocks trims, filters blanks, and case-insensitively
// deduplicates workspace stock entries while backfilling missing names.
func NormalizeWorkspaceStocks(entries []WorkspaceStoredStock) []WorkspaceStoredStock {
	if len(entries) == 0 {
		return []WorkspaceStoredStock{}
	}
	out := make([]WorkspaceStoredStock, 0, len(entries))
	indexByCode := make(map[string]int, len(entries))
	for _, item := range entries {
		item.Code = strings.TrimSpace(item.Code)
		item.Name = strings.TrimSpace(item.Name)
		if item.Code == "" {
			continue
		}
		key := strings.ToUpper(item.Code)
		if idx, ok := indexByCode[key]; ok {
			if out[idx].Name == "" && item.Name != "" {
				out[idx].Name = item.Name
			}
			continue
		}
		indexByCode[key] = len(out)
		out = append(out, item)
	}
	return out
}

// CloneJSONMap deep-clones a JSON-compatible map via marshal/unmarshal.
func CloneJSONMap(value map[string]any) map[string]any {
	body, _ := json.Marshal(value)
	clone := map[string]any{}
	_ = json.Unmarshal(body, &clone)
	return clone
}

// NormalizedHealthStatus normalizes a service probe HTTP status and payload
// status field into a canonical health state.
func NormalizedHealthStatus(statusCode int, payload map[string]any) string {
	if statusCode < 200 || statusCode >= 300 {
		return "unhealthy"
	}
	value := strings.ToLower(strings.TrimSpace(convutil.StringValue(payload["status"])))
	switch value {
	case "", "ok", "ready", "healthy", "live":
		return "healthy"
	default:
		return value
	}
}

// CredentialPayloadItems extracts and sanitizes credential status entries from
// a downstream service status payload.
func CredentialPayloadItems(payload map[string]any) []map[string]any {
	items := make([]map[string]any, 0)
	for _, raw := range convutil.AsArray(payload["credentials"]) {
		item := SanitizedCredentialItem(convutil.AsMap(raw))
		if item["id"] != "" && item["owner"] != "" {
			items = append(items, item)
		}
	}
	return items
}

// SanitizedCredentialItem builds a secret-safe credential status map with
// sanitized identifiers, timestamps, and masked configuration indicator.
func SanitizedCredentialItem(raw map[string]any) map[string]any {
	configured, _ := raw["configured"].(bool)
	item := map[string]any{
		"id":                   sanitize.SafeIdentifier(convutil.StringValue(raw["id"])),
		"owner":                sanitize.SafeIdentifier(convutil.StringValue(raw["owner"])),
		"credential_kind":      sanitize.SafeIdentifier(convutil.StringValue(raw["credential_kind"])),
		"configured":           configured,
		"masked_value":         "",
		"last_operation_class": sanitize.SafeIdentifier(convutil.StringValue(raw["last_operation_class"])),
		"last_result_class":    sanitize.SafeIdentifier(convutil.StringValue(raw["last_result_class"])),
	}
	if configured {
		item["masked_value"] = "••••"
	}
	for _, key := range []string{"last_observed_at", "last_success_at", "last_failure_at"} {
		item[key] = sanitize.Timestamp(convutil.StringValue(raw[key]))
	}
	return item
}

// AsNonNegativeInt converts float64, int, or json.Number to a non-negative int.
func AsNonNegativeInt(value any) (int, bool) {
	switch typed := value.(type) {
	case float64:
		if typed >= 0 && typed <= 1<<53 {
			return int(typed), true
		}
	case int:
		if typed >= 0 {
			return typed, true
		}
	case json.Number:
		if parsed, err := typed.Int64(); err == nil && parsed >= 0 {
			return int(parsed), true
		}
	}
	return 0, false
}
