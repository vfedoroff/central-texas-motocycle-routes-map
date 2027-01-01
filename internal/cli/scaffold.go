package cli

import (
	"encoding/json"
	"fmt"
	"os"

	"github.com/spf13/cobra"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/scaffold"
)

func newScaffoldCmd(rootPath *string) *cobra.Command {
	cmd := &cobra.Command{
		Use:   "new",
		Short: "Scaffold new catalog records (route, place, post, advisory, state)",
	}
	cmd.AddCommand(newRouteScaffoldCmd(rootPath))
	cmd.AddCommand(newPlaceScaffoldCmd(rootPath))
	cmd.AddCommand(newPostScaffoldCmd(rootPath))
	cmd.AddCommand(newAdvisoryScaffoldCmd(rootPath))
	cmd.AddCommand(newStateScaffoldCmd(rootPath))
	return cmd
}

func printScaffoldReport(rep scaffold.Report, asJSON bool) error {
	if asJSON {
		return json.NewEncoder(os.Stdout).Encode(rep)
	}
	verb := "Created"
	if rep.DryRun {
		verb = "Would create"
	}
	fmt.Printf("✓ %s %s %q:\n", verb, rep.Kind, rep.ID)
	for _, f := range rep.CreatedFiles {
		fmt.Printf("  - %s\n", f)
	}
	return nil
}

func newRouteScaffoldCmd(rootPath *string) *cobra.Command {
	var title, routeType, date, state string
	var tags []string
	var dryRun, asJSON bool
	cmd := &cobra.Command{
		Use:   "route <id>",
		Short: "Scaffold a new route record and GeoJSON geometry",
		Args:  cobra.ExactArgs(1),
		RunE: func(_ *cobra.Command, args []string) error {
			rep, err := scaffold.CreateRoute(scaffold.RouteOptions{
				Root: *rootPath, State: state, ID: args[0], Title: title,
				Tags: tags, RouteType: routeType, Date: date, DryRun: dryRun,
			})
			if err != nil {
				return err
			}
			return printScaffoldReport(rep, asJSON)
		},
	}
	cmd.Flags().StringVar(&title, "title", "", "Route title (required)")
	cmd.Flags().StringSliceVar(&tags, "tags", []string{"paved"}, "Route tags (paved, dirt)")
	cmd.Flags().StringVar(&routeType, "route-type", "loop", "Route type (loop or corridor)")
	cmd.Flags().StringVar(&date, "date", "", "Date YYYY-MM-DD (defaults to UTC today)")
	cmd.Flags().StringVar(&state, "state", "", "Optional state code")
	cmd.Flags().BoolVar(&dryRun, "dry-run", false, "Preview files without writing")
	cmd.Flags().BoolVar(&asJSON, "json", false, "Output JSON")
	_ = cmd.MarkFlagRequired("title")
	return cmd
}

func newPlaceScaffoldCmd(rootPath *string) *cobra.Command {
	var title, date, state string
	var tags []string
	var lat, lon float64
	var dryRun, asJSON bool
	cmd := &cobra.Command{
		Use:   "place <id>",
		Short: "Scaffold a new place record",
		Args:  cobra.ExactArgs(1),
		RunE: func(_ *cobra.Command, args []string) error {
			rep, err := scaffold.CreatePlace(scaffold.PlaceOptions{
				Root: *rootPath, State: state, ID: args[0], Title: title,
				Lat: lat, Lon: lon, Tags: tags, Date: date, DryRun: dryRun,
			})
			if err != nil {
				return err
			}
			return printScaffoldReport(rep, asJSON)
		},
	}
	cmd.Flags().StringVar(&title, "title", "", "Place title (required)")
	cmd.Flags().Float64Var(&lat, "lat", 0, "Latitude (required)")
	cmd.Flags().Float64Var(&lon, "lon", 0, "Longitude (required)")
	cmd.Flags().StringSliceVar(&tags, "tags", []string{"stops"}, "Place tags (landmarks, views, stops, food)")
	cmd.Flags().StringVar(&date, "date", "", "Date YYYY-MM-DD")
	cmd.Flags().StringVar(&state, "state", "", "Optional state code")
	cmd.Flags().BoolVar(&dryRun, "dry-run", false, "Preview without writing")
	cmd.Flags().BoolVar(&asJSON, "json", false, "Output JSON")
	_ = cmd.MarkFlagRequired("title")
	_ = cmd.MarkFlagRequired("lat")
	_ = cmd.MarkFlagRequired("lon")
	return cmd
}

