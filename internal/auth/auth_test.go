package auth

import (
	"context"
	"net/http"
	"testing"
)

func TestExtractBearerTokenStrictly(t *testing.T) {
	h := make(http.Header)
	if _, ok := ExtractBearerToken(h); ok {
		t.Fatalf("expected missing header to fail")
	}

	h.Set("Authorization", "Basic dXNlcjpwYXNz")
	if _, ok := ExtractBearerToken(h); ok {
		t.Fatalf("expected Basic auth to fail")
	}

	h.Set("Authorization", "Bearer abc.def.ghi")
	tok, ok := ExtractBearerToken(h)
	if !ok || tok != "abc.def.ghi" {
		t.Fatalf("expected bearer token, got (%q, %v)", tok, ok)
	}
}

func TestIsSafeUID(t *testing.T) {
	if !IsSafeUID("user_123-abc:xyz") {
		t.Fatalf("expected safe UID to pass")
	}
	for _, bad := range []string{"", "../admin", "a/b", "user with space"} {
		if IsSafeUID(bad) {
			t.Fatalf("expected %q to fail IsSafeUID", bad)
		}
	}
}

func TestDevVerifier(t *testing.T) {
	v := DevVerifier{}
	u, err := v.VerifyIDToken(context.Background(), "dev:u1:Alex")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if u.UID != "u1" || u.DisplayName == nil || *u.DisplayName != "Alex" {
		t.Fatalf("unexpected user: %+v", u)
	}

	u2, err := v.VerifyIDToken(context.Background(), "dev:u2")
	if err != nil || u2.UID != "u2" || u2.DisplayName != nil {
		t.Fatalf("unexpected user2: %+v err=%v", u2, err)
	}

	if _, err := v.VerifyIDToken(context.Background(), "bad-token"); err == nil {
		t.Fatalf("expected invalid token error")
	}
}
