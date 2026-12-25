package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"log"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/httperr"
)

func main() {
	dataRoot := os.Getenv("DATA_ROOT")
	if dataRoot == "" {
		dataRoot = "/app/data"
	}
	ledger := filepath.Join(dataRoot, "repair-ledger", "ls-request-ledger.jsonl")
	coordinator := NewCoordinator(ledger, nil)
	defer coordinator.Close()
	egress, err := NewCandleEgress(coordinator, dataRoot)
	if err != nil {
		log.Fatalf("LS central egress initialization failed: %v", err)
	}

	port := os.Getenv("PORT")
	if port == "" {
		port = "2996"
	}
	server := &http.Server{Addr: ":" + port, Handler: coordinatorHandler(coordinator, egress), ReadHeaderTimeout: 5 * time.Second}
	log.Printf("LS provider-wide coordinator listening on :%s (ledger=%s)", port, ledger)
	serverErrors := make(chan error, 1)
	go func() {
		serverErrors <- server.ListenAndServe()
	}()
	watchdogErrors := startWatchdog(coordinator.stop, 2*time.Second, coordinator.watchdogReady)
	signalContext, stopSignals := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stopSignals()
	select {
	case err := <-serverErrors:
		if !errors.Is(err, http.ErrServerClosed) {
			log.Printf("LS coordinator server stopped: %v", err)
		}
	case err := <-watchdogErrors:
		log.Printf("LS coordinator watchdog terminating unhealthy process: %v", err)
		os.Exit(70)
	case <-signalContext.Done():
		// Resolve queued permits first so active HTTP handlers can return a
		// controlled error while Server.Shutdown drains them.
		coordinator.stopScheduling()
		shutdownContext, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		if err := server.Shutdown(shutdownContext); err != nil {
			log.Printf("LS coordinator graceful shutdown: %v", err)
		}
	}
}

func coordinatorHandler(coordinator *Coordinator, egress *Egress) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /v2/capabilities", func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, egress.Capabilities())
	})
	mux.HandleFunc("GET /health/live", func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, map[string]any{"status": "live"})
	})
	mux.HandleFunc("GET /health/ready", egress.handleReadiness)
	mux.HandleFunc("GET /health", egress.handleReadiness)
	mux.HandleFunc("GET /metrics", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/plain; version=0.0.4; charset=utf-8")
		_, _ = w.Write([]byte(coordinator.Metrics()))
	})
	mux.HandleFunc("GET /diagnostics/credential-identity", func(w http.ResponseWriter, _ *http.Request) {
		// Non-secret by construction; this endpoint performs no OAuth or broker I/O.
		writeJSON(w, http.StatusOK, egress.CredentialIdentity())
	})
	mux.HandleFunc("GET /diagnostics/credential-status", func(w http.ResponseWriter, _ *http.Request) {
		// Sanitized owner output only; this endpoint never performs OAuth or REST I/O.
		writeJSON(w, http.StatusOK, egress.CredentialStatus())
	})
	mux.HandleFunc("POST /v2/execute", func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 2<<20))
		if err != nil {
			writeJSON(w, http.StatusBadRequest, map[string]string{"error": err.Error()})
			return
		}
		var request ExecuteRequest
		if err := json.Unmarshal(body, &request); err != nil {
			writeJSON(w, http.StatusBadRequest, map[string]string{"error": err.Error()})
			return
		}
		if !egress.Authenticate(body, r.Header.Get("X-LS-Signature"), request.Caller) {
			writeJSON(w, http.StatusForbidden, map[string]string{"error": "invalid LS caller signature"})
			return
		}
		response, err := egress.Execute(r.Context(), request)
		if err != nil {
			writeJSON(w, executeErrorHTTPStatus(err), map[string]string{"error": err.Error()})
			return
		}
		writeJSON(w, http.StatusOK, response)
	})
	return httperr.StandardizeHTTPErrors(mux)
}

func executeErrorHTTPStatus(err error) int {
	var unavailable executeUnavailable
	var invalid executeInvalid
	switch {
	case errors.Is(err, context.DeadlineExceeded):
		return http.StatusGatewayTimeout
	case errors.Is(err, context.Canceled), errors.As(err, &unavailable):
		return http.StatusServiceUnavailable
	case errors.As(err, &invalid):
		return http.StatusUnprocessableEntity
	default:
		return http.StatusInternalServerError
	}
}

func (e *Egress) handleReadiness(w http.ResponseWriter, _ *http.Request) {
	if err := e.Ready(); err != nil {
		writeJSON(w, http.StatusServiceUnavailable, map[string]any{"ledger": e.coordinator.LedgerStatus(), "status": "not_ready", "error": err.Error()})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ledger": e.coordinator.LedgerStatus(), "status": "ready", "rate_table": len(e.coordinator.rates), "transport_contracts": len(e.contracts)})
}

func startWatchdog(stop <-chan struct{}, interval time.Duration, ready func() error) <-chan error {
	errors := make(chan error, 1)
	go func() {
		ticker := time.NewTicker(interval)
		defer ticker.Stop()
		for {
			select {
			case <-ticker.C:
				if err := ready(); err != nil {
					errors <- err
					return
				}
			case <-stop:
				return
			}
		}
	}()
	return errors
}

func writeJSON(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(value)
}
