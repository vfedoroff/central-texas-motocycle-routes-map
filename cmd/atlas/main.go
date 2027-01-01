// Command atlas provides the Ride Atlas CLI for validating, building, and managing catalog data.
package main

import (
	"os"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/cli"
)

func main() {
	if err := cli.Execute(); err != nil {
		os.Exit(1)
	}
}
