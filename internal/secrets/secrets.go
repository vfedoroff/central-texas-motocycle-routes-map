// Package secrets scans repository files for forbidden filenames and secret patterns.
package secrets

import (
	"bytes"
	"fmt"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"unicode/utf8"
)

type Finding struct {
	File string
	Line int // 0 means filename-level finding
	Rule string
}

var binaryExtensions = []string{
	"png", "jpg", "jpeg", "webp", "gif", "ico", "svg",
	"woff", "woff2", "ttf", "otf", "wasm",
	"mp4", "webm", "pdf", "zip", "gz", "gpx",
}

func CheckForbiddenFilename(relPath string) string {
	normalized := strings.ReplaceAll(relPath, "\\", "/")
	lower := strings.ToLower(normalized)
	fileName := path.Base(lower)

	if fileName == ".env" || (strings.HasPrefix(fileName, ".env.") && fileName != ".env.example") {
		return "forbidden environment file (.env*)"
	}
	if fileName == ".firebaserc" {
		return "forbidden local Firebase project config (.firebaserc)"
	}
	if fileName == ".secrets" ||
		fileName == "google-services.json" ||
		fileName == "googleservice-info.plist" ||
		fileName == "application_default_credentials.json" {
		return "forbidden cloud/mobile credentials file"
	}
	if (strings.Contains(fileName, "service-account") ||
		strings.Contains(fileName, "service_account") ||
		strings.Contains(fileName, "credentials")) &&
		strings.HasSuffix(fileName, ".json") {
		return "forbidden JSON credentials/service-account file"
	}
	if strings.HasPrefix(lower, "config/") && strings.HasSuffix(fileName, ".local.json") {
		return "forbidden local config override"
	}

	ext := strings.TrimPrefix(path.Ext(fileName), ".")
	switch ext {
	case "pem", "key", "p8", "p12", "pfx", "jks", "keystore", "mobileprovision", "tfstate", "tfplan":
		return "forbidden key/certificate/state file"
	}
	if (ext == "tfvars" && fileName != "terraform.tfvars.example") || strings.HasSuffix(fileName, ".tfstate.backup") {
		return "forbidden key/certificate/state file"
	}

	return ""
}

func ScanText(relPath, content string) []Finding {
	var findings []Finding
	privateKeyMarkers := []string{
		"-----BEGIN " + "PRIVATE KEY-----",
		"-----BEGIN " + "RSA PRIVATE KEY-----",
		"-----BEGIN " + "EC PRIVATE KEY-----",
		"-----BEGIN " + "OPENSSH PRIVATE KEY-----",
		"-----BEGIN " + "PGP PRIVATE KEY BLOCK-----",
	}
	gcpSAEmailMarker := "gserviceaccount" + ".com"
	gcpTypeKey := `"type"` + `: "service_account"`
	gcpTypeKeyCompact := `"type":"service_` + `account"`
	googleAPIPrefix := "AI" + "za"
	cloudRunSuffix := ".a.run" + ".app"
	firebaseDBSuffix := ".firebaseio" + ".com"
	firebaseAppSuffix := ".firebaseapp" + ".com"
	firebaseWebSuffix := ".web" + ".app"
	stripeLive := "sk_" + "live_"
	stripeRestricted := "rk_" + "live_"
	slackBot := "xox" + "b-"
	slackUser := "xox" + "p-"
	awsAKID := "AK" + "IA"
	awsTemp := "AS" + "IA"

	lines := strings.Split(content, "\n")
	for idx, line := range lines {
		lineNo := idx + 1
		lower := strings.ToLower(strings.TrimSpace(line))

		matchedKey := false
		for _, m := range privateKeyMarkers {
			if strings.Contains(line, m) {
				findings = append(findings, Finding{
					File: relPath,
					Line: lineNo,
					Rule: "private key header detected",
				})
				matchedKey = true
				break
			}
		}
		if matchedKey {
			continue
		}

		if strings.Contains(line, gcpTypeKey) ||
			strings.Contains(line, gcpTypeKeyCompact) ||
			(strings.Contains(line, gcpSAEmailMarker) &&
				!strings.Contains(lower, "example") &&
				!strings.Contains(line, "securetoken@system.gserviceaccount.com")) {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "GCP service account credential/email detected",
			})
		}

		if containsTokenAfterPrefix(line, googleAPIPrefix, 35, isURLTokenChar) && !strings.Contains(lower, "example") {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "Google API key pattern detected",
			})
		}

		if hasGitHubToken(line) {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "GitHub personal access/app token detected",
			})
		}

		if hasExactAlnumToken(line, awsAKID, 16) || hasExactAlnumToken(line, awsTemp, 16) {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "AWS access key ID detected",
			})
		}

		if containsTokenAfterPrefix(line, stripeLive, 16, isAlnumOrUnderscore) ||
			containsTokenAfterPrefix(line, stripeRestricted, 16, isAlnumOrUnderscore) ||
			containsTokenAfterPrefix(line, slackBot, 16, isSlackChar) ||
			containsTokenAfterPrefix(line, slackUser, 16, isSlackChar) {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "third-party secret token detected",
			})
		}

		if !strings.Contains(lower, "example") && !strings.Contains(line, "<") &&
			(strings.Contains(line, cloudRunSuffix) ||
				strings.Contains(line, firebaseDBSuffix) ||
				strings.Contains(line, firebaseAppSuffix) ||
				strings.Contains(line, firebaseWebSuffix)) {
			findings = append(findings, Finding{
				File: relPath,
				Line: lineNo,
				Rule: "private Cloud Run / Firebase hosting URL detected",
			})
		}
	}

	return findings
}

