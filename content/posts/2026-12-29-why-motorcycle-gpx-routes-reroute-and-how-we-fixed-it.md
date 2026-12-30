---
schema_version: 1
id: 2026-12-29-why-motorcycle-gpx-routes-reroute-and-how-we-fixed-it
kind: story
title: "Why Motorcycle GPX Routes Suddenly Reroute (and How We Fixed Ours)"
summary: "You load a GPX file into your GPS or phone app, and ten miles later it tries to pull you onto the interstate. Here is why that happens on popular motorcycle navigation devices and what changed across all 77 Ride Atlas routes."
published_on: 2026-12-29
pinned: false
draft: false
related_routes:
  - leander-twisted-sisters-grand-loop
  - the-three-twisted-sisters-circuit
  - us-90-marfa-to-del-rio
related_places:
  - stripes-leakey
  - frio-canyon-motorcycle-stop-bent-rim-grill
tags: [gpx, navigation, garmin, routes, hill-country]
---

You download a motorcycle GPX file for a weekend loop, load it onto your GPS or phone, and roll out of town. Twenty miles later, the navigator cheerfully tells you to turn onto the interstate instead of the farm-to-market road you actually wanted to ride.

Nothing crashed and the file imported without an error. The problem is simpler: GPX does not mean the same thing to every navigation device, and sparse points leave room for your navigator to guess.

## What is a GPX file, and what is inside?

GPX stands for GPS Exchange Format. It is an open, universal file format that works across brands, so you can plan a ride once and open it on a Garmin, BMW, TomTom, Harley, or phone app without getting locked into one ecosystem.

Under the hood, a GPX file is a plain text list of coordinates built from up to three parts. Using [The Three Twisted Sisters](/routes/the-three-twisted-sisters-circuit/) as an example:

- **Waypoints:** single pinned spots along the ride, such as [Stripes in Leakey](/places/stripes-leakey/) or the [Frio Canyon Motorcycle Stop](/places/frio-canyon-motorcycle-stop-bent-rim-grill/).
- **A Track:** a dense trail of coordinates sitting directly on the road, often hundreds or thousands of points. On the Twisted Sisters, those points sit every few dozen to a few hundred yards along RR 337, RR 335, SH 41, and RR 336, tracing the exact shape of every curve.
- **A Route:** a shorter ordered list of checkpoints (start, finish, and intermediate via or shaping points) that your navigation device connects using its own map and routing rules. If a route only lists Leakey, Camp Wood, and Leakey, your navigator can simply send you straight back along RR 337 instead of climbing RR 335, SH 41, and RR 336. Placing shaping points along each canyon road keeps the device on the full loop.

## Why navigators rewrite a route

With those three pieces in place, navigation should be simple: load the file and ride. Out on the road, though, riders keep running into the same frustrations. The file imports fine, yet the GPS cuts off a canyon leg, swaps a scenic loop for a straight highway, announces that you have arrived right after leaving the parking lot, or calls out fake stops every couple of miles. Worse, the exact same file can behave nicely in one navigation app and fall apart on your riding buddy's GPS unit.

That happens because of four quirks in how navigation devices read tracks and routes:

- **Sparse points leave gaps.** If a line has been simplified to save space, or only drops points every few miles, a routing engine fills the gaps with whatever road looks fastest on its own map. One shortcut between two points can drop an entire canyon stretch.
- **Phone apps and dedicated GPS units expect different things.** Most modern phone apps and newer devices (such as Scenic, Kurviger, Calimoto, and Rever) do best with a dense **GPX Track**. Route-first GPS units and planners (such as Garmin BaseCamp, Garmin zūmo route mode, BMW Navigator VI, and Harley-Davidson Boom! Box GTS) often expect a **GPX Route** built from shaping points.
- **Stuffing both into one default file backfires.** Many apps import duplicate rides, pick the recalculated route instead of the exact track, or choke on hardware limits. Classic Garmin zūmo units cap announced via-points at roughly 29 per route unless intermediate points are marked as silent shaping points, and the Harley-Davidson Boom! Box GTS caps imported routes at 100 points total.
- **Closed loops trigger a classic finish bug.** If a route file puts Start and Finish on the exact same coordinate, many motorcycle GPS units announce that you have arrived the moment you pull out of the parking lot.

