// Package orderguard owns N18 admission and final-wire policy. A policy failure
// closes domestic mutations, while verified cancellations retain their existing
// checks. Session/slot calendars are intentionally not policy inputs: modifying
// their historical meaning or routing blocked orders to NXT was rejected.
package orderguard

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"time"
)

type Operation string

const (
	New      Operation = "new"
	Increase Operation = "increase"
	Revise   Operation = "revise"
	Protect  Operation = "protect"
	Reserve  Operation = "reserve"
	Cancel   Operation = "cancel"
	Read     Operation = "read"
)

type Market string

const (
	Domestic Market = "kr"
	Foreign  Market = "foreign"
	Unknown  Market = "unknown"
)

type Denial struct {
	Code           string `json:"code"`
	Message        string `json:"message"`
	PolicyRevision string `json:"policy_revision"`
	Sent           bool   `json:"sent"`
}

func (d *Denial) Error() string { return d.Code + ": " + d.Message }
func Invalid() error {
	return &Denial{Code: "n18_invalid_order_command", Message: "주문 시장·작업·최종 요청을 확인할 수 없어 전송하지 않았습니다"}
}

type Policy struct {
	Revision  string
	Supported bool
}
type policyDocument struct {
	Version     int      `json:"version"`
	Timezone    string   `json:"timezone"`
	Effective   string   `json:"effective_start"`
	Start       string   `json:"start"`
	End         string   `json:"end"`
	Operations  []string `json:"operations"`
	Venues      []string `json:"venues"`
	MaxSeconds  int      `json:"supervised_max_seconds"`
	MaxAttempts int      `json:"supervised_max_attempts"`
}

func ParsePolicy(raw []byte) Policy {
	sum := sha256.Sum256(raw)
	p := Policy{Revision: hex.EncodeToString(sum[:])}
	var v policyDocument
	if StrictDecode(raw, &v) != nil {
		return p
	}
	p.Supported = v.Version == 1 && v.Timezone == "Asia/Seoul" && v.Effective == "2026-09-14" && v.Start == "16:00:00" && v.End == "20:00:00" && v.MaxSeconds == 60 && v.MaxAttempts == 1 && equalTokens(v.Operations, []string{"new", "increase", "revise", "protect", "reserve"}) && equalTokens(v.Venues, []string{"KRX", "NXT", "SOR"})
	return p
}
func equalTokens(actual, expected []string) bool {
	if len(actual) != len(expected) {
		return false
	}
	for i := range actual {
		if actual[i] != expected[i] {
			return false
		}
	}
	return true
}
func LoadPolicy(path string) Policy {
	raw, err := os.ReadFile(path)
	if err != nil {
		return Policy{}
	}
	return ParsePolicy(raw)
}

var defaultOnce sync.Once
var defaultPolicy Policy

func DefaultPolicy() Policy {
	defaultOnce.Do(func() {
		path := os.Getenv("TEMPORARY_ORDER_POLICY_FILE")
		if path != "" {
			defaultPolicy = LoadPolicy(path)
			return
		}
		// Packaged location first; ancestor lookup only supports repository tooling.
		if _, err := os.Stat("/app/contracts/temporary-order-policy.json"); err == nil {
			defaultPolicy = LoadPolicy("/app/contracts/temporary-order-policy.json")
			return
		}
		dir, _ := os.Getwd()
		for i := 0; i < 8; i++ {
			path = filepath.Join(dir, "contracts/temporary-order-policy.json")
			if _, err := os.Stat(path); err == nil {
				defaultPolicy = LoadPolicy(path)
				return
			}
			dir = filepath.Dir(dir)
		}
	})
	return defaultPolicy
}
func (p Policy) Readiness() map[string]any {
	return map[string]any{"policy_revision": p.Revision, "supported": p.Supported}
}
func InEvening(now time.Time) bool {
	k := now.In(time.FixedZone("KST", 9*3600))
	return k.Format("2006-01-02") >= "2026-09-14" && k.Hour() >= 16 && k.Hour() < 20
}
func (p Policy) Check(now time.Time, market Market, operation Operation) error {
	switch operation {
	case Read, Cancel:
		return nil
	case New, Increase, Revise, Protect, Reserve:
	default:
		return Invalid()
	}
	if market == Foreign {
		return nil
	}
	if market != Domestic {
		if !p.Supported || InEvening(now) {
			return Invalid()
		}
		return nil
	}
	if !p.Supported {
		return &Denial{Code: "n18_policy_unavailable", Message: "주문 차단 정책을 검증할 수 없어 국내 주문을 전송하지 않았습니다", PolicyRevision: p.Revision}
	}
	if InEvening(now) {
		return &Denial{Code: "n18_domestic_evening_blocked", Message: "국내 저녁 주문 지원을 확인 중이므로 16시부터 20시까지 신규·정정·보호·예약 주문을 전송하지 않습니다", PolicyRevision: p.Revision}
	}
	return nil
}
func Check(m Market, o Operation) error { return DefaultPolicy().Check(time.Now().UTC(), m, o) }

// Marshal exposes the same deterministic document parser to fixture consumers.
func (p Policy) MarshalJSON() ([]byte, error) { return json.Marshal(p.Readiness()) }
