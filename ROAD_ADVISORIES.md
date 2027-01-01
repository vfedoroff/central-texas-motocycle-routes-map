# Ride Atlas Road Advisories Guide

`content/states/{code}/road-advisories.json` stores curated, non-TxDOT road status advisories (county roads, low-water crossings, state-park gates, local bridge closures, and verified gravel or chip-seal warnings) that do not appear in the live TxDOT DriveTexas feed.

Automated CI validates this file on every build, exports public alerts to `/data/manual-conditions.json`, and merges active advisories into both the web map UI and `GET /api/v1/conditions` (ready for iOS).

---

## Files

- Authored data file (Texas): [`content/states/tx/road-advisories.json`](content/states/tx/road-advisories.json)
- JSON Schema (draft `2020-12`): [`config/road-advisories.schema.json`](config/road-advisories.schema.json)
- Validator & date resolution: `internal/catalog` (`mise run validate` / `go run ./cmd/atlas validate`)

---

## Field Reference

### Root Object

| Field | Required | Description |
| :--- | :--- | :--- |
| `schema_version` | Yes | Must be `1`. |
| `comment` | No | Internal file-level note for maintainers/agents (`<= 1000` chars). Stripped from public outputs. |
| `advisories` | Yes | Array of advisory objects, sorted deterministically by `id`. |

### Advisory Object

| Field | Required | Constraints & Meaning |
| :--- | :--- | :--- |
| `id` | Yes | Unique kebab-case identifier (`^[a-z0-9]+(?:-[a-z0-9]+)*$`, `<= 120` chars). |
| `road` | Yes | Public road or crossing name (`1..=120` chars), e.g. `"Willow City Loop"` or `"CR 308"`. |
| `type` | Yes | Single-letter condition code: `Z` (Road closed), `C` (Construction / work), `D` (Road damage), `F` (Flooding / low-water crossing), `A` (Accident / incident), `O` (Other). |
| `seal` | No | Boolean (`false` by default). Set `true` for chip-seal, seal coat, or fresh loose gravel. |
| `from` / `to` | No | Optional segment endpoints (`<= 120` chars each), e.g. `"TX-16"` to `"FM 1323"`. |
| `desc` | Yes | Plain-text public summary shown to riders (`1..=500` chars). **Must not contain `<` or `>`** (no HTML). |
| `detour` | No | Boolean (`false` by default). Set `true` if a signed detour is in place. |
| `route_ids` | No | Unique kebab-case IDs matching route files in `content/states/{code}/routes/*.json`. |
| `lat` / `lon` | No | Optional WGS84 marker coordinates (`lat` in `-90..=90`, `lon` in `-180..=180`; checked against the state's `valid_bounds`). Both must be provided together. |
| `state` | No | Optional 2-letter lowercase state code (inferred from directory path if omitted). |
| `jurisdiction_id` | No | Optional jurisdiction ID matching `content/states/{code}/jurisdictions.json`. |
| `source_label` | Yes | Public attribution (`1..=120` chars), e.g. `"Gillespie County Road Dept"`. |
| `source_url` | No | Optional `https://` reference URL (`<= 512` chars, no whitespace). |
| `verified_on` | Yes | ISO date `YYYY-MM-DD` when the source was verified. |
| `valid_until` | *One of* | Inclusive end date `YYYY-MM-DD` (`>= verified_on`, max `180` days after `verified_on`). |
| `valid_for_days` | *One of* | Integer `1..=180`; resolved to `valid_until = verified_on + valid_for_days`. Specify **either** `valid_until` **or** `valid_for_days`, never both. |
| `comment` | No | Internal note (`<= 1000` chars) for maintainers/agents. Stripped from all public JSON/API responses. |

---

## Lifecycle & Expiration Rules

- **Automatic expiration in runtime:** The UI and Go API compare each entry's resolved `valid_until` against the current date in the state's configured timezone (e.g. `America/Chicago` for Texas). Once `today > valid_until`, the advisory automatically disappears from the map, `Alerts` panel, route details, and `/api/v1/conditions` without needing an immediate emergency rebuild.
- **Validation behavior (`mise run validate`):**
  - Unknown fields (`deny_unknown_fields`), invalid dates, specifying both or neither of `valid_until`/`valid_for_days`, `> 180` day spans, invalid coordinates, `<`/`>` in `desc`, non-HTTPS `source_url`, or nonexistent `route_ids` fail validation with an **Error**.
  - Expired entries (`valid_until < today`) emit a **Warning** (`expired_road_advisory`) without failing CI builds, reminding agents/maintainers to prune or re-verify stale records on the next update.

---

## Example Entry (Illustrative Only)

```json
{
  "schema_version": 1,
  "comment": "Curated non-TxDOT advisories verified from county notices.",
  "advisories": [
    {
      "id": "gillespie-willow-city-culvert-2026-12",
      "road": "Willow City Loop",
      "type": "C",
      "seal": false,
      "from": "TX-16",
      "to": "FM 1323",
      "desc": "County crew repairing culvert near north cattle guard; expect loose gravel on one lane.",
      "detour": false,
      "route_ids": ["willow-city-loop-enchanted-rock-run"],
      "lat": 30.4374,
      "lon": -98.8486,
      "source_label": "Gillespie County Road Dept",
      "source_url": "https://www.gillespiecounty.org/",
      "verified_on": "2026-12-16",
      "valid_for_days": 14,
      "comment": "County notice posted 2026-12-16; recheck after 2026-12-30."
    }
  ]
}
```

---

## AI Agent Generation Checklist

When an automated agent updates [`content/states/tx/road-advisories.json`](content/states/tx/road-advisories.json):

1. **Read the contract first:** Inspect [`config/road-advisories.schema.json`](config/road-advisories.schema.json) and existing [`content/states/tx/road-advisories.json`](content/states/tx/road-advisories.json).
2. **Collect valid route IDs:** Check filenames in `content/states/tx/routes/*.json` so every `route_ids` entry exactly matches an existing route ID.
3. **Avoid fabrication or TxDOT duplication:** Only record factual advisories backed by a real county, park, municipal, or rider-report source. Prefer non-TxDOT gaps (county/park roads, low-water crossings) rather than duplicating live state highway alerts already covered by DriveTexas.
4. **Enforce freshness & prune stale entries:** Remove entries whose `valid_until` has passed (unless re-verified from the source with a new `verified_on`), and use `comment` to document verification context and follow-up dates.
5. **Format deterministically:** Sort `advisories` alphabetically by `id` and format JSON with 2-space indentation and a trailing newline.
6. **Validate before committing:** Run:
   ```bash
   mise run validate
   ```
   Confirm zero errors before staging and committing.
