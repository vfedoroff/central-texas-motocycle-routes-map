package httpapi

import (
	"bytes"
	"compress/gzip"
	"context"
	"encoding/json"
	"net"
	"net/http"
	"strconv"
	"strings"

	"github.com/andybalholm/brotli"
)

const MaxURILen = 512

func PathAllowsWriteMethods(p string) bool {
	return strings.HasPrefix(p, "/api/v1/engagement/") ||
		p == "/api/v1/me" ||
		strings.HasPrefix(p, "/api/v1/me/") ||
		p == "/api/v1/reports" ||
		p == "/api/v1/reports/"
}

// ExtractClientIP takes the right-most trustedProxyHops entries of X-Forwarded-For
// so forged left-hand values cannot spoof client identity.
func ExtractClientIP(r *http.Request, trustedProxyHops int) string {
	hops := max(trustedProxyHops, 1)
	if raw := r.Header.Get("X-Forwarded-For"); raw != "" {
		var ips []net.IP
		for part := range strings.SplitSeq(raw, ",") {
			if ip := net.ParseIP(strings.TrimSpace(part)); ip != nil {
				ips = append(ips, ip)
			}
		}
		if len(ips) > 0 {
			return ips[max(len(ips)-hops, 0)].String()
		}
	}
	if r.RemoteAddr != "" {
		if host, _, err := net.SplitHostPort(r.RemoteAddr); err == nil {
			if ip := net.ParseIP(host); ip != nil {
				return ip.String()
			}
		} else if ip := net.ParseIP(r.RemoteAddr); ip != nil {
			return ip.String()
		}
	}
	if raw := strings.TrimSpace(r.Header.Get("X-Real-IP")); raw != "" {
		if ip := net.ParseIP(raw); ip != nil {
			return ip.String()
		}
	}
	return "unknown"
}

func SetSecurityHeaders(h http.Header) {
	h.Set("X-Content-Type-Options", "nosniff")
	h.Set("X-Frame-Options", "DENY")
	h.Set("Referrer-Policy", "strict-origin-when-cross-origin")
	h.Set("Strict-Transport-Security", "max-age=31536000; includeSubDomains")
	h.Set("Permissions-Policy", "camera=(), microphone=(), payment=(), usb=()")
}

func writeGuardError(w http.ResponseWriter, status int, code, msg string, extra map[string]string) {
	SetSecurityHeaders(w.Header())
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	for k, v := range extra {
		w.Header().Set(k, v)
	}
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(ErrorResponse{Error: code, Message: msg})
}

func WriteRateLimited(w http.ResponseWriter, code string, retryAfter uint64) {
	writeGuardError(w, http.StatusTooManyRequests, code, "Too many requests. Please retry later.", map[string]string{
		"Retry-After": strconv.FormatUint(retryAfter, 10),
	})
}

func CORSMiddleware(corsOrigins string, next http.Handler) http.Handler {
	trimmed := strings.TrimSpace(corsOrigins)
	allowAll := trimmed == "" || trimmed == "*"
	allowed := make(map[string]struct{})
	if !allowAll {
		for part := range strings.SplitSeq(trimmed, ",") {
			if o := strings.TrimSpace(part); o != "" {
				allowed[o] = struct{}{}
			}
		}
		if len(allowed) == 0 {
			allowAll = true
		}
	}

	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		SetSecurityHeaders(w.Header())
		origin := r.Header.Get("Origin")
		if allowAll {
			w.Header().Set("Access-Control-Allow-Origin", "*")
		} else if origin != "" {
			if _, ok := allowed[origin]; ok {
				w.Header().Set("Access-Control-Allow-Origin", origin)
				w.Header().Add("Vary", "Origin")
			}
		}
		w.Header().Set("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS, POST, PUT, DELETE")
		w.Header().Set("Access-Control-Allow-Headers", "Authorization, Content-Type, If-None-Match")

		if r.Method == http.MethodOptions {
			w.WriteHeader(http.StatusNoContent)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func AbuseProtectionMiddleware(guard *AbuseGuard, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		SetSecurityHeaders(w.Header())

		if len(r.URL.RequestURI()) > MaxURILen {
			writeGuardError(w, http.StatusRequestURITooLong, "uri_too_long", "Request URI exceeds maximum allowed length.", nil)
			return
		}

		isRead := r.Method == http.MethodGet || r.Method == http.MethodHead || r.Method == http.MethodOptions
		isWrite := r.Method == http.MethodPost || r.Method == http.MethodPut || r.Method == http.MethodDelete
		p := r.URL.Path
		if !isRead && (!isWrite || !PathAllowsWriteMethods(p)) {
			allow := "GET, HEAD, OPTIONS"
			if PathAllowsWriteMethods(p) {
				allow = "GET, HEAD, OPTIONS, POST, PUT, DELETE"
			}
			writeGuardError(w, http.StatusMethodNotAllowed, "method_not_allowed", "Method is not supported for this endpoint.", map[string]string{
				"Allow": allow,
			})
			return
		}

		clientIP := ExtractClientIP(r, guard.TrustedProxyHops)
		if p == "/api/v1/health" || p == "/api/v1/health/" {
			if !strings.HasPrefix(r.Header.Get("User-Agent"), "GoogleHC/") {
				if retry, ok := guard.HealthLimiter.Check(clientIP); !ok {
					WriteRateLimited(w, "rate_limited", retry)
					return
				}
			}
		} else {
			if guard.EgressBudget.IsExceeded() {
				writeGuardError(w, http.StatusServiceUnavailable, "budget_guard_active",
					"Daily API bandwidth budget reached; clients should fall back to direct sources.",
					map[string]string{"Retry-After": "300"})
				return
			}
			select {
			case guard.inFlight <- struct{}{}:
				defer func() { <-guard.inFlight }()
			default:
				writeGuardError(w, http.StatusServiceUnavailable, "server_busy",
					"Server is busy; please retry shortly.",
					map[string]string{"Retry-After": "5"})
				return
			}
			if retry, ok := guard.RateLimiter.Check(clientIP); !ok {
				WriteRateLimited(w, "rate_limited", retry)
				return
			}
			if retry, ok := guard.GlobalLimiter.Check("global"); !ok {
				WriteRateLimited(w, "global_rate_limited", retry)
				return
			}
		}

		ctx := r.Context()
		var cancel context.CancelFunc
		if guard.RequestTimeout > 0 {
			ctx, cancel = context.WithTimeout(ctx, guard.RequestTimeout)
			defer cancel()
		}

		bw := &bufferedWriter{ResponseWriter: w, status: http.StatusOK}
		done := make(chan struct{})
		go func() {
			next.ServeHTTP(bw, r.WithContext(ctx))
			close(done)
		}()

		select {
		case <-done:
			bw.flushTo(w)
		case <-ctx.Done():
			writeGuardError(w, http.StatusGatewayTimeout, "request_timeout", "Request timed out.", nil)
		}
	})
}

