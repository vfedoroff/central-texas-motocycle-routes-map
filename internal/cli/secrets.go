package cli

import (
	"github.com/spf13/cobra"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/secrets"
)

func newSecretsCmd(rootPath *string) *cobra.Command {
	var staged bool

	cmd := &cobra.Command{
		Use:   "secrets",
		Short: "Scan tracked or staged repository files for secrets and forbidden cloud configs",
		RunE: func(_ *cobra.Command, _ []string) error {
			return secrets.RunSecretScan(*rootPath, staged)
		},
	}

	cmd.Flags().BoolVar(&staged, "staged", false, "scan staged files only")
	return cmd
}
