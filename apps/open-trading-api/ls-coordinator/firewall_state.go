// Firewall readiness and feed peer admission consume the same validated state.
// An old but fresh WS set is not permission for a newly recreated feed; caller
// headers and a second unvalidated state read are not address authorities.
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"os"
	"strconv"
	"strings"
	"time"
)

const expectedFirewallPolicyFingerprint = "f063adf857bbe57c56291ba9db1e759f85b12013a72d44af5b215c3c5ba5a438"
const expectedEndpointInventoryFingerprint = "69f2ab2c1f95b82db02454038e6f4cbe1425f21d511c01befed9eb79c5bf6e01"
const maximumLSDestinationAddresses = 8

type firewallState struct {
	SchemaVersion                int      `json:"schema_version"`
	Status                       string   `json:"status"`
	UpdatedAtUnix                int64    `json:"updated_at_unix"`
	VerifiedAtUnix               int64    `json:"verified_at_unix"`
	BootID                       string   `json:"boot_id"`
	AddressCount                 int      `json:"address_count"`
	RestSource                   string   `json:"rest_source"`
	Reason                       string   `json:"reason"`
	PolicyFingerprint            string   `json:"policy_fingerprint"`
	EndpointInventoryFingerprint string   `json:"endpoint_inventory_fingerprint"`
	CurrentLSDNSAddresses        []string `json:"current_ls_dns_addresses"`
	DNSObservedAtUnix            int64    `json:"dns_observed_at_unix"`
	MissingSourceRoles           []string `json:"missing_source_roles"`
	LSAddresses                  []string `json:"ls_addresses"`
	KISAddresses                 []string `json:"kis_addresses"`
	RestSources                  []string `json:"rest_sources"`
	WSSources                    []string `json:"ws_sources"`
}

// firewallStateGate couples application readiness to the host nft policy. The
// boot ID closes the interval between Docker starting and the first timer run;
// the bounded age closes DNS refresh failures without denying unrelated 443.
type firewallStateGate struct {
	required   bool
	path       string
	bootIDPath string
	maxAge     time.Duration
	now        func() time.Time
	localIPv4  func() ([]string, error)
}

func newFirewallStateGate() *firewallStateGate {
	required := strings.EqualFold(strings.TrimSpace(os.Getenv("LS_EGRESS_FIREWALL_STATE_REQUIRED")), "true")
	maxAgeSeconds := 180
	if raw := strings.TrimSpace(os.Getenv("LS_EGRESS_FIREWALL_STATE_MAX_AGE_SECONDS")); raw != "" {
		if parsed, err := strconv.Atoi(raw); err == nil && parsed > 0 {
			maxAgeSeconds = parsed
		}
	}
	return &firewallStateGate{
		required: required,
		path: envDefault(
			"LS_EGRESS_FIREWALL_STATE_FILE",
			"/app/data/repair-ledger/mtd-backtest-ls-egress-firewall.state.json",
		),
		bootIDPath: "/proc/sys/kernel/random/boot_id",
		maxAge:     time.Duration(maxAgeSeconds) * time.Second,
		now:        time.Now,
		localIPv4:  localIPv4Addresses,
	}
}

func localIPv4Addresses() ([]string, error) {
	addresses, err := net.InterfaceAddrs()
	if err != nil {
		return nil, err
	}
	result := make([]string, 0, len(addresses))
	for _, address := range addresses {
		ip, _, parseErr := net.ParseCIDR(address.String())
		if parseErr == nil && ip.To4() != nil && !ip.IsLoopback() {
			result = append(result, ip.String())
		}
	}
	return result, nil
}

func validSortedUniqueIPv4(values []string, minimum, maximum int) bool {
	if len(values) < minimum || (maximum >= 0 && len(values) > maximum) {
		return false
	}
	for index, value := range values {
		parsed := net.ParseIP(value)
		if parsed == nil || parsed.To4() == nil || parsed.String() != value {
			return false
		}
		if index > 0 && values[index-1] >= value {
			return false
		}
	}
	return true
}

func addressSetsOverlap(left, right []string) bool {
	seen := make(map[string]struct{}, len(left))
	for _, address := range left {
		seen[address] = struct{}{}
	}
	for _, address := range right {
		if _, ok := seen[address]; ok {
			return true
		}
	}
	return false
}

func addressSetContainsAll(allowed, observed []string) bool {
	if len(observed) == 0 {
		return false
	}
	allowedSet := make(map[string]struct{}, len(allowed))
	for _, address := range allowed {
		allowedSet[address] = struct{}{}
	}
	for _, address := range observed {
		if _, ok := allowedSet[address]; !ok {
			return false
		}
	}
	return true
}

func (g *firewallStateGate) Ready() error {
	return g.readyForWSIPv4("")
}

