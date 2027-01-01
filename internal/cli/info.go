package cli

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"

	"github.com/spf13/cobra"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

func newInfoCmd(rootPath *string) *cobra.Command {
	var formatJSON bool
	cmd := &cobra.Command{
		Use:   "info",
		Short: "Summarize catalog counts, active states, and cache status",
		RunE: func(_ *cobra.Command, _ []string) error {
			siteCfg, err := model.LoadSiteConfig(*rootPath)
			if err != nil {
				return err
			}
			reg, _ := model.LoadStateRegistry(*rootPath)
			catalog, _ := model.LoadCatalogForStates(*rootPath, reg, "")
			posts, _ := model.LoadPosts(*rootPath)
			adv, _ := model.LoadRoadAdvisories(*rootPath)

			routes, places, roads := 0, 0, 0
			for _, obj := range catalog.Objects {
				switch obj.Key.Kind {
				case model.ObjectKindRoute:
					routes++
				case model.ObjectKindPlace:
					places++
				case model.ObjectKindRoad:
					roads++
				}
			}
			drafts := 0
			for _, p := range posts {
				if p.Draft {
					drafts++
				}
			}
			payload := map[string]any{
				"status":               "ok",
				"site_title":           siteCfg.Title,
				"production_url":       siteCfg.ProductionURL,
				"routes":               routes,
				"places":               places,
				"roads":                roads,
				"posts":                len(posts),
				"draft_posts":          drafts,
				"advisories":           len(adv.Advisories),
				"social_maps_cache":    countDirFiles(filepath.Join(*rootPath, ".cache", "social-maps")),
				"social_renders_cache": countDirFiles(filepath.Join(*rootPath, ".cache", "social-renders")),
				"census_zips_cache":    countDirFiles(filepath.Join(*rootPath, ".cache", "census-zips")),
			}
			if formatJSON {
				return json.NewEncoder(os.Stdout).Encode(payload)
			}
			fmt.Printf("%s (%s)\n  Routes: %d  Places: %d  Roads: %d  Posts: %d (%d draft)  Advisories: %d\n  Caches: social-maps=%d  social-renders=%d  census-zips=%d\n",
				siteCfg.Title, siteCfg.ProductionURL, routes, places, roads, len(posts), drafts, len(adv.Advisories),
				payload["social_maps_cache"], payload["social_renders_cache"], payload["census_zips_cache"])
			return nil
		},
	}
	cmd.Flags().BoolVar(&formatJSON, "json", false, "Output JSON")
	return cmd
}

func countDirFiles(dir string) int {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return 0
	}
	return len(entries)
}
