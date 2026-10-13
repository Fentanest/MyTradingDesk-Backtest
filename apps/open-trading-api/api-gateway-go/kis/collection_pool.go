package kis

import (
	"context"
	"crypto/tls"
	"fmt"
	"math"
	"net/http"
	"os"
	"strconv"
	"sync"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
)

// MK-4/KH-1/U16: exact equity, investor and domestic-index collection tuples.
// Other origins and tuples retain the existing PROD policy.
func collectionTuple(origin, method, path, tr string) bool {
	return origin == "ingestion" && method == http.MethodGet &&
		((path == "/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice" && tr == "FHKST03010230") ||
			(path == "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice" && tr == "FHKST03010100") ||
			(path == "/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice" && tr == "FHKUP03500100") ||
			(path == "/uapi/domestic-stock/v1/quotations/inquire-time-indexchartprice" && tr == "FHKUP03500200") ||
			(path == "/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily" && tr == "FHPTJ04160001"))
}

func collectionPeriod(tr string, q map[string]string) bool {
	if tr == "FHKUP03500100" || tr == "FHKUP03500200" {
		if q["FID_COND_MRKT_DIV_CODE"] != "U" {
			return false
		}
		switch q["FID_INPUT_ISCD"] {
		case "0001", "1001", "2001":
		default:
			return false
		}
		if tr == "FHKUP03500200" {
			seconds, err := strconv.Atoi(q["FID_INPUT_HOUR_1"])
			return err == nil && seconds >= 60 && seconds <= 14400 && seconds%60 == 0 && q["FID_ETC_CLS_CODE"] == "1" && (q["FID_PW_DATA_INCU_YN"] == "Y" || q["FID_PW_DATA_INCU_YN"] == "N")
		}
		switch q["FID_PERIOD_DIV_CODE"] {
		case "D", "W", "M", "Y":
			return true
		}
		return false
	} else if tr == "FHKST03010230" {
		return (q["FID_COND_MRKT_DIV_CODE"] == "J" || q["FID_COND_MRKT_DIV_CODE"] == "NX") && q["FID_PW_DATA_INCU_YN"] == "N" && q["FID_FAKE_TICK_INCU_YN"] == "N"
	} else if tr == "FHKST03010100" {
		switch q["FID_PERIOD_DIV_CODE"] {
		case "D", "W", "M", "Y":
			return true
		}
	} else if tr == "FHPTJ04160001" {
		return (q["FID_COND_MRKT_DIV_CODE"] == "J" || q["FID_COND_MRKT_DIV_CODE"] == "NX" || q["FID_COND_MRKT_DIV_CODE"] == "UN") && q["FID_ORG_ADJ_PRC"] == "" && q["FID_ETC_CLS_CODE"] == "1"
	}
	return false
}

type collectionKey struct {
	owner    *auth.Manager
	interval time.Duration
	next     time.Time
	busy     bool
}
type collectionPool struct {
	mu   sync.Mutex
	keys []*collectionKey
	err  error
}

func collectionSetting(name string, fallback, upper float64) (float64, error) {
	s := os.Getenv(name)
	if s == "" {
		return fallback, nil
	}
	v, err := strconv.ParseFloat(s, 64)
	if err != nil || math.IsNaN(v) || math.IsInf(v, 0) || v <= 0 || v > upper {
		return 0, fmt.Errorf("invalid %s", name)
	}
	return v, nil
}

func newCollectionPool(owner *auth.Manager) *collectionPool {
	p := &collectionPool{}
	rps, err := collectionSetting("KIS_COLLECTION_RPS", 10, 20)
	if err != nil {
		p.err = err
		return p
	}
	share, err := collectionSetting("KIS_PROD_COLLECTION_PERCENT", 50, 100)
	if err != nil {
		p.err = err
		return p
	}
	for i, manager := range owner.CollectionManagers() {
		rate := rps
		if i == 0 {
			rate *= share / 100
		}
		interval := math.Ceil(float64(time.Second) / rate)
		if math.IsInf(interval, 0) || interval >= float64(time.Duration(1<<63-1)) {
			p.err = fmt.Errorf("collection rate interval is not representable")
			return p
		}
		p.keys = append(p.keys, &collectionKey{owner: manager, interval: time.Duration(interval)})
	}
	return p
}

// A key is leased through token preparation and the single business response.
// Its next deadline is set on release, so delayed token preparation, cancellation
// or simultaneous TRs cannot accumulate permits and then burst on that key.
func (p *collectionPool) acquire(ctx context.Context) (*collectionKey, error) {
	return p.acquireFor(ctx, false)
}

func (p *collectionPool) acquireFor(ctx context.Context, prodOnly bool) (*collectionKey, error) {
	if p.err != nil {
		return nil, p.err
	}
	for {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		p.mu.Lock()
		var best *collectionKey
		var unavailable error
		leased := false
		for i, key := range p.keys {
			if prodOnly && i != 0 {
				continue
			}
			if key.busy {
				leased = true
				continue
			}
			if err := key.owner.CollectionTokenReady(); err != nil {
				unavailable = err
				continue
			}
			if best == nil || key.next.Before(best.next) {
				best = key
			}
		}
		if best != nil {
			best.busy = true
			p.mu.Unlock()
			return best, nil
		}
		p.mu.Unlock()
		if !leased && unavailable != nil {
			return nil, unavailable
		}
		if err := waitCollection(ctx, 10*time.Millisecond); err != nil {
			return nil, err
		}
	}
}

func (p *collectionPool) release(key *collectionKey) {
	p.mu.Lock()
	defer p.mu.Unlock()
	key.next = time.Now().Add(key.interval)
	key.busy = false
}

func waitCollection(ctx context.Context, delay time.Duration) error {
	timer := time.NewTimer(delay)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-timer.C:
		return nil
	}
}

// Use the caller's mock transport, but harden real transports against Go's
// reused-connection GET retry and redirects. One logical attempt is one send.
func collectionHTTP(client *http.Client) *http.Client {
	copy := *client
	transport := client.Transport
	if transport == nil {
		transport = http.DefaultTransport
	}
	if t, ok := transport.(*http.Transport); ok {
		t = t.Clone()
		t.DisableKeepAlives = true
		t.ForceAttemptHTTP2 = false
		// A clone of an already-used default transport may retain its h2 map.
		// Explicitly disable it so HTTP/2 GOAWAY retries cannot add a send.
		t.TLSNextProto = map[string]func(string, *tls.Conn) http.RoundTripper{}
		copy.Transport = t
	}
	copy.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	return &copy
}
