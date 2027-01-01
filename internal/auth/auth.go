// Package auth verifies Firebase ID tokens and extracts bearer credentials.
package auth

import (
	"context"
	"fmt"
	"net/http"
	"strings"

	firebase "firebase.google.com/go/v4"
	fbauth "firebase.google.com/go/v4/auth"
)

type User struct {
	UID         string
	DisplayName *string
}

type ErrorKind int

const (
	ErrMissingToken ErrorKind = iota
	ErrInvalidToken
	ErrUnavailable
)

type Error struct {
	Kind    ErrorKind
	Message string
}

func (e *Error) Error() string { return e.Message }

type Verifier interface {
	VerifyIDToken(ctx context.Context, token string) (*User, *Error)
}

func ExtractBearerToken(headers http.Header) (string, bool) {
	raw := strings.TrimSpace(headers.Get("Authorization"))
	if raw == "" {
		return "", false
	}
	scheme, token, ok := strings.Cut(raw, " ")
	if !ok || !strings.EqualFold(scheme, "bearer") {
		return "", false
	}
	token = strings.TrimSpace(token)
	if token == "" || len(token) > 8192 {
		return "", false
	}
	return token, true
}

func IsSafeUID(uid string) bool {
	if uid == "" || len(uid) > 128 {
		return false
	}
	for i := range len(uid) {
		b := uid[i]
		isAlpha := (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z')
		isDigit := b >= '0' && b <= '9'
		if !isAlpha && !isDigit && b != '-' && b != '_' && b != ':' {
			return false
		}
	}
	return true
}

// FirebaseVerifier wraps the official Firebase Admin Go SDK for ID token verification.
type FirebaseVerifier struct {
	client *fbauth.Client
}

func NewFirebaseVerifier(ctx context.Context, projectID string) (*FirebaseVerifier, error) {
	app, err := firebase.NewApp(ctx, &firebase.Config{ProjectID: projectID})
	if err != nil {
		return nil, fmt.Errorf("init firebase app: %w", err)
	}
	client, err := app.Auth(ctx)
	if err != nil {
		return nil, fmt.Errorf("init firebase auth client: %w", err)
	}
	return &FirebaseVerifier{client: client}, nil
}

func (v *FirebaseVerifier) VerifyIDToken(ctx context.Context, token string) (*User, *Error) {
	tok, err := v.client.VerifyIDToken(ctx, token)
	if err != nil {
		if fbauth.IsCertificateFetchFailed(err) {
			return nil, &Error{Kind: ErrUnavailable, Message: err.Error()}
		}
		return nil, &Error{Kind: ErrInvalidToken, Message: fmt.Sprintf("JWT verification failed: %v", err)}
	}
	uid := strings.TrimSpace(tok.UID)
	if !IsSafeUID(uid) {
		return nil, &Error{Kind: ErrInvalidToken, Message: "invalid subject claim"}
	}
	var displayName *string
	if rawName, ok := tok.Claims["name"].(string); ok {
		if trimmed := strings.TrimSpace(rawName); trimmed != "" {
			displayName = &trimmed
		}
	}
	return &User{UID: uid, DisplayName: displayName}, nil
}

// DevVerifier accepts tokens formatted as "dev:<uid>" or "dev:<uid>:<display_name>".
// Intended strictly for ENGAGEMENT_BACKEND=memory local development and tests.
type DevVerifier struct{}

func (DevVerifier) VerifyIDToken(_ context.Context, token string) (*User, *Error) {
	rest, ok := strings.CutPrefix(token, "dev:")
	if !ok {
		return nil, &Error{Kind: ErrInvalidToken, Message: "invalid dev token"}
	}
	var uid string
	var name *string
	if u, n, hasName := strings.Cut(rest, ":"); hasName {
		uid = strings.TrimSpace(u)
		if trimmed := strings.TrimSpace(n); trimmed != "" {
			name = &trimmed
		}
	} else {
		uid = strings.TrimSpace(rest)
	}
	if !IsSafeUID(uid) {
		return nil, &Error{Kind: ErrInvalidToken, Message: "invalid dev uid"}
	}
	return &User{UID: uid, DisplayName: name}, nil
}
