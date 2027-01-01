package catalog

import "math"

type Spur struct {
	StartIndex int
	EndIndex   int
	LengthM    float64
	GapM       float64
}

func DistM(p1, p2 Coordinate) float64 {
	dx := (p1[0] - p2[0]) * math.Cos(p1[1]*math.Pi/180.0) * 111320.0
	dy := (p1[1] - p2[1]) * 110540.0
	return math.Hypot(dx, dy)
}

func DetectSpurs(coords []Coordinate) []Spur {
	return DetectSpursWithParams(coords, 80.0, 5000.0, 40.0, 400)
}

func DetectSpursWithParams(coords []Coordinate, minTrackLen, maxTrackLen, maxGap float64, maxLookahead int) []Spur {
	n := len(coords)
	if n < 5 {
		return nil
	}
	cum := make([]float64, n)
	for i := 1; i < n; i++ {
		cum[i] = cum[i-1] + DistM(coords[i-1], coords[i])
	}

	var spurs []Spur
	i := 0
	for i < n-4 {
		var best *Spur
		limit := min(i+maxLookahead, n)
		for j := i + 4; j < limit; j++ {
			tLen := cum[j] - cum[i]
			if tLen > maxTrackLen {
				break
			}
			if tLen >= minTrackLen {
				sLen := DistM(coords[i], coords[j])
				if sLen <= maxGap {
					best = &Spur{
						StartIndex: i,
						EndIndex:   j,
						LengthM:    tLen,
						GapM:       sLen,
					}
					break
				}
			}
		}
		if best != nil {
			i = best.EndIndex
			spurs = append(spurs, *best)
		} else {
			i++
		}
	}
	return spurs
}
