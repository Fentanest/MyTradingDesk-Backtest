package portfolio

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"errors"
	"fmt"
	"sort"
	"strings"
	"sync"
	"time"
)

type Service struct {
	sources     []Source
	refKey      []byte
	now         func() time.Time
	brokerLocks map[string]*sync.Mutex
}

func NewService(sources []Source, refKey []byte, now func() time.Time) *Service {
	if now == nil {
		now = time.Now
	}
	brokerLocks := make(map[string]*sync.Mutex, len(sources))
	for _, source := range sources {
		brokerLocks[source.Broker()] = &sync.Mutex{}
	}
	return &Service{
		sources: append([]Source(nil), sources...), refKey: append([]byte(nil), refKey...),
		now: now, brokerLocks: brokerLocks,
	}
}

func (s *Service) Fetch(ctx context.Context, request Request) (Overview, error) {
	if len(s.refKey) < 32 {
		return Overview{}, fmt.Errorf("portfolio account HMAC key is unavailable")
	}
	result := Overview{SchemaVersion: SchemaVersion, AsOf: s.now().UTC(), Accounts: []Account{}, Errors: []AccountError{}}
	type sourceResult struct {
		broker  string
		account SourceAccount
		err     error
	}
	results := make(chan sourceResult, len(s.sources))
	var wg sync.WaitGroup
	for _, source := range s.sources {
		source := source
		wg.Add(1)
		go func() {
			defer wg.Done()
			// fast_balance와 daily_full은 별도 singleflight지만 같은 broker의
			// 실제 transport를 겹치게 보내지는 않는다.
			lock := s.brokerLocks[source.Broker()]
			lock.Lock()
			defer lock.Unlock()
			account, err := source.Fetch(ctx, request)
			results <- sourceResult{broker: source.Broker(), account: account, err: err}
		}()
	}
	wg.Wait()
	close(results)

	for item := range results {
		if item.err != nil {
			class := errorClass(item.err)
			var diagnostic interface{ PortfolioDiagnostic() SourceDiagnostic }
			if errors.As(item.err, &diagnostic) {
				result.Diagnostics = append(result.Diagnostics, diagnostic.PortfolioDiagnostic())
			}
			// Broker errors can contain response bodies. The public read model needs
			// only stable coordinates; raw errors stay at the transport boundary.
			result.Errors = append(result.Errors, AccountError{Broker: item.broker, ErrorClass: class, Message: "broker portfolio read unavailable"})
			continue
		}
		if strings.TrimSpace(item.account.Identity) == "" {
			result.Errors = append(result.Errors, AccountError{Broker: item.broker, ErrorClass: "identity_unavailable", Message: "broker account identity is unavailable"})
			continue
		}
		account := item.account.Account
		account.Broker = item.broker
		account.AccountRef = opaqueAccountRef(s.refKey, item.broker, item.account.Identity)
		if account.AsOf.IsZero() {
			account.AsOf = result.AsOf
		}
		if account.Holdings == nil {
			account.Holdings = []Holding{}
		}
		if account.Transactions == nil {
			account.Transactions = []Transaction{}
		}
		if account.CashFlows == nil {
			account.CashFlows = []CashFlow{}
		}
		result.Accounts = append(result.Accounts, account)
	}
	sort.Slice(result.Accounts, func(i, j int) bool {
		if result.Accounts[i].Broker == result.Accounts[j].Broker {
			return result.Accounts[i].AccountRef < result.Accounts[j].AccountRef
		}
		return result.Accounts[i].Broker < result.Accounts[j].Broker
	})
	sort.Slice(result.Errors, func(i, j int) bool { return result.Errors[i].Broker < result.Errors[j].Broker })
	return result, nil
}

func opaqueAccountRef(key []byte, broker, identity string) string {
	mac := hmac.New(sha256.New, key)
	_, _ = mac.Write([]byte(strings.ToLower(strings.TrimSpace(broker))))
	_, _ = mac.Write([]byte{0})
	_, _ = mac.Write([]byte(strings.TrimSpace(identity)))
	digest := mac.Sum(nil)
	return "acct_" + base64.RawURLEncoding.EncodeToString(digest[:18])
}

func errorClass(err error) string {
	if err == nil {
		return ""
	}
	message := strings.ToLower(err.Error())
	switch {
	case strings.Contains(message, "timeout"), strings.Contains(message, "deadline"):
		return "timeout"
	case strings.Contains(message, "credential"), strings.Contains(message, "config"):
		return "configuration_unavailable"
	default:
		return "broker_unavailable"
	}
}

func ApplyUnrealizedPriceReturn(holding *Holding) {
	holding.UnrealizedPriceLogReturn = nil
	holding.UnrealizedReturnUnavailable = ""
	switch {
	case holding.CorporateActionUnadjusted:
		holding.UnrealizedReturnUnavailable = "corporate_action_unadjusted"
	case holding.Quantity < 0:
		holding.UnrealizedReturnUnavailable = "short_position"
	case holding.AveragePrice <= 0:
		holding.UnrealizedReturnUnavailable = "average_price_non_positive"
	case holding.CurrentPrice <= 0:
		holding.UnrealizedReturnUnavailable = "current_price_non_positive"
	default:
		value := log(holding.CurrentPrice / holding.AveragePrice)
		holding.UnrealizedPriceLogReturn = &value
	}
}

// RegisteredBrokers enumerates configured source slots without an account read.
func (s *Service) RegisteredBrokers() []string {
	out := []string{}
	if s != nil {
		for _, source := range s.sources {
			out = append(out, source.Broker())
		}
	}
	sort.Strings(out)
	return out
}
