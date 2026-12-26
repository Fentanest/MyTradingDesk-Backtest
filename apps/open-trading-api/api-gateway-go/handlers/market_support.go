package handlers

import (
	"github.com/fentanest/mytradingdesk/pkg/svckit/convutil"
)

func parseFloat64Loose(value any) float64 {
	return convutil.ParseFloat64Rounded(value)
}