func isASCIIAlnum(b byte) bool {
	return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9')
}

func isURLTokenChar(b byte) bool {
	return isASCIIAlnum(b) || b == '-' || b == '_'
}

func isAlnumOrUnderscore(b byte) bool {
	return isASCIIAlnum(b) || b == '_'
}

func isSlackChar(b byte) bool {
	return isASCIIAlnum(b) || b == '-'
}

func containsTokenAfterPrefix(line, prefix string, minLen int, pred func(byte) bool) bool {
	start := 0
	for {
		pos := strings.Index(line[start:], prefix)
		if pos < 0 {
			return false
		}
		abs := start + pos
		beforeOK := abs == 0 || !isASCIIAlnum(line[abs-1])
		if beforeOK {
			count := 0
			for i := abs + len(prefix); i < len(line) && pred(line[i]); i++ {
				count++
			}
			if count >= minLen {
				return true
			}
		}
		start = abs + len(prefix)
	}
}

func hasExactAlnumToken(line, prefix string, exactLen int) bool {
	start := 0
	for {
		pos := strings.Index(line[start:], prefix)
		if pos < 0 {
			return false
		}
		abs := start + pos
		beforeOK := abs == 0 || !isASCIIAlnum(line[abs-1])
		if beforeOK {
			count := 0
			for i := abs + len(prefix); i < len(line); i++ {
				b := line[i]
				if (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9') {
					count++
				} else {
					break
				}
			}
			if count == exactLen {
				return true
			}
		}
		start = abs + len(prefix)
	}
}

func hasGitHubToken(line string) bool {
	prefixes := []string{
		"gh" + "p_",
		"gh" + "o_",
		"gh" + "u_",
		"gh" + "s_",
		"gh" + "r_",
		"github_" + "pat_",
	}
	for _, p := range prefixes {
		if containsTokenAfterPrefix(line, p, 20, isAlnumOrUnderscore) {
			return true
		}
	}
	return false
}

func gitFiles(root string, stagedOnly bool) ([]string, error) {
	args := []string{"ls-files"}
	if stagedOnly {
		args = []string{"diff", "--cached", "--name-only", "--diff-filter=ACMR"}
	}
	cmd := exec.Command("git", args...)
	cmd.Dir = root
	var stdout, stderr bytes.Buffer
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil {
		return nil, fmt.Errorf("git file listing failed: %w: %s", err, stderr.String())
	}
	var out []string
	for line := range strings.SplitSeq(stdout.String(), "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed != "" {
			out = append(out, trimmed)
		}
	}
	return out, nil
}

func isBinaryPath(relPath string) bool {
	ext := strings.ToLower(strings.TrimPrefix(path.Ext(relPath), "."))
	return slices.Contains(binaryExtensions, ext)
}

func Scan(root string, stagedOnly bool) error {
	files, err := gitFiles(root, stagedOnly)
	if err != nil {
		return err
	}
	var findings []Finding
	for _, rel := range files {
		relNorm := strings.ReplaceAll(rel, "\\", "/")
		if rule := CheckForbiddenFilename(relNorm); rule != "" {
			findings = append(findings, Finding{File: relNorm, Rule: rule})
			continue
		}
		if isBinaryPath(relNorm) {
			continue
		}
		fullPath := filepath.Join(root, filepath.FromSlash(relNorm))
		data, err := os.ReadFile(fullPath)
		if err != nil {
			continue
		}
		probe := data
		if len(probe) > 8192 {
			probe = probe[:8192]
		}
		if bytes.IndexByte(probe, 0) >= 0 || !utf8.Valid(data) {
			continue
		}
		findings = append(findings, ScanText(relNorm, string(data))...)
	}

	if len(findings) == 0 {
		mode := "tracked"
		if stagedOnly {
			mode = "staged"
		}
		fmt.Fprintf(os.Stderr, "==> [atlas] secret scan passed (%d %s files checked)\n", len(files), mode)
		return nil
	}

	fmt.Fprintf(os.Stderr, "==> [atlas] SECRET SCAN FAILED (%d finding(s)):\n", len(findings))
	for _, f := range findings {
		if f.Line > 0 {
			fmt.Fprintf(os.Stderr, "  - %s:%d: %s\n", f.File, f.Line, f.Rule)
		} else {
			fmt.Fprintf(os.Stderr, "  - %s: %s\n", f.File, f.Rule)
		}
	}
	return fmt.Errorf("secret scan aborted due to sensitive file or token pattern")
}
