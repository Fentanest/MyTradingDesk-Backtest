package handlers

import "testing"

// 스크래퍼를 철거하면서 **남긴** 이미지 프록시에는 시험이 한 개도 없었다.
// 허용 호스트 판정은 SSRF 방어선이라 시험 없이 두면 안 된다.

func TestIsAllowedCommunityMediaHost(t *testing.T) {
	for _, host := range []string{
		"tossinvest.com", "forum.tossinvest.com",
		"sec-discuss-phinf.pstatic.net", "i.redd.it",
		"charts.stocktwits-cdn.com",
	} {
		if !isAllowedCommunityMediaHost(host) {
			t.Fatalf("허용돼야 할 호스트가 막혔다: %s", host)
		}
	}
	for _, host := range []string{
		"evil.com",
		"localhost",
		"169.254.169.254",         // 클라우드 메타데이터 — 프록시가 뚫리면 안 되는 곳
		"tossinvest.com.evil.com", // 접미 위장
		"",
	} {
		if isAllowedCommunityMediaHost(host) {
			t.Fatalf("막아야 할 호스트가 통과했다: %q", host)
		}
	}
}

// Referer 가 필요한 이유는 원본 호스트가 그것을 검사하기 때문이다 — 값이 비면
// 이미지가 403 으로 돌아온다.
func TestCommunityMediaRefererIsSetForKnownHosts(t *testing.T) {
	for _, host := range []string{"tossinvest.com", "sec-discuss-phinf.pstatic.net"} {
		if communityMediaReferer(host) == "" {
			t.Fatalf("%s 에 Referer 가 비었다", host)
		}
	}
}
