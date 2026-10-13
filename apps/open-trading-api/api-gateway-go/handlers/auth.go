package handlers

import (
	"strings"

	"github.com/gofiber/fiber/v2"
)

// RegisterAuth wires /api/auth/* endpoints.
func RegisterAuth(g fiber.Router, d *Deps) {
	g.Get("/status", func(c *fiber.Ctx) error {
		u := user(c)
		m := d.Auth.ActiveMode(u, mode(c))
		ok, exp := d.Auth.Status(u, m)
		return c.JSON(authResponse(d, u, m, ok, exp, "", "success"))
	})

	g.Post("/login", func(c *fiber.Ctx) error {
		traceID := ensureMutationTraceID(c)
		var body struct {
			Mode string `json:"mode"`
		}
		_ = c.BodyParser(&body)
		m := body.Mode
		if m == "" {
			m = mode(c)
		}
		if normalizeAuthMode(m) == "" {
			return errJSON(c, fiber.StatusBadRequest, "broker paper mode is disabled; mode must be prod")
		}
		u := user(c)
		token, err := d.Auth.Token(manualKISContext(c), u, m)
		if err != nil {
			recordWriteAudit(d, writeAuditEvent{
				TraceID:    traceID,
				Category:   "auth",
				Operation:  "login",
				UserID:     u,
				Mode:       m,
				Route:      c.Path(),
				Outcome:    "error",
				StatusCode: fiber.StatusUnauthorized,
				Message:    err.Error(),
				Request: mutationAuditRequestSnapshot(map[string]any{
					"mode": m,
				}),
			})
			return authErrJSON(c, fiber.StatusUnauthorized, err)
		}
		d.Auth.SetActiveMode(u, m)
		ok, exp := d.Auth.Status(u, m)
		resp := authResponse(d, u, m, ok && token != "", exp, "", "success")
		resp["token_issued"] = token != ""
		recordWriteAudit(d, writeAuditEvent{
			TraceID:    traceID,
			Category:   "auth",
			Operation:  "login",
			UserID:     u,
			Mode:       m,
			Route:      c.Path(),
			Outcome:    "success",
			StatusCode: fiber.StatusOK,
			Details: map[string]any{
				"token_issued": token != "",
			},
			Request: mutationAuditRequestSnapshot(map[string]any{
				"mode": m,
			}),
			Response: map[string]any{
				"token_issued": token != "",
				"trace_id":     traceID,
			},
		})
		return c.JSON(resp)
	})

	g.Post("/logout", func(c *fiber.Ctx) error {
		d.Auth.Logout(user(c))
		resp := authResponse(d, user(c), "prod", false, "", "로그아웃되었습니다", "success")
		return c.JSON(resp)
	})

	g.Post("/switch-mode", func(c *fiber.Ctx) error {
		traceID := ensureMutationTraceID(c)
		var body struct {
			Mode string `json:"mode"`
		}
		if err := c.BodyParser(&body); err != nil || body.Mode == "" {
			return errJSON(c, fiber.StatusBadRequest, "mode required")
		}
		u := user(c)
		targetMode := normalizeAuthMode(body.Mode)
		if targetMode == "" {
			return errJSON(c, fiber.StatusBadRequest, "broker paper mode is disabled; mode must be prod")
		}
		currentMode := d.Auth.ActiveMode(u, mode(c))
		if currentMode == targetMode {
			ok, exp := d.Auth.Status(u, currentMode)
			return c.JSON(authResponse(d, u, currentMode, ok, exp, "이미 해당 모드입니다", "success"))
		}
		if remaining := d.Auth.CooldownRemaining(u); remaining > 0 {
			ok, exp := d.Auth.Status(u, currentMode)
			resp := authResponse(d, u, currentMode, ok, exp, "모드 전환 쿨다운이 남아 있습니다", "error")
			resp["cooldown_remaining"] = remaining
			recordWriteAudit(d, writeAuditEvent{
				TraceID:    traceID,
				Category:   "auth",
				Operation:  "switch_mode",
				UserID:     u,
				Mode:       targetMode,
				Route:      c.Path(),
				Outcome:    "error",
				StatusCode: fiber.StatusOK,
				Message:    "모드 전환 쿨다운이 남아 있습니다",
				Details: map[string]any{
					"cooldown_remaining": remaining,
				},
				Request: mutationAuditRequestSnapshot(map[string]any{
					"mode": targetMode,
				}),
			})
			return c.JSON(resp)
		}
		if _, err := d.Auth.Token(manualKISContext(c), u, targetMode); err != nil {
			recordWriteAudit(d, writeAuditEvent{
				TraceID:    traceID,
				Category:   "auth",
				Operation:  "switch_mode",
				UserID:     u,
				Mode:       targetMode,
				Route:      c.Path(),
				Outcome:    "error",
				StatusCode: fiber.StatusUnauthorized,
				Message:    err.Error(),
				Request: mutationAuditRequestSnapshot(map[string]any{
					"mode": targetMode,
				}),
			})
			return authErrJSON(c, fiber.StatusUnauthorized, err)
		}
		d.Auth.RecordModeSwitch(u, targetMode)
		ok, exp := d.Auth.Status(u, targetMode)
		recordWriteAudit(d, writeAuditEvent{
			TraceID:    traceID,
			Category:   "auth",
			Operation:  "switch_mode",
			UserID:     u,
			Mode:       targetMode,
			Route:      c.Path(),
			Outcome:    "success",
			StatusCode: fiber.StatusOK,
			Request: mutationAuditRequestSnapshot(map[string]any{
				"mode": targetMode,
			}),
			Response: map[string]any{
				"trace_id": traceID,
			},
		})
		return c.JSON(authResponse(d, u, targetMode, ok, exp, "모드가 전환되었습니다", "success"))
	})

	// Convenience: raw token endpoint kept for compatibility with existing scripts.
	g.Get("/token", func(c *fiber.Ctx) error {
		traceID := ensureMutationTraceID(c)
		token, err := d.Auth.Token(manualKISContext(c), user(c), mode(c))
		if err != nil {
			recordWriteAudit(d, writeAuditEvent{
				TraceID:    traceID,
				Category:   "auth",
				Operation:  "token",
				UserID:     user(c),
				Mode:       mode(c),
				Route:      c.Path(),
				Outcome:    "error",
				StatusCode: fiber.StatusUnauthorized,
				Message:    err.Error(),
				Request: mutationAuditRequestSnapshot(map[string]any{
					"mode": mode(c),
				}),
			})
			return authErrJSON(c, fiber.StatusUnauthorized, err)
		}
		recordWriteAudit(d, writeAuditEvent{
			TraceID:    traceID,
			Category:   "auth",
			Operation:  "token",
			UserID:     user(c),
			Mode:       mode(c),
			Route:      c.Path(),
			Outcome:    "success",
			StatusCode: fiber.StatusOK,
			Request: mutationAuditRequestSnapshot(map[string]any{
				"mode": mode(c),
			}),
			Response: map[string]any{
				"trace_id": traceID,
			},
		})
		return c.JSON(fiber.Map{
			"status":       "success",
			"mode":         mode(c),
			"access_token": token,
		})
	})
}

func authResponse(d *Deps, userID, mode string, authenticated bool, expiresAt, message, status string) fiber.Map {
	mode = normalizeAuthMode(mode)
	account := ""
	htsID := ""
	if cfg := d.Auth.Config(); cfg != nil {
		account, _ = acctNumbers(cfg, mode)
		htsID = cfg.MyHtsId
	}
	return fiber.Map{
		"status":             status,
		"authenticated":      authenticated,
		"mode":               mode,
		"mode_display":       modeDisplay(mode),
		"user_id":            userID,
		"hts_id":             htsID,
		"account":            account,
		"can_switch_mode":    d.Auth.CanSwitchMode(userID),
		"cooldown_remaining": d.Auth.CooldownRemaining(userID),
		"expires_at":         expiresAt,
		"message":            message,
	}
}

func normalizeAuthMode(mode string) string {
	if strings.EqualFold(strings.TrimSpace(mode), "prod") {
		return "prod"
	}
	return ""
}

func modeDisplay(mode string) string {
	if normalizeAuthMode(mode) == "prod" {
		return "실전투자"
	}
	return "지원하지 않는 모드"
}