func newPostScaffoldCmd(rootPath *string) *cobra.Command {
	var title, kind, date string
	var draft, dryRun, asJSON bool
	cmd := &cobra.Command{
		Use:   "post <slug>",
		Short: "Scaffold a new blog post",
		Args:  cobra.ExactArgs(1),
		RunE: func(_ *cobra.Command, args []string) error {
			rep, err := scaffold.CreatePost(scaffold.PostOptions{
				Root: *rootPath, Slug: args[0], Title: title, Kind: kind,
				Draft: draft, Date: date, DryRun: dryRun,
			})
			if err != nil {
				return err
			}
			return printScaffoldReport(rep, asJSON)
		},
	}
	cmd.Flags().StringVar(&title, "title", "", "Post title (required)")
	cmd.Flags().StringVar(&kind, "kind", "story", "Post kind (story or announcement)")
	cmd.Flags().BoolVar(&draft, "draft", false, "Mark post as draft")
	cmd.Flags().StringVar(&date, "date", "", "Date YYYY-MM-DD")
	cmd.Flags().BoolVar(&dryRun, "dry-run", false, "Preview without writing")
	cmd.Flags().BoolVar(&asJSON, "json", false, "Output JSON")
	_ = cmd.MarkFlagRequired("title")
	return cmd
}

func newAdvisoryScaffoldCmd(rootPath *string) *cobra.Command {
	var road, kind, date, state string
	var validForDays uint32
	var dryRun, asJSON bool
	cmd := &cobra.Command{
		Use:   "advisory <id>",
		Short: "Append a new curated road advisory",
		Args:  cobra.ExactArgs(1),
		RunE: func(_ *cobra.Command, args []string) error {
			rep, err := scaffold.CreateAdvisory(scaffold.AdvisoryOptions{
				Root: *rootPath, State: state, ID: args[0], Road: road, Kind: kind,
				ValidForDays: validForDays, Date: date, DryRun: dryRun,
			})
			if err != nil {
				return err
			}
			return printScaffoldReport(rep, asJSON)
		},
	}
	cmd.Flags().StringVar(&road, "road", "", "Road name (required)")
	cmd.Flags().StringVar(&kind, "kind", "C", "Advisory kind (Z=closure, C=work)")
	cmd.Flags().Uint32Var(&validForDays, "valid-for-days", 30, "Validity window in days (1..180)")
	cmd.Flags().StringVar(&date, "date", "", "Verified date YYYY-MM-DD")
	cmd.Flags().StringVar(&state, "state", "", "Optional state code")
	cmd.Flags().BoolVar(&dryRun, "dry-run", false, "Preview without writing")
	cmd.Flags().BoolVar(&asJSON, "json", false, "Output JSON")
	_ = cmd.MarkFlagRequired("road")
	return cmd
}

func newStateScaffoldCmd(rootPath *string) *cobra.Command {
	var name, slug, timezone string
	var dryRun, asJSON bool
	cmd := &cobra.Command{
		Use:   "state <code>",
		Short: "Scaffold a new autonomous state directory under content/states/<code>/",
		Args:  cobra.ExactArgs(1),
		RunE: func(_ *cobra.Command, args []string) error {
			rep, err := scaffold.CreateState(scaffold.StateOptions{
				Root: *rootPath, Code: args[0], Name: name, Slug: slug,
				Timezone: timezone, DryRun: dryRun,
			})
			if err != nil {
				return err
			}
			return printScaffoldReport(rep, asJSON)
		},
	}
	cmd.Flags().StringVar(&name, "name", "", "State display name (required)")
	cmd.Flags().StringVar(&slug, "slug", "", "URL slug, e.g. florida (required)")
	cmd.Flags().StringVar(&timezone, "timezone", "", "IANA timezone, e.g. America/New_York (required)")
	cmd.Flags().BoolVar(&dryRun, "dry-run", false, "Preview without writing")
	cmd.Flags().BoolVar(&asJSON, "json", false, "Output JSON")
	_ = cmd.MarkFlagRequired("name")
	_ = cmd.MarkFlagRequired("slug")
	_ = cmd.MarkFlagRequired("timezone")
	return cmd
}
