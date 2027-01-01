package cli

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"

	"github.com/spf13/cobra"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

func newValidateCmd(rootPath *string) *cobra.Command {
	var (
		state      string
		auditSpurs bool
	)

	cmd := &cobra.Command{
		Use:   "validate",
		Short: "Validate state configs, catalog records, advisories, posts, and metrics",
		RunE: func(_ *cobra.Command, _ []string) error {
			root := *rootPath

			registry, regDiags := catalog.LoadStateRegistry(root)
			errCount := printDiagnostics(regDiags)

			if state != "" {
				if _, ok := registry.ByCode(state); !ok {
					return fmt.Errorf("unknown state code %q", state)
				}
			}

			cat, loadDiags := catalog.LoadForStates(root, registry, state)
			errCount += printDiagnostics(loadDiags)
			if cat == nil {
				return fmt.Errorf("validation failed with %d error(s)", errCount)
			}

			errCount += printDiagnostics(catalog.ValidateWithOptions(cat, auditSpurs))

			advisoriesFile, advLoadDiags := catalog.LoadRoadAdvisoriesForState(root, state)
			errCount += printDiagnostics(advLoadDiags)
			if len(advLoadDiags) == 0 {
				if registry != nil {
					for _, st := range registry.States {
						if state != "" && st.Code != state {
							continue
						}
						rel := path.Join(catalog.StatesDirRelPath, st.Code, catalog.RoadAdvisoriesFilename)
						rawAdv, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(rel)))
						if err != nil {
							if errors.Is(err, fs.ErrNotExist) {
								continue
							}
							fmt.Fprintf(os.Stderr, "[ERROR] invalid_road_advisories_schema (%s): %v\n", rel, err)
							errCount++
							continue
						}
						if err := catalog.ValidateRoadAdvisoriesSchema(root, rawAdv); err != nil {
							fmt.Fprintf(os.Stderr, "[ERROR] invalid_road_advisories_schema (%s): %v\n", rel, err)
							errCount++
						}
					}
				}
				_, advValDiags := catalog.ValidateRoadAdvisoriesAt(advisoriesFile, cat, registry, catalog.CurrentUTCDateOnly())
				errCount += printDiagnostics(advValDiags)
			}

			posts, postLoadDiags := catalog.LoadPosts(root)
			errCount += printDiagnostics(postLoadDiags)
			if len(postLoadDiags) == 0 {
				errCount += printDiagnostics(catalog.ValidatePosts(posts, cat, root))
			}

			if _, err := catalog.LoadRouteMetricsForState(root, state); err != nil {
				fmt.Fprintf(os.Stderr, "[ERROR] route_metrics: %v\n", err)
				errCount++
			}
			if _, err := catalog.LoadRouteOverridesForState(root, state); err != nil {
				fmt.Fprintf(os.Stderr, "[ERROR] route_overrides: %v\n", err)
				errCount++
			}

			if errCount > 0 {
				return fmt.Errorf("validation failed with %d error(s)", errCount)
			}

			fmt.Printf("✓ Catalog is valid (%d objects checked).\n", len(cat.Objects))
			return nil
		},
	}

	cmd.Flags().StringVar(&state, "state", "", "optional 2-letter state code filter")
	cmd.Flags().BoolVar(&auditSpurs, "audit-spurs", false, "report geometry spurs as errors")
	return cmd
}
