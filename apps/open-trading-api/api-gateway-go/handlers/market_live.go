package handlers

import (
	"fmt"
)

func ensureKISResult(payload map[string]any) error {
	if payload == nil {
		return fmt.Errorf("empty KIS response")
	}
	if rtCode := asString(payload["rt_cd"]); rtCode != "" && rtCode != "0" {
		// 자유 형식 msg1은 응답에 싣지 않는다(내부 정보 에코 방지). 정형 코드만 남긴다.
		message := "KIS request failed"
		if msgCode := asString(payload["msg_cd"]); msgCode != "" {
			return fmt.Errorf("%s (msg_cd=%s, rt_cd=%s)", message, msgCode, rtCode)
		}
		return fmt.Errorf("%s (rt_cd=%s)", message, rtCode)
	}
	return nil
}
