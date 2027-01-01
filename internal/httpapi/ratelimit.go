package httpapi

import (
	"sync"
	"sync/atomic"
	"time"

	"github.com/hashicorp/golang-lru/v2/expirable"
	"golang.org/x/time/rate"
)

const (
	idleBucketEvictDuration       = 120 * time.Second
	hourlyIdleBucketEvictDuration = 3600 * time.Second
	dailyWindowDuration           = 24 * time.Hour
)

type RateLimitConfig struct {
	PerMinute  uint32
	Burst      uint32
	MaxBuckets int
}

func DefaultRateLimitConfig() RateLimitConfig {
	return RateLimitConfig{
		PerMinute:  60,
		Burst:      20,
		MaxBuckets: 10_000,
	}
}

type RateLimiter struct {
	ratePerSec float64
	burst      int
	mu         sync.Mutex
	buckets    *expirable.LRU[string, *rate.Limiter]
}

func NewRateLimiter(cfg RateLimitConfig) *RateLimiter {
	maxBuckets := max(cfg.MaxBuckets, 1)
	burst := max(int(cfg.Burst), 1)
	return &RateLimiter{
		ratePerSec: float64(cfg.PerMinute) / 60.0,
		burst:      burst,
		buckets:    expirable.NewLRU[string, *rate.Limiter](maxBuckets, nil, idleBucketEvictDuration),
	}
}

func NewHourlyRateLimiter(perHour, burst uint32, maxBuckets int) *RateLimiter {
	maxB := max(maxBuckets, 1)
	b := max(int(burst), 1)
	return &RateLimiter{
		ratePerSec: float64(perHour) / 3600.0,
		burst:      b,
		buckets:    expirable.NewLRU[string, *rate.Limiter](maxB, nil, hourlyIdleBucketEvictDuration),
	}
}

// Check consumes one token for key. Returns (0, true) when allowed or (retryAfterSecs, false) when limited.
func (l *RateLimiter) Check(key string) (uint64, bool) {
	now := time.Now()
	l.mu.Lock()
	lim, ok := l.buckets.Get(key)
	if !ok {
		lim = rate.NewLimiter(rate.Limit(l.ratePerSec), l.burst)
		l.buckets.Add(key, lim)
	}
	res := lim.ReserveN(now, 1)
	l.mu.Unlock()

	if !res.OK() {
		return 60, false
	}
	delay := res.DelayFrom(now)
	if delay <= 0 {
		return 0, true
	}
	res.CancelAt(now)
	secs := uint64(delay.Seconds())
	if delay > time.Duration(secs)*time.Second {
		secs++
	}
	if secs < 1 {
		secs = 1
	}
	return secs, false
}

func (l *RateLimiter) BucketCount() int {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.buckets.Len()
}

type DailyCounterGuard struct {
	maxDaily uint64
	used     atomic.Uint64
	mu       sync.Mutex
	started  time.Time
}

func NewDailyCounterGuard(maxDaily uint64) *DailyCounterGuard {
	return &DailyCounterGuard{
		maxDaily: maxDaily,
		started:  time.Now(),
	}
}

func (g *DailyCounterGuard) refreshWindowIfExpired() {
	g.mu.Lock()
	defer g.mu.Unlock()
	if time.Since(g.started) >= dailyWindowDuration {
		g.started = time.Now()
		g.used.Store(0)
	}
}

func (g *DailyCounterGuard) IsExceeded() bool {
	if g.maxDaily == 0 {
		return true
	}
	g.refreshWindowIfExpired()
	return g.used.Load() >= g.maxDaily
}

func (g *DailyCounterGuard) CanSpend(amount uint64) bool {
	if g.maxDaily == 0 {
		return false
	}
	g.refreshWindowIfExpired()
	return g.used.Load()+amount <= g.maxDaily
}

func (g *DailyCounterGuard) Record(amount uint64) {
	g.refreshWindowIfExpired()
	g.used.Add(amount)
}

func (g *DailyCounterGuard) Used() uint64 {
	return g.used.Load()
}

type AbuseGuardConfig struct {
	PerIP                   RateLimitConfig
	Global                  RateLimitConfig
	Health                  RateLimitConfig
	UserWrite               RateLimitConfig
	UserReportPerHour       uint32
	UserReportBurst         uint32
	MaxInFlight             int
	RequestTimeout          time.Duration
	TrustedProxyHops        int
	MaxDailyEgressBytes     uint64
	MaxDailyFirestoreWrites uint64
	MaxDailyReports         uint64
}

func DefaultAbuseGuardConfig() AbuseGuardConfig {
	return AbuseGuardConfig{
		PerIP: DefaultRateLimitConfig(),
		Global: RateLimitConfig{
			PerMinute:  300,
			Burst:      100,
			MaxBuckets: 1,
		},
		Health: RateLimitConfig{
			PerMinute:  120,
			Burst:      30,
			MaxBuckets: 2048,
		},
		UserWrite: RateLimitConfig{
			PerMinute:  30,
			Burst:      10,
			MaxBuckets: 10_000,
		},
		UserReportPerHour:       5,
		UserReportBurst:         3,
		MaxInFlight:             64,
		RequestTimeout:          15 * time.Second,
		TrustedProxyHops:        1,
		MaxDailyEgressBytes:     250 * 1024 * 1024,
		MaxDailyFirestoreWrites: 5_000,
		MaxDailyReports:         50,
	}
}

type AbuseGuard struct {
	RateLimiter       *RateLimiter
	GlobalLimiter     *RateLimiter
	HealthLimiter     *RateLimiter
	UserWriteLimiter  *RateLimiter
	UserReportLimiter *RateLimiter
	EgressBudget      *DailyCounterGuard
	WriteBudget       *DailyCounterGuard
	ReportBudget      *DailyCounterGuard
	inFlight          chan struct{}
	RequestTimeout    time.Duration
	TrustedProxyHops  int
}

func NewAbuseGuard(cfg AbuseGuardConfig) *AbuseGuard {
	globalCfg := cfg.Global
	globalCfg.MaxBuckets = 1
	return &AbuseGuard{
		RateLimiter:       NewRateLimiter(cfg.PerIP),
		GlobalLimiter:     NewRateLimiter(globalCfg),
		HealthLimiter:     NewRateLimiter(cfg.Health),
		UserWriteLimiter:  NewRateLimiter(cfg.UserWrite),
		UserReportLimiter: NewHourlyRateLimiter(cfg.UserReportPerHour, cfg.UserReportBurst, 10_000),
		EgressBudget:      NewDailyCounterGuard(cfg.MaxDailyEgressBytes),
		WriteBudget:       NewDailyCounterGuard(cfg.MaxDailyFirestoreWrites),
		ReportBudget:      NewDailyCounterGuard(cfg.MaxDailyReports),
		inFlight:          make(chan struct{}, max(cfg.MaxInFlight, 1)),
		RequestTimeout:    cfg.RequestTimeout,
		TrustedProxyHops:  max(cfg.TrustedProxyHops, 1),
	}
}

func (g *AbuseGuard) RecordEgressBytes(n uint64)     { g.EgressBudget.Record(n) }
func (g *AbuseGuard) RecordFirestoreWrites(n uint64) { g.WriteBudget.Record(n) }
func (g *AbuseGuard) RecordReportSubmitted()         { g.ReportBudget.Record(1) }
