package main

import (
	"testing"
	"time"
)

func TestHALT1ReadOnlyRegistration(t *testing.T) {
	if got := officialRateTable()["t1405"]; got != 1100*time.Millisecond {
		t.Fatalf("t1405 interval=%v", got)
	}
	if c := officialTRContracts()["t1405"]; c.Path != "/stock/market-data" {
		t.Fatalf("bad contract: %+v", c)
	}
	if policyForTR("t1405") != PoolRead {
		t.Fatal("t1405 must use healthy read pool")
	}
	if err := authorizeCaller("core-engine", "t1405", LaneBackground); err != nil {
		t.Fatal(err)
	}
	if _, ok := officialTRContracts()["CSPAT00601"]; ok {
		t.Fatal("order TR present in the official contract table")
	}
}
