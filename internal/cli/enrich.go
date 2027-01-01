package cli

import (
	"encoding/json"
	"fmt"
	"os"

	"github.com/spf13/cobra"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/enrich"
)

func newEnrichCmd(rootPath *string) *cobra.Command {
	var routes []string
	var force bool
	var only string
	var state string
	var formatJSON bool

	cmd := &cobra.Command{
		Use:   "enrich",
		Short: "Refresh offline route-metrics.json telemetry (elevation, OSM, FCC)",
		RunE: func(cmd *cobra.Command, _ []string) error {
			report, err := enrich.EnrichRoutes(cmd.Context(), *rootPath, enrich.Options{
				Routes: routes,
				Force:  force,
				Only:   only,
				State:  state,
			})
			if err != nil {
				return err
			}
			if formatJSON {
				return json.NewEncoder(os.Stdout).Encode(report)
			}
			fmt.Printf("✓ Enrich finished: %d updated, %d skipped, %d total routes\n", report.Updated, report.Skipped, report.TotalRoutes)
			return nil
		},
	}
	cmd.Flags().StringArrayVar(&routes, "route", nil, "Specific route ID(s) to enrich (repeatable)")
	cmd.Flags().BoolVar(&force, "force", false, "Recalculate even when geometry_sha256 matches")
	cmd.Flags().StringVar(&only, "only", "all", "Layer to refresh: elevation, osm, coverage, or all")
	cmd.Flags().StringVar(&state, "state", "", "Optional 2-letter state code")
	cmd.Flags().BoolVar(&formatJSON, "json", false, "Print report as JSON")
	return cmd
}
