---
schema_version: 1
id: 2026-12-27-a-new-map-first-ride-atlas
kind: announcement
title: "Ride Atlas Has a New Design — Starting With the Map"
summary: "The old Ride Atlas had too much text, buried the map behind links, and made searching by road or ZIP code frustrating. Here is what changed in the new map-first redesign."
published_on: 2026-12-27
pinned: false
draft: false
cover_photo:
  path: content/media/posts/2026-12-27-a-new-map-first-ride-atlas-cover.jpg
  alt: "A motorcyclist beside a dark touring bike at a Texas Hill Country limestone overlook studying a folded road map overlooking winding cedar-lined curves"
  credit: "Ride Atlas"
  rights: "CC BY 4.0"
related_routes:
  - lime-creek-road-lake-travis-loop
  - the-three-twisted-sisters-circuit
  - willow-city-loop-enchanted-rock-run
  - devil-s-backbone-scenic-ridge
related_places:
  - regency-bridge
  - luckenbach-texas
  - frio-canyon-motorcycle-stop-bent-rim-grill
tags: [announcement, design, map, search, gpx, cell-coverage]
---

Ride Atlas has a new design, and the honest reason is simple: the old layout got in its own way. If you opened the home page, you hit a wall of text, banners, and competing links before seeing a single road. It was hard to tell at a glance what the site was for, hard to find a specific road or town, and easy to miss half the catalog because stops started switched off. An atlas should start with a map.

So I rebuilt the site around the interactive map while keeping every static route, stop, and guide page intact. Here is what changed for riders.

## 1. The live map is now front and center

The [home page](/) now opens directly with the interactive map, with all 41 rides, 196 stops, and active road alerts already turned on. You can pan and zoom right from the first screen, then open the [full interactive map](/map/) carrying your exact view and active filters.

Navigation is now the same five plain links on every page: Map, Rides, Stops, Road Alerts, and Blog. On phones, the menu mirrors those exact five links with nothing hidden behind extra icons, and background pages like About, Data Sources, Privacy Policy, and How to use GPX sit in the footer where they belong.

## 2. One search bar across the whole site

Before this update, search was limited and could not handle road numbers or towns reliably. Now the same search bar sits in the header, on the home page, and on the map.

- Type a road name or number (`RM 337`, `1431`, `Lime Creek`) to jump straight to rides over that road.
- Type a town (`Llano`, `Fredericksburg`, `Brady`) or stop name like [Regency Bridge](/map/?kind=place&id=regency-bridge) to see matching stops grouped separately from rides.
- Search road alerts by highway or town, and search blog posts by title or topic.
- Enter a 5-digit Texas ZIP code (such as `78701`) and search hands it straight to the near-me distance filter instead of telling you nothing matched.

## 3. Find rides near you instead of guessing a starting town

The old starting-city dropdown on the routes list did not help much: most towns only held one or two loops, and picking one hid nearly the entire catalog. I removed it.

In its place, [Rides](/routes/), [Stops](/places/), and the [map](/map/) share one filter system. Use your current location or enter any Texas ZIP code with a 10, 25, 50, or 100 mile radius (powered by an offline table of Texas ZIP centroids, so it works without external geocoding calls). On Rides you can also filter by distance, ride character, and road surface, with live match counts on each option. On Stops you can filter by category, town, and distance. Active filters travel in the URL between the map and the list pages.

## 4. Area-wide cellular dead zones and clearer road alerts

The [No Cell layer](/map/?layers=routes,places,alerts,deadzones) used to appear as thin lines clipped along individual routes. It now draws actual FCC coverage zones across Central Texas and West Texas, separating no-service pockets from weak or single-carrier areas, with a quick toggle right on the map. The 52 verified motorcycle repair shops and rider-filtered fuel stops stay one toggle away in the same map controls.

On the [Road Alerts](/alerts/) page, the map now zooms straight to active alerts instead of showing the entire Southwest, and live TxDOT highway notices sit alongside curated county road advisories as readable text.

## 5. Clearer route and stop pages, with free GPX first

Every route card and route page now shows an estimated ride time and starting point alongside distance. On every ride page and map drawer, **Download GPX** comes first (always free, no login required), followed by Open in Google Maps, with a link to a plain-English [How to use GPX](/how-to-use-gpx/) guide. Riding terms like *Twisty*, *Technical*, *chip seal*, and *RM/FM* now carry short definitions where they appear.

All 196 [Stops](/places/) now include static map previews for cards and link previews, cleaner town info, verified hours or phone numbers where the data exists, and backlinks to the rides that pass them.

## Try it out

Open the [interactive map](/map/) or browse the updated [Rides](/routes/) list. If you spot a broken link, a missing stop, or a layout snag on your phone, let me know on [GitHub Issues](https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues).
