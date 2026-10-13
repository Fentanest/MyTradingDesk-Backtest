package portfolio

import (
	"context"
	"errors"
	"math"
	"strings"
	"testing"
	"time"
)

type fixtureSource struct {
	broker  string
	account SourceAccount
	err     error
}

func (source fixtureSource) Broker() string { return source.broker }
func (source fixtureSource) Fetch(context.Context, Request) (SourceAccount, error) {
	return source.account, source.err
}

func TestServiceFansOutAllConfiguredSourcesWithoutExecutionBrokerSelection(t *testing.T) {
	now := time.Date(2026, 9, 2, 12, 0, 0, 0, time.UTC)
	sources := []Source{
		fixtureSource{broker: "kis", account: fixtureAccount("kis-real-account")},
		fixtureSource{broker: "kiwoom", account: fixtureAccount("kiwoom-real-account")},
		fixtureSource{broker: "ls", account: fixtureAccount("ls-real-account")},
		fixtureSource{broker: "toss", account: fixtureAccount("toss-real-account")},
	}
	service := NewService(sources, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	overview, err := service.Fetch(context.Background(), Request{UserID: "fixture"})
	if err != nil {
		t.Fatal(err)
	}
	if len(overview.Accounts) != 4 || len(overview.Errors) != 0 {
		t.Fatalf("fan-out = accounts %d errors %d", len(overview.Accounts), len(overview.Errors))
	}
	wantOrder := []string{"kis", "kiwoom", "ls", "toss"}
	for index, account := range overview.Accounts {
		if account.Broker != wantOrder[index] {
			t.Fatalf("account[%d].broker=%q", index, account.Broker)
		}
		if !strings.HasPrefix(account.AccountRef, "acct_") || len(account.AccountRef) != 29 {
			t.Fatalf("opaque account ref = %q", account.AccountRef)
		}
		if strings.Contains(account.AccountRef, "real-account") {
			t.Fatal("raw account identity leaked")
		}
	}
}

func TestServiceKeepsPerBrokerFailureWithoutDroppingSuccessfulAccounts(t *testing.T) {
	service := NewService([]Source{
		fixtureSource{broker: "kis", account: fixtureAccount("one")},
		fixtureSource{broker: "kiwoom", err: errors.New("broker timeout account=12345678 secret=do-not-return")},
	}, []byte("0123456789abcdef0123456789abcdef"), nil)
	overview, err := service.Fetch(context.Background(), Request{})
	if err != nil {
		t.Fatal(err)
	}
	if len(overview.Accounts) != 1 || len(overview.Errors) != 1 || overview.Errors[0].Broker != "kiwoom" || overview.Errors[0].ErrorClass != "timeout" {
		t.Fatalf("partial fan-out = %#v", overview)
	}
	if strings.Contains(overview.Errors[0].Message, "12345678") || strings.Contains(overview.Errors[0].Message, "do-not-return") {
		t.Fatalf("raw broker error leaked: %#v", overview.Errors[0])
	}
}

func TestUnrealizedPriceLogReturnNameAndGuards(t *testing.T) {
	holding := Holding{Quantity: 2, AveragePrice: 100, CurrentPrice: 121}
	ApplyUnrealizedPriceReturn(&holding)
	if holding.UnrealizedPriceLogReturn == nil || math.Abs(*holding.UnrealizedPriceLogReturn-math.Log(1.21)) > 1e-12 {
		t.Fatalf("unrealized price log return = %#v", holding)
	}
	for _, fixture := range []Holding{
		{Quantity: -1, AveragePrice: 100, CurrentPrice: 90},
		{Quantity: 1, AveragePrice: 0, CurrentPrice: 90},
		{Quantity: 1, AveragePrice: 100, CurrentPrice: 0},
		{Quantity: 1, AveragePrice: 100, CurrentPrice: 90, CorporateActionUnadjusted: true},
	} {
		ApplyUnrealizedPriceReturn(&fixture)
		if fixture.UnrealizedPriceLogReturn != nil || fixture.UnrealizedReturnUnavailable == "" {
			t.Fatalf("guard failed: %#v", fixture)
		}
	}
}

func fixtureAccount(identity string) SourceAccount {
	return SourceAccount{Identity: identity, Account: Account{
		BrokerLabel: "fixture", Profile: "prod", ValuationStatus: "complete",
		CashFlowCapability: "cashflow_unavailable", ReturnAdjustment: "unadjusted",
	}}
}
