package enrich

import (
	"math"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	resampleStepM    = 25.0
	turnStepThreshDg = 2.0
	minTurnAngleDeg  = 25.0
	metersPerMile    = 1609.344
)

type turnKind int

const (
	turnSweeper turnKind = iota
	turnMedium
	turnTight
)

type detectedTurn struct {
	startM   float64
	endM     float64
	midM     float64
	arcLenM  float64
	angleDeg float64
	kind     turnKind
	hairpin  bool
}

// ComputeRouteCurviness computes deterministic local turn and curviness metrics from route geometry.
func ComputeRouteCurviness(coords []catalog.Coordinate, totalMi float64) *catalog.RouteCurviness {
	if len(coords) < 4 || totalMi <= 0.1 {
		return nil
	}

	meanLat := 0.0
	for _, c := range coords {
		meanLat += c[1]
	}
	meanLat /= float64(len(coords))
	cosLat := math.Cos(meanLat * math.Pi / 180.0)
	kx := cosLat * 111320.0
	ky := 110540.0

	pts := make([][2]float64, len(coords))
	for i, c := range coords {
		pts[i] = [2]float64{c[0] * kx, c[1] * ky}
	}

	cum := make([]float64, len(pts))
	for i := 1; i < len(pts); i++ {
		cum[i] = cum[i-1] + math.Hypot(pts[i][0]-pts[i-1][0], pts[i][1]-pts[i-1][1])
	}
	totalM := cum[len(cum)-1]
	if totalM <= 100.0 {
		return nil
	}

	rpts := make([][2]float64, 0, int(totalM/resampleStepM)+2)
	seg := 0
	for d := 0.0; d < totalM; d += resampleStepM {
		for seg+1 < len(cum) && cum[seg+1] < d {
			seg++
		}
		if seg+1 >= len(cum) {
			break
		}
		span := cum[seg+1] - cum[seg]
		t := 0.0
		if span > 1e-9 {
			t = (d - cum[seg]) / span
		}
		x := pts[seg][0] + t*(pts[seg+1][0]-pts[seg][0])
		y := pts[seg][1] + t*(pts[seg+1][1]-pts[seg][1])
		rpts = append(rpts, [2]float64{x, y})
	}
	lastPt := pts[len(pts)-1]
	if len(rpts) == 0 || math.Hypot(lastPt[0]-rpts[len(rpts)-1][0], lastPt[1]-rpts[len(rpts)-1][1]) > 1.0 {
		rpts = append(rpts, lastPt)
	}
	if len(rpts) < 4 {
		return nil
	}

	headings := make([]float64, len(rpts)-1)
	for i := range headings {
		headings[i] = math.Atan2(rpts[i+1][1]-rpts[i][1], rpts[i+1][0]-rpts[i][0]) * 180.0 / math.Pi
	}
	dtheta := make([]float64, len(headings)-1)
	for i := range dtheta {
		dtheta[i] = angleDiffDeg(headings[i], headings[i+1])
	}

	var turns []detectedTurn
	i := 0
	for i < len(dtheta) {
		if math.Abs(dtheta[i]) < turnStepThreshDg {
			i++
			continue
		}
		sign := 1.0
		if dtheta[i] < 0 {
			sign = -1.0
		}
		start := i
		j := i + 1
		for j < len(dtheta) {
			sameDir := dtheta[j]*sign > 0 && math.Abs(dtheta[j]) >= 1.0
			bridge := dtheta[j]*sign >= 0 && j+1 < len(dtheta) && dtheta[j+1]*sign > 0 && math.Abs(dtheta[j+1]) >= turnStepThreshDg
			if sameDir || bridge {
				j++
			} else {
				break
			}
		}
		end := j
		i = end

		totalAngle := 0.0
		for k := start; k < end; k++ {
			totalAngle += math.Abs(dtheta[k])
		}
		if totalAngle < minTurnAngleDeg {
			continue
		}

		arcLenM := float64(end-start) * resampleStepM
		minR := 9999.0
		if end-start >= 2 {
			max50 := 0.0
			for k := start; k < end-1; k++ {
				sum := math.Abs(dtheta[k] + dtheta[k+1])
				if sum > max50 {
					max50 = sum
				}
			}
			if max50 > 0.1 {
				minR = 50.0 / (max50 * math.Pi / 180.0)
			}
		} else {
			max25 := math.Abs(dtheta[start])
			if max25 > 0.1 {
				minR = 25.0 / (max25 * math.Pi / 180.0)
			}
		}

		kind := turnSweeper
		switch {
		case minR <= 100.0 || (totalAngle >= 95.0 && minR <= 150.0):
			kind = turnTight
		case minR <= 250.0:
			kind = turnMedium
		}
		hairpin := totalAngle >= 110.0 && minR <= 100.0
		startM := float64(start) * resampleStepM
		endM := float64(end) * resampleStepM
		turns = append(turns, detectedTurn{
			startM:   startM,
			endM:     endM,
			midM:     0.5 * (startM + endM),
			arcLenM:  arcLenM,
			angleDeg: totalAngle,
			kind:     kind,
			hairpin:  hairpin,
		})
	}

	// Filter isolated 90-degree grid corners surrounded by straightaways.
	filtered := make([]detectedTurn, 0, len(turns))
	for idx, t := range turns {
		gapBefore := t.startM
		if idx > 0 {
			gapBefore = t.startM - turns[idx-1].endM
		}
		gapAfter := totalM - t.endM
		if idx+1 < len(turns) {
			gapAfter = turns[idx+1].startM - t.endM
		}
		if t.arcLenM <= 50.0 && t.angleDeg >= 65.0 && t.angleDeg <= 115.0 && gapBefore >= 150.0 && gapAfter >= 150.0 {
			continue
		}
		filtered = append(filtered, t)
	}

	var sweepers, mediumTurns, tightTurns, hairpins uint32
	weightedSum := 0.0
	twistyM := 0.0
	for _, t := range filtered {
		twistyM += t.arcLenM
		switch t.kind {
		case turnTight:
			tightTurns++
			weightedSum += 3.0
		case turnMedium:
			mediumTurns++
			weightedSum += 1.5
		case turnSweeper:
			sweepers++
			weightedSum += 0.5
		}
		if t.hairpin {
			hairpins++
		}
	}

	longestStraightM := totalM
	if len(filtered) > 0 {
		longestStraightM = filtered[0].startM
		for idx := 1; idx < len(filtered); idx++ {
			gap := filtered[idx].startM - filtered[idx-1].endM
			if gap > longestStraightM {
				longestStraightM = gap
			}
		}
		tail := totalM - filtered[len(filtered)-1].endM
		if tail > longestStraightM {
			longestStraightM = tail
		}
	}
	if longestStraightM < 0 {
		longestStraightM = 0
	}

	windowM := math.Min(5.0*metersPerMile, totalM)
	windowMi := math.Max(windowM/metersPerMile, 0.1)
	maxWindowCount := 0
	left := 0
	for right := range filtered {
		for filtered[right].midM-filtered[left].midM > windowM {
			left++
		}
		if c := right - left + 1; c > maxWindowCount {
			maxWindowCount = c
		}
	}
	peak5Mi := round1(float64(maxWindowCount) / windowMi)

	totalTurns := uint32(len(filtered))
	twistyPct := round1(math.Min((twistyM/totalM)*100.0, 100.0))
	turnsPerMile := round1(float64(totalTurns) / totalMi)
	score := round2(weightedSum / totalMi)

	level := catalog.CurvinessCruising
	switch {
	case score >= 3.2:
		level = catalog.CurvinessTechnical
	case score >= 1.6:
		level = catalog.CurvinessTwisty
	case score >= 0.8:
		level = catalog.CurvinessFlowing
	}

	return &catalog.RouteCurviness{
		TotalTurns:          totalTurns,
		TurnsPerMile:        turnsPerMile,
		Sweepers:            sweepers,
		MediumTurns:         mediumTurns,
		TightTurns:          tightTurns,
		Hairpins:            hairpins,
		TwistyPct:           twistyPct,
		LongestStraightMi:   round1(longestStraightM / metersPerMile),
		Peak5MiTurnsPerMile: peak5Mi,
		Score:               score,
		Level:               level,
	}
}

func angleDiffDeg(a, b float64) float64 {
	d := math.Mod(b-a, 360.0)
	if d > 180.0 {
		d -= 360.0
	}
	if d <= -180.0 {
		d += 360.0
	}
	return d
}

func round1(v float64) float64 { return math.Round(v*10.0) / 10.0 }
func round2(v float64) float64 { return math.Round(v*100.0) / 100.0 }
