// U11 forwards the Rust calendar/epoch contract and admits only proven feed
// generations. A venue-less Redis key, current wall time, or old recent-N DTO
// cannot supply missing authority. History and US continue on their old route.
// U11 repair binds epochs and coverage to the supplied server day and slots;
// independently well-typed fields were insufficient to reject stale curves.
package handlers

func oneOf(value string, allowed ...string) bool {
	for _, a := range allowed {
		if value == a {
			return true
		}
	}
	return false
}
