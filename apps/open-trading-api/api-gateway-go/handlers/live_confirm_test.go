package handlers

import (
	"io"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestRequireLiveOrderConfirmationBlocksProdWithoutHeader(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	reached := false
	app.Post("/", func(c *fiber.Ctx) error {
		if err := requireLiveOrderConfirmation(c); err != nil {
			return err
		}
		reached = true
		return c.JSON(fiber.Map{"status": "ok"})
	})

	req := httptest.NewRequest("POST", "/?mode=prod", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("app.Test returned error: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != fiber.StatusForbidden {
		body, _ := io.ReadAll(resp.Body)
		t.Fatalf("expected 403, got %d: %s", resp.StatusCode, string(body))
	}
	if reached {
		t.Fatal("missing live confirmation reached the protected handler body")
	}
}

func TestRequireLiveOrderConfirmationAllowsProdWithHeader(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	app.Post("/", func(c *fiber.Ctx) error {
		if err := requireLiveOrderConfirmation(c); err != nil {
			return err
		}
		return c.JSON(fiber.Map{"status": "ok"})
	})

	req := httptest.NewRequest("POST", "/?mode=prod", nil)
	req.Header.Set("X-Confirm-Live", "yes")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("app.Test returned error: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != fiber.StatusOK {
		body, _ := io.ReadAll(resp.Body)
		t.Fatalf("expected 200, got %d: %s", resp.StatusCode, string(body))
	}
}

// 모의 제거 이후 `?mode=vps` 는 더 이상 실주문 확인을 우회하지 못한다.
//
// 종전에는 모의로 표시된 주문이 `X-Confirm-Live` 없이 통과했다. 모의가 사라진
// 지금 그 경로가 남아 있으면 **실주문이 확인 없이 나가는 구멍**이 된다.
func TestRequireLiveOrderConfirmationRejectsPaperModeQuery(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	app.Post("/", func(c *fiber.Ctx) error {
		if err := requireLiveOrderConfirmation(c); err != nil {
			return err
		}
		return c.JSON(fiber.Map{"status": "ok"})
	})

	req := httptest.NewRequest("POST", "/?mode=vps", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("app.Test returned error: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != fiber.StatusForbidden {
		body, _ := io.ReadAll(resp.Body)
		t.Fatalf("mode=vps 로 실주문 확인을 우회했다: %d %s", resp.StatusCode, string(body))
	}
}
