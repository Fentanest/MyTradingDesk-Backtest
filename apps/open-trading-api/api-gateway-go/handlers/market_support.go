package handlers

import (
	"math"
	"strconv"
	"strings"
)

func parseFloat64Loose(value any) float64 {
	text := strings.TrimSpace(strings.ReplaceAll(asString(value), ",", ""))
	if text == "" {
		return 0
	}
	parsed, err := strconv.ParseFloat(text, 64)
	if err != nil {
		return 0
	}
	return math.Round(parsed*100) / 100
}
