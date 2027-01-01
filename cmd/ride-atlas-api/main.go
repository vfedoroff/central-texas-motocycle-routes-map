// Command ride-atlas-api serves the live road-conditions, engagement, and reporting HTTP API.
package main

import (
	"context"
	"log/slog"
	"os"
	"os/signal"
	"syscall"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/httpapi"
)

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if err := httpapi.RunFromEnv(ctx); err != nil {
		slog.Error("ride-atlas-api exited with error", "error", err)
		os.Exit(1)
	}
}