type bufferedWriter struct {
	http.ResponseWriter
	headers     http.Header
	buf         bytes.Buffer
	status      int
	wroteHeader bool
}

func (b *bufferedWriter) Header() http.Header {
	if b.headers == nil {
		b.headers = make(http.Header)
	}
	return b.headers
}

func (b *bufferedWriter) WriteHeader(code int) {
	if b.wroteHeader {
		return
	}
	b.status = code
	b.wroteHeader = true
}

func (b *bufferedWriter) Write(p []byte) (int, error) {
	if !b.wroteHeader {
		b.wroteHeader = true
	}
	return b.buf.Write(p)
}

func (b *bufferedWriter) flushTo(dst http.ResponseWriter) {
	for k, vals := range b.headers {
		for _, v := range vals {
			dst.Header().Add(k, v)
		}
	}
	SetSecurityHeaders(dst.Header())
	dst.WriteHeader(b.status)
	if b.buf.Len() > 0 {
		_, _ = dst.Write(b.buf.Bytes())
	}
}

func acceptsEncoding(headerVal, enc string) bool {
	for part := range strings.SplitSeq(headerVal, ",") {
		part = strings.TrimSpace(strings.ToLower(part))
		if part == "" {
			continue
		}
		name, params, _ := strings.Cut(part, ";")
		if strings.TrimSpace(name) != enc {
			continue
		}
		if strings.Contains(params, "q=0") && !strings.Contains(params, "q=0.") {
			return false
		}
		return true
	}
	return false
}

// CompressionMiddleware negotiates Brotli (preferred) or Gzip response compression.
func CompressionMiddleware(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ae := r.Header.Get("Accept-Encoding")
		var enc string
		switch {
		case acceptsEncoding(ae, "br"):
			enc = "br"
		case acceptsEncoding(ae, "gzip"):
			enc = "gzip"
		default:
			next.ServeHTTP(w, r)
			return
		}

		bw := &bufferedWriter{ResponseWriter: w, status: http.StatusOK}
		next.ServeHTTP(bw, r)

		for k, vals := range bw.headers {
			for _, v := range vals {
				w.Header().Add(k, v)
			}
		}
		w.Header().Add("Vary", "Accept-Encoding")

		if r.Method == http.MethodHead ||
			bw.status == http.StatusNoContent ||
			bw.status == http.StatusNotModified ||
			bw.buf.Len() == 0 ||
			w.Header().Get("Content-Encoding") != "" {
			w.WriteHeader(bw.status)
			if bw.buf.Len() > 0 && r.Method != http.MethodHead {
				_, _ = w.Write(bw.buf.Bytes())
			}
			return
		}

		var compressed bytes.Buffer
		var compressErr error
		if enc == "br" {
			zw := brotli.NewWriterLevel(&compressed, 5)
			if _, err := zw.Write(bw.buf.Bytes()); err != nil {
				compressErr = err
			} else {
				compressErr = zw.Close()
			}
		} else {
			zw := gzip.NewWriter(&compressed)
			if _, err := zw.Write(bw.buf.Bytes()); err != nil {
				compressErr = err
			} else {
				compressErr = zw.Close()
			}
		}

		if compressErr != nil {
			w.WriteHeader(bw.status)
			_, _ = w.Write(bw.buf.Bytes())
			return
		}

		w.Header().Del("Content-Length")
		w.Header().Set("Content-Encoding", enc)
		w.Header().Set("Content-Length", strconv.Itoa(compressed.Len()))
		w.WriteHeader(bw.status)
		_, _ = w.Write(compressed.Bytes())
	})
}
