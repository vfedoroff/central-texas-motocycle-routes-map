package cli

import (
	"fmt"
	"os"

	"github.com/spf13/cobra"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

// Version is overridden at link time via -ldflags "-X .../internal/cli.Version=...".
var Version = "dev"

func NewRootCmd() *cobra.Command {
	var rootPath string

	cmd := &cobra.Command{
		Use:          "atlas",
		Short:        "Ride Atlas catalog validator, builder, and policy CLI",
		Version:      Version,
		SilenceUsage: true,
	}
	cmd.PersistentFlags().StringVar(&rootPath, "root", ".", "repository root path")

	cmd.AddCommand(
		newValidateCmd(&rootPath),
		newSecretsCmd(&rootPath),
		newBuildCmd(&rootPath),
		newEnrichCmd(&rootPath),
		newScaffoldCmd(&rootPath),
		newInfoCmd(&rootPath),
	)
	return cmd
}

func Execute() error {
	return NewRootCmd().Execute()
}

func printDiagnostics(diags []model.Diagnostic) int {
	errCount := 0
	for _, d := range diags {
		if d.Severity == model.SeverityError {
			errCount++
		}
		var prefix string
		switch d.Severity {
		case model.SeverityError:
			prefix = "ERROR"
		case model.SeverityReview:
			prefix = "REVIEW"
		default:
			prefix = "WARN"
		}
		fmt.Fprintf(os.Stderr, "[%s] %s (%s): %s\n", prefix, d.Code, d.File, d.Message)
	}
	return errCount
}
