package marketdata

// 체결통보 전달 계약(F2 §3.1) — 피드가 주문 키 #1 세션에서 받은 체결통보를
// Redis 로 넘기고 게이트웨이가 내부 SSE 로 코어에 중계한다. 키:
//
//	md:fill:{provider}          Pub/Sub  통보 1건 = JSON {provider,tr_cd,recv_ts,seq,session_id,body}
//	md:fill:{provider}:recent   LIST     같은 JSON, 오래된→최신(RPUSH + LTRIM -1000 -1), TTL 없음
//	md:fill:status:{provider}   HASH     세션 상태(session_state·registered_at·last_notice_at·
//	                                      gap_since·session_id·registrations), 피드가 5s 마다 갱신, TTL 20s
//
// 이 채널은 **유실 가능** 채널이다(운영 Redis 는 무저장·LRU). 공백은 코어의 REST
// 대사가 메우고, 여기서는 내구 스트림·커서를 만들지 않는다. 문서:
// docs/open-trading-api/fill-notice-transport-contract.md

import "context"

// FillReplayCount 는 접속 직후 recent LIST 에서 다시 흘려주는 최대 건수(K)다.
const FillReplayCount = 200

func fillChannel(provider string) string   { return "md:fill:" + provider }
func fillRecentKey(provider string) string { return "md:fill:" + provider + ":recent" }
func fillStatusKey(provider string) string { return "md:fill:status:" + provider }

// FillSubscribe 는 md:fill:{provider} 를 SUBSCRIBE 하고 원문 JSON 페이로드를
// 그대로 흘려준다(파싱·중복 제거는 핸들러 몫). 재생(LRANGE)보다 **먼저**
// 호출해야 구독 시작과 재생 사이의 통보가 버퍼에 남는다. ctx 취소나 cleanup
// 으로 닫힌다.
func (c *Client) FillSubscribe(ctx context.Context, provider string) (<-chan string, func(), error) {
	sub := c.rdb.Subscribe(ctx, fillChannel(provider))
	// Subscribe returns before the server acknowledges the subscription. Without
	// Receive, a notice can arrive between LRANGE and the actual subscription.
	if _, err := sub.Receive(ctx); err != nil {
		_ = sub.Close()
		return nil, nil, err
	}
	out := make(chan string, 256)
	go func() {
		defer close(out)
		ch := sub.Channel()
		for {
			select {
			case <-ctx.Done():
				return
			case msg, ok := <-ch:
				if !ok {
					return
				}
				select {
				case out <- msg.Payload:
				case <-ctx.Done():
					return
				}
			}
		}
	}()
	return out, func() { _ = sub.Close() }, nil
}

// FillRecent 는 recent LIST 의 마지막 n 건을 오래된→최신 순서로 돌려준다.
func (c *Client) FillRecent(ctx context.Context, provider string, n int) ([]string, error) {
	if n <= 0 {
		return nil, nil
	}
	return c.rdb.LRange(ctx, fillRecentKey(provider), int64(-n), -1).Result()
}

// FillStatus 는 md:fill:status:{provider} HASH 전체를 돌려준다. 키가 없으면
// (피드 정지·TTL 만료) 빈 맵이며 오류가 아니다.
func (c *Client) FillStatus(ctx context.Context, provider string) (map[string]string, error) {
	return c.rdb.HGetAll(ctx, fillStatusKey(provider)).Result()
}

// FillKeyNames 는 문서·테스트가 키 이름을 재조립하지 않도록 세 키를 한 번에 준다.
func FillKeyNames(provider string) (channel, recent, status string) {
	return fillChannel(provider), fillRecentKey(provider), fillStatusKey(provider)
}
