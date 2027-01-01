package secrets

import "testing"

func TestForbiddenFilenamesBlockedAndExamplesAllowed(t *testing.T) {
	blocked := []string{
		".firebaserc",
		".env",
		".env.local",
		"keys/prod-service-account.json",
		"certs/dev.pem",
	}
	for _, p := range blocked {
		if CheckForbiddenFilename(p) == "" {
			t.Errorf("expected %q to be blocked", p)
		}
	}

	allowed := []string{
		".firebaserc.example",
		".env.example",
		"config/site.json",
	}
	for _, p := range allowed {
		if rule := CheckForbiddenFilename(p); rule != "" {
			t.Errorf("expected %q to be allowed, got rule %q", p, rule)
		}
	}
}

func TestDetectsPrivateKeysTokensAndCloudURLs(t *testing.T) {
	keySample := "-----BEGIN " + "PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG\n-----END PRIVATE KEY-----"
	if got := len(ScanText("key.txt", keySample)); got != 1 {
		t.Fatalf("expected 1 private key finding, got %d", got)
	}

	gcpSA := `{"type"` + `: "service_account", "client_email": "bot@proj.iam.gserviceaccount` + `.com"}`
	if got := len(ScanText("sa.json", gcpSA)); got == 0 {
		t.Fatalf("expected GCP service account finding")
	}

	publicJWKS := "https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount" + ".com"
	if got := len(ScanText("auth.go", publicJWKS)); got != 0 {
		t.Fatalf("expected public JWKS URL to be allowed, got %d findings", got)
	}

	apiKey := "AI" + "zaSyDaGmWKa4JsXZ-HjGw7ISLn_3namBGew123"
	if got := len(ScanText("cfg.ts", apiKey)); got != 1 {
		t.Fatalf("expected 1 API key finding, got %d", got)
	}

	runURL := "https://ride-atlas-api-xyz-uc" + ".a.run" + ".app/api/v1"
	if got := len(ScanText("readme.md", runURL)); got != 1 {
		t.Fatalf("expected 1 Cloud Run URL finding, got %d", got)
	}

	safeDoc := `export GCP_URL="https://<YOUR_SERVICE>.example.com"`
	if got := len(ScanText("README.md", safeDoc)); got != 0 {
		t.Fatalf("expected placeholder doc to be allowed, got %d findings", got)
	}
}