## What an audit of all 77 Ride Atlas routes found

The same complaints show up on motorcycle forums all the time: riders downloading a GPX file, trusting it, and getting quietly rerouted off the backroads they wanted. After digging into how different navigation devices handle tracks and routes, I decided to audit all 77 routes already in Ride Atlas before changing anything, to check whether our own files actually held the line.

- **76 of the 77 routes already had dense road geometry.** Across our main Hill Country twisties, median spacing sits around 75–150 ft between points, tight enough to lock onto backroads without drifting.
- **One planned route stood out immediately.** Our planned 524-mile [Leander to Twisted Sisters Grand Loop](/routes/leander-twisted-sisters-grand-loop/) had been saved in a simplified shape with only 2,342 points (nearly a quarter-mile average spacing, about 1,180 ft, and gaps up to 3.7 miles). On the same canyon roads, [The Three Twisted Sisters](/routes/the-three-twisted-sisters-circuit/) had 3,003 points in the Twisted Sisters area, while the Grand Loop had only 693.
- **Long straight highways naturally had mile-plus straight stretches.** On open West Texas corridors like [US 90 from Marfa to Del Rio](/routes/us-90-marfa-to-del-rio/), map data only drops nodes where the road bends or meets another road, leaving 1.2–2.2 mile straight gaps that can confuse stricter map-matchers.

## What changed on Ride Atlas

To keep the line intact on both phone apps and dedicated motorcycle GPS units without breaking simple one-tap imports, I updated three things:

1. **Rebuilt the Grand Loop at full road density and added an automatic check.** The [Leander to Twisted Sisters Grand Loop](/routes/leander-twisted-sisters-grand-loop/) now follows the same roads with 14,416 points (about 190 ft average spacing, matching the original path within 60 ft across the entire 524-mile loop). Every future route added to the catalog is now automatically checked for overly sparse or simplified geometry before it goes live.
2. **Filled long straight gaps in every GPX Track.** Every default GPX download now inserts evenly spaced points along any straight stretch longer than 820 ft (250 m) without altering a single original bend, and includes authored route stops as waypoints.
3. **Added a separate GPX Route (shaping points) download.** Instead of cramming a route into the default track file and confusing phone apps, every ride now offers a second download tailored to route-first motorcycle GPS hardware. It stays at 95 points or fewer (safely under the Harley Boom! Box GTS 100-point limit) and marks intermediate points as silent shaping points so Garmin and BMW units do not announce every bend as a stop. Points are nudged slightly off tight intersections to avoid U-turn misfires, Finish sits about 500 ft from Start on closed loops, and the densified track is included inside as a visual backup.

## Which file should you grab?

- **Scenic, Kurviger, Calimoto (Exact Track), Rever, OsmAnd, Gaia GPS, DMD2, Beeline Moto, TomTom MyDrive, BMW Motorrad Connected, or Garmin zūmo XT/XT2 (Track to Trip):** Use the default **Download GPX** button.
- **Harley-Davidson Boom! Box GTS, Garmin BaseCamp / zūmo Route mode, BMW Navigator VI (Route mode), TomTom Rider route import, or MyRoute-app shaping-point planning:** Tap **GPX Route (shaping points)** right underneath the download button.

Step-by-step notes for each device live on our [How to use GPX](/how-to-use-gpx/) guide, and you can browse all updated rides on the [Rides](/routes/) page.

Ride Atlas is open source, so you can follow along and browse the full project on the [Ride Atlas GitHub repository](https://github.com/vfedoroff/central-texas-motocycle-routes-map). If a route behaves strangely on your Garmin, BMW, TomTom, Harley, or favorite phone app, please open a note on [GitHub Issues](https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues) with the route name and device model so we can keep tightening compatibility.
