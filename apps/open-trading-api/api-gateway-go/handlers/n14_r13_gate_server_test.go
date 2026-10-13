package handlers

// This test is a local, opt-in transport for the N14-R13 capacity gate. It
// starts only with the explicit isolated Redis URL and exits on a stop file.
import (
	"context"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

func TestN14R13GateServer(t *testing.T) {
	addressFile := os.Getenv("N14_R13_ADDRESS_FILE")
	stopFile := os.Getenv("N14_R13_STOP_FILE")
	redisURL := os.Getenv("REDIS_TEST_URL")
	if addressFile == "" || stopFile == "" {
		t.Skip("N14-R13 local gate not requested")
	}
	if redisURL != "redis://127.0.0.1:6416/14" {
		t.Fatal("N14-R13 gate requires the assigned loopback Redis DB 14")
	}
	client, err := marketdata.New(redisURL)
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	if err := client.Ping(context.Background()); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile("../../contracts/candle-batch-policy-candidate-n14-e0.json")
	if err != nil {
		t.Fatal(err)
	}
	var policy CandleBatchPolicy
	if err := json.Unmarshal(raw, &policy); err != nil || !policy.valid() {
		t.Fatalf("candidate policy invalid: %v", err)
	}
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{
		MarketData: client, CandleBatchReader: client, CandleBatchPolicy: &policy,
	})
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	go func() { _ = app.Listener(listener) }()
	address := fmt.Sprintf("http://%s %d\n", listener.Addr().String(), os.Getpid())
	if err := os.WriteFile(addressFile, []byte(address), 0o600); err != nil {
		t.Fatal(err)
	}
	defer os.Remove(addressFile)
	for deadline := time.Now().Add(10 * time.Minute); time.Now().Before(deadline); {
		if _, err := os.Stat(stopFile); err == nil {
			return
		}
		time.Sleep(20 * time.Millisecond)
	}
	t.Fatal("N14-R13 gate stop timeout")
}