// ReadyForWSPeer accepts only the direct HTTP transport peer. Explicit local
// firewall-not-required deployments retain their existing readiness contract.
func (g *firewallStateGate) ReadyForWSPeer(remoteAddr string) error {
	if g == nil || !g.required {
		return nil
	}
	host, port, err := net.SplitHostPort(remoteAddr)
	ip := net.ParseIP(host)
	portNumber, portErr := strconv.ParseUint(port, 10, 16)
	if err != nil || ip == nil || ip.To4() == nil || portErr != nil || portNumber == 0 {
		return errors.New("LS feed WS peer must be a direct IPv4 transport address")
	}
	return g.readyForWSIPv4(ip.String())
}

func (g *firewallStateGate) readyForWSIPv4(peer string) error {
	if g == nil || !g.required {
		return nil
	}
	info, err := os.Lstat(g.path)
	if err != nil {
		return fmt.Errorf("LS egress firewall state unavailable: %w", err)
	}
	if info.Mode()&os.ModeSymlink != 0 || !info.Mode().IsRegular() {
		return errors.New("LS egress firewall state must be a regular non-symlink file")
	}
	payload, err := os.ReadFile(g.path)
	if err != nil {
		return fmt.Errorf("read LS egress firewall state: %w", err)
	}
	var state firewallState
	if err := json.Unmarshal(payload, &state); err != nil {
		return fmt.Errorf("parse LS egress firewall state: %w", err)
	}
	if state.SchemaVersion != 1 || state.Status != "ready" || state.AddressCount < 1 {
		return fmt.Errorf("LS egress firewall is not ready: status=%s reason=%s", state.Status, state.Reason)
	}
	if state.PolicyFingerprint != expectedFirewallPolicyFingerprint {
		return errors.New("LS egress firewall policy fingerprint is missing or unexpected")
	}
	if state.EndpointInventoryFingerprint != expectedEndpointInventoryFingerprint {
		return errors.New("LS endpoint inventory fingerprint is missing or unexpected")
	}
	if state.VerifiedAtUnix != state.UpdatedAtUnix || state.VerifiedAtUnix <= 0 {
		return errors.New("LS egress firewall state was not written from a verified policy")
	}
	if state.AddressCount != len(state.LSAddresses) ||
		!validSortedUniqueIPv4(state.LSAddresses, 1, maximumLSDestinationAddresses) ||
		!validSortedUniqueIPv4(state.CurrentLSDNSAddresses, 1, maximumLSDestinationAddresses) ||
		!validSortedUniqueIPv4(state.KISAddresses, 0, -1) ||
		!validSortedUniqueIPv4(state.RestSources, 1, 1) ||
		!validSortedUniqueIPv4(state.WSSources, 1, 1) {
		return errors.New("LS egress firewall state has invalid or non-canonical address sets")
	}
	if state.DNSObservedAtUnix != state.UpdatedAtUnix ||
		!addressSetContainsAll(state.LSAddresses, state.CurrentLSDNSAddresses) {
		return errors.New("LS egress firewall state has unapproved or unverified current DNS addresses")
	}
	if len(state.MissingSourceRoles) != 0 {
		return errors.New("LS egress firewall state has missing source roles")
	}
	if addressSetsOverlap(state.LSAddresses, state.KISAddresses) {
		return errors.New("LS and KIS firewall destination sets overlap")
	}
	if state.RestSource != state.RestSources[0] || state.WSSources[0] != state.RestSource {
		return errors.New("LS egress firewall legacy and exact coordinator identities differ")
	}
	localAddresses, err := g.localIPv4()
	if err != nil {
		return fmt.Errorf("read coordinator IPv4 identity: %w", err)
	}
	matchedSource := false
	for _, address := range localAddresses {
		if address == state.RestSource {
			matchedSource = true
			break
		}
	}
	if !matchedSource {
		return errors.New("LS egress firewall state belongs to a different coordinator container")
	}
	bootID, err := os.ReadFile(g.bootIDPath)
	if err != nil {
		return fmt.Errorf("read host boot ID: %w", err)
	}
	if strings.TrimSpace(string(bootID)) == "" || strings.TrimSpace(string(bootID)) != strings.TrimSpace(state.BootID) {
		return errors.New("LS egress firewall state belongs to a different host boot")
	}
	updated := time.Unix(state.UpdatedAtUnix, 0)
	age := g.now().Sub(updated)
	if state.UpdatedAtUnix <= 0 || age < -30*time.Second || age > g.maxAge {
		return fmt.Errorf("LS egress firewall state is stale: age=%s max=%s", age.Round(time.Second), g.maxAge)
	}
	if peer != "" && !addressSetContainsAll(state.WSSources, []string{peer}) {
		return errors.New("LS feed WS peer is not ready in the verified firewall state")
	}
	return nil
}
