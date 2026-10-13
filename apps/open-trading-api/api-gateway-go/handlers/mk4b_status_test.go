package handlers

import (
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
	"testing"
)

func TestMK4bGatewayCredentialStatus(t *testing.T) {
	cfg := &config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec"}
	recorder := credentialstatus.New(t.TempDir())
	for id, result := range map[string]string{"kis:prod": "success", "kis:collection:2": "broker_failure"} {
		if err := recorder.Record("api-gateway", id, "business", result); err != nil {
			t.Fatal(err)
		}
	}
	for _, distinct := range []bool{true, false} {
		if !distinct {
			cfg.KISApp2 = cfg.MyApp
		}
		items := gatewayCredentialStatus(&Deps{Auth: auth.NewManager(cfg), CredentialRecorder: recorder})
		found := false
		for _, item := range items {
			if item["id"] == "kis:collection:2" {
				found = true
				if item["last_result_class"] != "broker_failure" || item["configured"] != true {
					t.Fatal(item)
				}
			}
			if item["id"] == "kis:prod" && item["last_result_class"] != "success" {
				t.Fatal("PROD contaminated")
			}
		}
		if found != distinct {
			t.Fatalf("extra key visibility=%v want=%v", found, distinct)
		}
	}
}
