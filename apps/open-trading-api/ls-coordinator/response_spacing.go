package main

import (
	"context"
	"errors"
	"time"
)

// The 2026-11-12 WTS ledger and 2026-12-10 BT ledger both show elevated IGW00201
// rejection within 500ms of the preceding response completion (WTS 14-27% near
// the preceding response vs 2-3% at >=0.5s; BT <500ms 25.0% vs >=500ms 0.059%).
// Keep this common read-side boundary; the provider's per-TR send interval
// remains independent and unchanged.
const responseProtectionInterval = 500 * time.Millisecond

func guardsResponse(lane string) bool {
	l, err := parseLane(lane)
	return err == nil && l != LaneExecution
}

func responseDue(state *trState, now time.Time) time.Time {
	if state.inFlightID != "" {
		until := state.inFlightUntil.Add(responseProtectionInterval)
		if now.Before(state.inFlightUntil) {
			return until
		}
		// The bounded transport context has expired. A missing callback must
		// not keep another reader parked forever, nor release a newer flight.
		state.inFlightID = ""
		state.inFlightUntil = time.Time{}
		if until.After(state.responseReady) {
			state.responseReady = until
		}
	}
	return state.responseReady
}

func finishResponse(state *trState, id string, at time.Time) {
	if state.inFlightID != id {
		return
	}
	state.inFlightID = ""
	state.inFlightUntil = time.Time{}
	if next := at.Add(responseProtectionInterval); next.After(state.responseReady) {
		state.responseReady = next
	}
}

// Transport classification is shared by every TR, including OAuth and
// supervised orders. Reporting itself is never skipped.
func (c *Coordinator) ReportTransport(ctx context.Context, transportErr error, report Report) {
	report.callerCanceled = errors.Is(ctx.Err(), context.Canceled) && errors.Is(transportErr, context.Canceled)
	if report.callerCanceled {
		report.Detail += " caller_canceled=true"
	}
	c.Report(report)
}
