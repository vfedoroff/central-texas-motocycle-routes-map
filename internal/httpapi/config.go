package httpapi

import (
	"os"
	"strconv"
	"strings"
)

const (
	DefaultCORSAllowedOrigins = "https://ride.v79tx.com"
	DefaultGitHubRepository   = "vfedoroff/central-texas-motocycle-routes-map"
)

type Config struct {
	Port                        int
	ContentRoot                 string
	SiteURL                     string
	ConditionsCacheTTLSecs      uint64
	MatchThresholdM             float64
	CORSAllowedOrigins          string
	TrustedProxyHops            int
	RateLimitPerMin             uint32
	RateLimitBurst              uint32
	RateLimitMaxBuckets         int
	GlobalRateLimitPerMin       uint32
	GlobalRateLimitBurst        uint32
	MaxInFlightRequests         int
	RequestTimeoutSecs          uint64
	UpstreamFailureCooldownSecs uint64
	MaxDailyEgressMB            uint64
	FirebaseProjectID           string
	FirebaseWebAPIKey           string
	FirebaseAuthDomain          string
	EngagementBackend           string
	EngagementCacheTTLSecs      uint64
	MaxDailyFirestoreWrites     uint64
	UserWriteRateLimitPerMin    uint32
	UserWriteRateLimitBurst     uint32
	GitHubIssuesToken           string
	GitHubRepository            string
	MaxDailyReports             uint64
	UserReportRateLimitPerHour  uint32
	UserReportRateLimitBurst    uint32
}

func LoadConfigFromEnv() Config {
	backend := strings.ToLower(envNonEmpty("ENGAGEMENT_BACKEND", "auto"))
	return Config{
		Port:                        envInt("PORT", 8080),
		ContentRoot:                 envNonEmpty("CONTENT_ROOT", "."),
		SiteURL:                     envNonEmpty("SITE_URL", "https://ride.v79tx.com"),
		ConditionsCacheTTLSecs:      envUint64("CONDITIONS_CACHE_TTL_SECS", 600),
		MatchThresholdM:             envFloat64("MATCH_THRESHOLD_M", 150.0),
		CORSAllowedOrigins:          envNonEmpty("CORS_ALLOWED_ORIGINS", DefaultCORSAllowedOrigins),
		TrustedProxyHops:            envInt("TRUSTED_PROXY_HOPS", 1),
		RateLimitPerMin:             envUint32("RATE_LIMIT_PER_MIN", 60),
		RateLimitBurst:              envUint32("RATE_LIMIT_BURST", 20),
		RateLimitMaxBuckets:         envInt("RATE_LIMIT_MAX_BUCKETS", 10_000),
		GlobalRateLimitPerMin:       envUint32("GLOBAL_RATE_LIMIT_PER_MIN", 300),
		GlobalRateLimitBurst:        envUint32("GLOBAL_RATE_LIMIT_BURST", 100),
		MaxInFlightRequests:         envInt("MAX_IN_FLIGHT_REQUESTS", 64),
		RequestTimeoutSecs:          envUint64("REQUEST_TIMEOUT_SECS", 15),
		UpstreamFailureCooldownSecs: envUint64("UPSTREAM_FAILURE_COOLDOWN_SECS", 30),
		MaxDailyEgressMB:            envUint64("MAX_DAILY_EGRESS_MB", 250),
		FirebaseProjectID:           envNonEmpty("FIREBASE_PROJECT_ID", ""),
		FirebaseWebAPIKey:           envNonEmpty("FIREBASE_WEB_API_KEY", ""),
		FirebaseAuthDomain:          envNonEmpty("FIREBASE_AUTH_DOMAIN", ""),
		EngagementBackend:           backend,
		EngagementCacheTTLSecs:      envUint64("ENGAGEMENT_CACHE_TTL_SECS", 30),
		MaxDailyFirestoreWrites:     envUint64("MAX_DAILY_FIRESTORE_WRITES", 5_000),
		UserWriteRateLimitPerMin:    envUint32("USER_WRITE_RATE_LIMIT_PER_MIN", 30),
		UserWriteRateLimitBurst:     envUint32("USER_WRITE_RATE_LIMIT_BURST", 10),
		GitHubIssuesToken:           envNonEmpty("GITHUB_ISSUES_TOKEN", ""),
		GitHubRepository:            envNonEmpty("GITHUB_REPOSITORY", DefaultGitHubRepository),
		MaxDailyReports:             envUint64("MAX_DAILY_REPORTS", 50),
		UserReportRateLimitPerHour:  envUint32("USER_REPORT_RATE_LIMIT_PER_HOUR", 5),
		UserReportRateLimitBurst:    envUint32("USER_REPORT_RATE_LIMIT_BURST", 3),
	}
}

func (c Config) ResolvedEngagementBackend() string {
	switch c.EngagementBackend {
	case "memory":
		return "memory"
	case "firestore":
		return "firestore"
	case "disabled", "none":
		return "disabled"
	default:
		if c.FirebaseProjectID != "" {
			return "firestore"
		}
		return "disabled"
	}
}

func envNonEmpty(key, fallback string) string {
	if v := strings.TrimSpace(os.Getenv(key)); v != "" {
		return v
	}
	return fallback
}

func envInt(key string, fallback int) int {
	v := strings.TrimSpace(os.Getenv(key))
	if v == "" {
		return fallback
	}
	if n, err := strconv.Atoi(v); err == nil {
		return n
	}
	return fallback
}

func envUint32(key string, fallback uint32) uint32 {
	v := strings.TrimSpace(os.Getenv(key))
	if v == "" {
		return fallback
	}
	if n, err := strconv.ParseUint(v, 10, 32); err == nil {
		return uint32(n)
	}
	return fallback
}

func envUint64(key string, fallback uint64) uint64 {
	v := strings.TrimSpace(os.Getenv(key))
	if v == "" {
		return fallback
	}
	if n, err := strconv.ParseUint(v, 10, 64); err == nil {
		return n
	}
	return fallback
}

func envFloat64(key string, fallback float64) float64 {
	v := strings.TrimSpace(os.Getenv(key))
	if v == "" {
		return fallback
	}
	if n, err := strconv.ParseFloat(v, 64); err == nil {
		return n
	}
	return fallback
}
