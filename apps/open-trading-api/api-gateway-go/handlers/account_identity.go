package handlers

import (
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func acctNumbers(cfg *config.Config, _ string) (string, string) {
	prod := cfg.MyProd
	if prod == "" {
		prod = "01"
	}
	return cfg.MyAcctStock, prod
}
