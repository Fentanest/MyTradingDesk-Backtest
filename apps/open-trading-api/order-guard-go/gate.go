package orderguard

import "time"

// Gate is owned by a service/client, so barrier tests can advance its clock
// without process-global time overrides or trusting browser-supplied time.
type Gate struct {
	Policy Policy
	Clock  Clock
}

func NewGate() *Gate { return &Gate{DefaultPolicy(), NewClock()} }
func (g *Gate) Now() time.Time {
	if g == nil || g.Clock == nil {
		return time.Now().UTC()
	}
	return g.Clock.Wall()
}
func (g *Gate) Check(m Market, o Operation) error {
	if g == nil {
		return Check(m, o)
	}
	return g.Policy.Check(g.Now(), m, o)
}
func (g *Gate) Wire(provider, method, path, tr string, body []byte) error {
	c, e := Classify(provider, method, path, tr, body)
	if e != nil {
		return e
	}
	return g.Check(c.Market, c.Operation)
}
