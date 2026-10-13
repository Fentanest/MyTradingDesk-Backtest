// Raw tax evidence records selected existing broker fields without interpreting
// tax eligibility, units, or effective dates. Trim/float conversion and copying
// arbitrary invalid JSON values are rejected: neither preserves this boundary.
// This evidence belongs only to product responses and daily_full transactions,
// never the durable valuation snapshot or public portfolio page.
package portfolio

import "time"

type RawTaxEvidence struct {
	Provider   string     `json:"provider"`
	Selector   string     `json:"selector"`
	Field      string     `json:"field"`
	Presence   string     `json:"presence"`
	RawValue   *string    `json:"raw_value"`
	ObservedAt time.Time  `json:"observed_at"`
	BasisAt    *time.Time `json:"basis_at"`
	UnitStatus string     `json:"unit_status"`
}

func PreserveRawTaxEvidence(provider, selector, field string, row map[string]any, receivedAt time.Time) *RawTaxEvidence {
	evidence := &RawTaxEvidence{Provider: provider, Selector: selector, Field: field,
		Presence: "missing", ObservedAt: receivedAt.UTC(), UnitStatus: "unknown"}
	value, present := row[field]
	if !present {
		return evidence
	}
	if value == nil {
		evidence.Presence = "null"
	} else if raw, ok := value.(string); ok {
		evidence.Presence, evidence.RawValue = "string", &raw
	} else {
		evidence.Presence = "invalid_type"
	}
	return evidence
}
