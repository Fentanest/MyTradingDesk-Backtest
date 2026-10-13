package handlers

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// 모의계좌 선택자는 라우트에 닿기 전에 거부한다. 조용한 prod 변환은
// 실계좌 오발신 위험 때문에 기각했고, dry-run은 별도 execution_profile 계약이다.
func TestRejectLegacyTradeModeReturns400(t *testing.T) {
	app := fiber.New()
	app.Use(RejectLegacyTradeMode)
	app.All("/probe", func(c *fiber.Ctx) error { return c.SendStatus(fiber.StatusNoContent) })

	tests := []struct {
		name   string
		target string
		header string
		want   int
	}{
		{name: "default", target: "/probe", want: http.StatusNoContent},
		{name: "prod header", target: "/probe", header: "prod", want: http.StatusNoContent},
		{name: "paper header", target: "/probe", header: "paper", want: http.StatusBadRequest},
		{name: "vps header", target: "/probe", header: "vps", want: http.StatusBadRequest},
		{name: "vps query", target: "/probe?mode=vps", want: http.StatusBadRequest},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			req := httptest.NewRequest(http.MethodGet, test.target, nil)
			if test.header != "" {
				req.Header.Set("X-Trade-Mode", test.header)
			}
			resp, err := app.Test(req)
			if err != nil {
				t.Fatal(err)
			}
			defer resp.Body.Close()
			if resp.StatusCode != test.want {
				t.Fatalf("status=%d want=%d", resp.StatusCode, test.want)
			}
		})
	}
}

func TestRequireExecutionProviderRejectsPaperProfile(t *testing.T) {
	app := fiber.New()
	app.Use(RequireExecutionProvider(&Deps{}))
	app.Get("/account", func(c *fiber.Ctx) error { return c.SendStatus(fiber.StatusNoContent) })

	req := httptest.NewRequest(http.MethodGet, "/account?execution_provider=kis&execution_profile=paper", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusBadRequest {
		t.Fatalf("paper profile status=%d want=400", resp.StatusCode)
	}
}
