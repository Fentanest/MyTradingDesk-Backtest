package orderguard

import "encoding/json"

// LSPreparation traverses only the authenticated internal boundary. Body has
// InptPwd and must never be copied into public preview/log/error surfaces.
type LSPreparation struct {
	Draft Draft           `json:"draft"`
	TR    string          `json:"tr"`
	Body  json.RawMessage `json:"body"`
}
