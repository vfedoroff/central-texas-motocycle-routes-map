package sitebuild

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// ValidateBuildPaths validates root and output paths before writing any staging files.
func ValidateBuildPaths(root, out string) (canonRoot, resolvedOut string, err error) {
	absRoot, err := filepath.Abs(root)
	if err != nil {
		return "", "", fmt.Errorf("resolve root: %w", err)
	}
	canonRoot, err = filepath.EvalSymlinks(absRoot)
	if err != nil {
		return "", "", fmt.Errorf("canonicalize root %s: %w", root, err)
	}
	hasGoMod := fileExists(filepath.Join(canonRoot, "go.mod"))
	hasCargo := fileExists(filepath.Join(canonRoot, "Cargo.toml"))
	if !hasGoMod && !hasCargo {
		return "", "", fmt.Errorf("root %s does not contain go.mod or Cargo.toml", canonRoot)
	}
	if !dirExists(filepath.Join(canonRoot, "content")) {
		return "", "", fmt.Errorf("root %s does not contain content/", canonRoot)
	}

	outPath := out
	if !filepath.IsAbs(outPath) {
		outPath = filepath.Join(canonRoot, outPath)
	}
	if info, err := os.Lstat(outPath); err == nil && info.Mode()&os.ModeSymlink != 0 {
		return "", "", fmt.Errorf("output path %s must not be a symlink", outPath)
	}
	resolvedOut = normalizeOutPath(outPath)

	if resolvedOut == canonRoot {
		return "", "", fmt.Errorf("output path must not equal repo root %s", canonRoot)
	}
	for _, forbidden := range []string{"content", "crates", "internal", ".git"} {
		fp := filepath.Join(canonRoot, forbidden)
		if resolvedOut == fp || strings.HasPrefix(resolvedOut, fp+string(os.PathSeparator)) {
			return "", "", fmt.Errorf("output path %s must not be inside %s/", resolvedOut, forbidden)
		}
	}
	return canonRoot, resolvedOut, nil
}

func normalizeOutPath(p string) string {
	clean := filepath.Clean(p)
	var tail []string
	cur := clean
	for {
		if canon, err := filepath.EvalSymlinks(cur); err == nil {
			for i := len(tail) - 1; i >= 0; i-- {
				canon = filepath.Join(canon, tail[i])
			}
			return canon
		}
		parent := filepath.Dir(cur)
		if parent == cur {
			return clean
		}
		tail = append(tail, filepath.Base(cur))
		cur = parent
	}
}

// StagingDir builds the site into .{name}.staging and swaps atomically into target.
type StagingDir struct {
	TargetPath  string
	StagingPath string
	committed   bool
}

// NewStagingDir creates a clean staging directory beside targetPath.
func NewStagingDir(targetPath string) (*StagingDir, error) {
	parent := filepath.Dir(targetPath)
	if err := os.MkdirAll(parent, 0o755); err != nil {
		return nil, fmt.Errorf("create parent dir %s: %w", parent, err)
	}
	stagingPath := filepath.Join(parent, "."+filepath.Base(targetPath)+".staging")
	if err := os.RemoveAll(stagingPath); err != nil {
		return nil, fmt.Errorf("clean stale staging dir: %w", err)
	}
	if err := os.MkdirAll(stagingPath, 0o755); err != nil {
		return nil, fmt.Errorf("create staging dir: %w", err)
	}
	return &StagingDir{
		TargetPath:  targetPath,
		StagingPath: stagingPath,
	}, nil
}

// Commit atomically replaces TargetPath with StagingPath, rolling back on rename failure.
func (s *StagingDir) Commit() error {
	backupPath := s.TargetPath + ".backup"
	hadTarget := false
	if _, err := os.Lstat(s.TargetPath); err == nil {
		hadTarget = true
		_ = os.RemoveAll(backupPath)
		if err := os.Rename(s.TargetPath, backupPath); err != nil {
			return fmt.Errorf("move existing target to backup: %w", err)
		}
	}
	if err := os.Rename(s.StagingPath, s.TargetPath); err != nil {
		if hadTarget {
			_ = os.Rename(backupPath, s.TargetPath)
		}
		return fmt.Errorf("swap staging into target: %w", err)
	}
	s.committed = true
	if hadTarget {
		_ = os.RemoveAll(backupPath)
	}
	return nil
}

// Cleanup removes the staging directory if Commit was not called.
func (s *StagingDir) Cleanup() {
	if !s.committed && s.StagingPath != "" {
		_ = os.RemoveAll(s.StagingPath)
	}
}

func (s *StagingDir) writeFile(relPath string, data []byte) error {
	full := filepath.Join(s.StagingPath, filepath.FromSlash(strings.TrimPrefix(relPath, "/")))
	if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
		return err
	}
	return os.WriteFile(full, data, 0o644)
}

func fileExists(p string) bool {
	info, err := os.Stat(p)
	return err == nil && !info.IsDir()
}

func dirExists(p string) bool {
	info, err := os.Stat(p)
	return err == nil && info.IsDir()
}
