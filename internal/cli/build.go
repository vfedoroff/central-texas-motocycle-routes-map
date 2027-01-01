package cli

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"

	"github.com/spf13/cobra"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/sitebuild"
)

func newBuildCmd(rootPath *string) *cobra.Command {
	var outDir string
	var environment string
	var development bool
	var uiDir string
	var stateFilter string
	var formatJSON bool

	cmd := &cobra.Command{
		Use:   "build",
		Short: "Build the static Ride Atlas site into dist/",
		RunE: func(cmd *cobra.Command, _ []string) error {
			env := environment
			if development {
				env = "development"
			}
			if uiDir == "" {
				candidate := filepath.Join(*rootPath, ".build", "ui")
				if info, err := os.Stat(filepath.Join(candidate, "index.html")); err == nil && !info.IsDir() {
					uiDir = candidate
				}
			}
			report, err := sitebuild.BuildSite(cmd.Context(), sitebuild.BuildConfig{
				Root:        *rootPath,
				Out:         outDir,
				Environment: env,
				UIDir:       uiDir,
				StateFilter: stateFilter,
				GitSHA:      os.Getenv("GITHUB_SHA"),
			})
			if err != nil {
				return err
			}
			if formatJSON {
				return json.NewEncoder(os.Stdout).Encode(report)
			}
			fmt.Printf("✓ Built site (%s) to %s: %d routes, %d places, %d roads, %d posts, %d advisories (states: %v)\n",
				report.Environment, report.Out, report.RouteCount, report.PlaceCount, report.RoadCount, report.PostCount, report.AdvisoryCount, report.ActiveStates)
			return nil
		},
	}
	cmd.Flags().StringVar(&outDir, "out", "dist", "Output directory for generated static site")
	cmd.Flags().StringVar(&environment, "environment", "development", "Build environment (development or production)")
	cmd.Flags().BoolVar(&development, "development", false, "Shorthand for --environment development")
	cmd.Flags().StringVar(&uiDir, "ui-dir", "", "Path to prebuilt web/map UI bundle directory (defaults to .build/ui if present)")
	cmd.Flags().StringVar(&stateFilter, "state", "", "Optional 2-letter state code to build only one state")
	cmd.Flags().BoolVar(&formatJSON, "json", false, "Print build summary as JSON")
	return cmd
}
