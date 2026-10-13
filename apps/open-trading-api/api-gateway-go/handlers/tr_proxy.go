package handlers

import (
	"fmt"
	"github.com/gofiber/fiber/v2"
	"strings"
)

// TRID stores the real/paper transaction ids for a KIS route.
type TRID struct {
	Real  string
	Paper string
}

func (t TRID) ForMode(mode string) string {
	if mode == "prod" {
		if t.Real != "" {
			return t.Real
		}
		return t.Paper
	}
	if t.Paper != "" {
		return t.Paper
	}
	return t.Real
}

// ParamResolver derives a KIS query parameter value from the current request.
type ParamResolver func(*fiber.Ctx, *Deps) (string, error)

func Static(value string) ParamResolver {
	return func(*fiber.Ctx, *Deps) (string, error) {
		return value, nil
	}
}

func PathParam(name string) ParamResolver {
	return func(c *fiber.Ctx, _ *Deps) (string, error) {
		return c.Params(name), nil
	}
}

func QueryParam(name, fallback string) ParamResolver {
	return func(c *fiber.Ctx, _ *Deps) (string, error) {
		return c.Query(name, fallback), nil
	}
}

func AnyQueryParam(fallback string, names ...string) ParamResolver {
	return func(c *fiber.Ctx, _ *Deps) (string, error) {
		if value, ok := firstQueryValue(c, names...); ok {
			return value, nil
		}
		return fallback, nil
	}
}

func RequiredQueryParam(names ...string) ParamResolver {
	return func(c *fiber.Ctx, _ *Deps) (string, error) {
		if value, ok := firstQueryValue(c, names...); ok {
			return value, nil
		}
		return "", fmt.Errorf("missing required query parameter: %s", strings.Join(names, " or "))
	}
}

func ConfiguredAccountParam(names ...string) ParamResolver {
	return func(c *fiber.Ctx, d *Deps) (string, error) {
		if value, ok := firstQueryValue(c, names...); ok {
			return value, nil
		}
		cfg := d.Auth.Config()
		if cfg == nil {
			return "", fmt.Errorf("config not loaded")
		}
		acct, _ := acctNumbers(cfg, mode(c))
		if strings.TrimSpace(acct) == "" {
			return "", fmt.Errorf("account number not configured for mode=%s", mode(c))
		}
		return acct, nil
	}
}

func ConfiguredProductParam(names ...string) ParamResolver {
	return func(c *fiber.Ctx, d *Deps) (string, error) {
		if value, ok := firstQueryValue(c, names...); ok {
			return value, nil
		}
		cfg := d.Auth.Config()
		if cfg == nil {
			return "", fmt.Errorf("config not loaded")
		}
		_, prod := acctNumbers(cfg, mode(c))
		if strings.TrimSpace(prod) == "" {
			return "", fmt.Errorf("account product code not configured for mode=%s", mode(c))
		}
		return prod, nil
	}
}

func firstQueryValue(c *fiber.Ctx, names ...string) (string, bool) {
	for _, name := range names {
		if c.Request().URI().QueryArgs().Has(name) {
			return c.Query(name), true
		}
		if value := strings.TrimSpace(c.Query(name)); value != "" {
			return value, true
		}
	}
	return "", false
}

type TRSpec struct {
	APIURL    string
	TRID      TRID
	Params    map[string]ParamResolver
	Preflight func(*fiber.Ctx, *Deps) error
	Normalize func(*fiber.Ctx, string, []byte) (fiber.Map, error)
}

func proxyGetTR(d *Deps, spec *TRSpec) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if spec.Preflight != nil {
			if err := spec.Preflight(c, d); err != nil {
				return errJSON(c, fiber.StatusBadRequest, err.Error())
			}
		}
		trID := spec.TRID.ForMode(mode(c))
		params := make(map[string]string, len(spec.Params))
		for key, resolver := range spec.Params {
			value, err := resolver(c, d)
			if err != nil {
				return errJSON(c, fiber.StatusBadRequest, err.Error())
			}
			params[key] = value
		}

		raw, err := d.KIS.Call(
			manualKISContext(c),
			user(c),
			mode(c),
			fiber.MethodGet,
			spec.APIURL,
			trID,
			params,
			nil,
		)
		if err != nil {
			return c.Status(fiber.StatusBadGateway).JSON(fiber.Map{
				"status":   "error",
				"tr_id":    trID,
				"message":  err.Error(),
				"kis_body": string(raw),
			})
		}

		if spec.Normalize == nil || c.Query("raw") == "1" {
			c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
			return c.Send(raw)
		}

		out, err := spec.Normalize(c, trID, raw)
		if err != nil {
			return c.Status(fiber.StatusBadGateway).JSON(fiber.Map{
				"status":  "error",
				"tr_id":   trID,
				"message": err.Error(),
			})
		}
		return c.JSON(out)
	}
}

func domesticStockCompInterestPreflight(c *fiber.Ctx, _ *Deps) error {
	for _, candidate := range []string{
		c.Query("mode"),
		c.Get("X-Trade-Mode"),
		c.Query("execution_profile"),
		c.Get("X-Execution-Profile"),
	} {
		candidate = strings.TrimSpace(candidate)
		if candidate != "" && !strings.EqualFold(candidate, "prod") {
			return fmt.Errorf("comp-interest is unavailable in paper mode")
		}
	}
	if mode(c) != "prod" {
		return fmt.Errorf("comp-interest is unavailable in paper mode")
	}
	value, present := firstQueryValue(c, "DATA_GB", "data_gb")
	if !present || strings.TrimSpace(value) == "" {
		return fmt.Errorf("DATA_GB is required and must be one of 1, 2, or 3")
	}
	if value != "1" && value != "2" && value != "3" {
		return fmt.Errorf("DATA_GB must be one of 1, 2, or 3")
	}
	return nil
}
