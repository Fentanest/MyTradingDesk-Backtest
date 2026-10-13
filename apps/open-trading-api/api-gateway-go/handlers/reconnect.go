package handlers

import (
	"context"
	"log"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

// Daily pre-open reconnect of the non-KIS broker APIs (Kiwoom / LS / Toss): it
// proactively re-issues each broker's OAuth token before the open so the trading
// day starts on a fresh token instead of a stale/near-expiry cache. KIS is
// excluded — it self-manages its token (auth.Manager invalidates + retries on
// expiry).
//
// Schedule env is shared with ls-market-feed so one knob controls all non-KIS
// reconnects: BROKER_RECONNECT_AT (KST "HH:MM", default 07:55) /
// BROKER_RECONNECT_ENABLED (default true).

const defaultBrokerReconnectAt = "07:55"

// brokerReconnector is satisfied by the kiwoom/ls/toss clients.
type brokerReconnector interface {
	Available(profile string) bool
	Reconnect(ctx context.Context, profile string) error
}

func brokerReconnectEnabled() bool {
	switch strings.ToLower(strings.TrimSpace(os.Getenv("BROKER_RECONNECT_ENABLED"))) {
	case "":
		return true
	case "1", "true", "yes", "on":
		return true
	default:
		return false
	}
}

func brokerReconnectAt() string {
	if v := strings.TrimSpace(os.Getenv("BROKER_RECONNECT_AT")); v != "" {
		return v
	}
	return defaultBrokerReconnectAt
}

func parseHHMM(s string) (int, int, bool) {
	parts := strings.SplitN(strings.TrimSpace(s), ":", 2)
	if len(parts) != 2 {
		return 0, 0, false
	}
	hh, err1 := strconv.Atoi(strings.TrimSpace(parts[0]))
	mm, err2 := strconv.Atoi(strings.TrimSpace(parts[1]))
	if err1 != nil || err2 != nil || hh < 0 || hh > 23 || mm < 0 || mm > 59 {
		return 0, 0, false
	}
	return hh, mm, true
}

type namedBroker struct {
	name   string
	client brokerReconnector
}

func brokerTargets(d *Deps) []namedBroker {
	return []namedBroker{
		{"kiwoom", d.Kiwoom},
		{"ls", d.LS},
		{"toss", d.Toss},
	}
}

// reconnectNonKisBrokers re-issues the production token for every available
// non-KIS broker and returns a per-target ("broker:prod") result map. Paper
// iteration was removed with the mock-account runtime.
func reconnectNonKisBrokers(ctx context.Context, d *Deps) map[string]string {
	return reconnectNonKisBrokersFor(ctx, brokerTargets(d))
}

func reconnectNonKisBrokersFor(ctx context.Context, targets []namedBroker) map[string]string {
	results := map[string]string{}
	for _, t := range targets {
		if t.client == nil {
			continue
		}
		const profile = "prod"
		if !t.client.Available(profile) {
			continue
		}
		key := t.name + ":" + profile
		cctx, cancel := context.WithTimeout(ctx, 20*time.Second)
		err := t.client.Reconnect(cctx, profile)
		cancel()
		if err != nil {
			results[key] = "error: " + err.Error()
		} else {
			results[key] = "ok"
		}
	}
	return results
}

// StartBrokerReconnectScheduler launches a goroutine that fires the non-KIS broker
// reconnect daily at BROKER_RECONNECT_AT (KST). No-op when disabled or misconfigured.
func StartBrokerReconnectScheduler(d *Deps) {
	if !brokerReconnectEnabled() {
		log.Printf("broker reconnect scheduler disabled (BROKER_RECONNECT_ENABLED=false)")
		return
	}
	hh, mm, ok := parseHHMM(brokerReconnectAt())
	if !ok {
		log.Printf("invalid BROKER_RECONNECT_AT %q; broker reconnect disabled", brokerReconnectAt())
		return
	}
	go func() {
		for {
			now := time.Now().In(kstZone)
			next := time.Date(now.Year(), now.Month(), now.Day(), hh, mm, 0, 0, kstZone)
			if !next.After(now) {
				next = next.Add(24 * time.Hour)
			}
			wait := time.Until(next)
			log.Printf("broker reconnect scheduled at %02d:%02d KST (in %s)", hh, mm, wait.Truncate(time.Second))
			timer := time.NewTimer(wait)
			<-timer.C
			log.Printf("broker reconnect firing (kiwoom/ls/toss; KIS self-manages)")
			results := reconnectNonKisBrokers(context.Background(), d)
			log.Printf("broker reconnect result: %v", results)
		}
	}()
}

// RegisterBrokerReconnect exposes manual control/observability for ops:
//
//	POST /api/brokers/reconnect  → run the non-KIS broker reconnect now
//	GET  /api/brokers/reconnect  → schedule config + which profiles are available
func RegisterBrokerReconnect(g fiber.Router, d *Deps) {
	g.Post("/reconnect", func(c *fiber.Ctx) error {
		results := reconnectNonKisBrokers(c.Context(), d)
		return c.JSON(fiber.Map{
			"status":  "ok",
			"at":      brokerReconnectAt(),
			"enabled": brokerReconnectEnabled(),
			"results": results,
		})
	})
	g.Get("/reconnect", func(c *fiber.Ctx) error {
		available := map[string]bool{}
		for _, t := range brokerTargets(d) {
			if t.client == nil {
				continue
			}
			const profile = "prod"
			if t.client.Available(profile) {
				available[t.name+":"+profile] = true
			}
		}
		return c.JSON(fiber.Map{
			"at":        brokerReconnectAt(),
			"enabled":   brokerReconnectEnabled(),
			"available": available,
			"note":      "KIS는 자동 갱신이라 제외됨",
		})
	})
}
