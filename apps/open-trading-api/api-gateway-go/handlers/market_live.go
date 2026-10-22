package handlers

import (
	"fmt"
)

func ensureKISResult(payload map[string]any) error {
	if payload == nil {
		return fmt.Errorf("empty KIS response")
	}
	if rtCode := asString(payload["rt_cd"]); rtCode != "" && rtCode != "0" {
		message := asString(payload["msg1"])
		if message == "" {
			message = "KIS request failed"
		}
		if msgCode := asString(payload["msg_cd"]); msgCode != "" {
			return fmt.Errorf("%s (msg_cd=%s, rt_cd=%s)", message, msgCode, rtCode)
		}
		return fmt.Errorf("%s (rt_cd=%s)", message, rtCode)
	}
	return nil
}
