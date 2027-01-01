# Random traffic incidents: the design, and what of it exists

The request (#2745) is for the road events of ETS 2 in a bus simulator: now and then a crash,
a broken-down lorry or a closed lane, holding traffic up for a few minutes, with the player able
to turn them off or make them rare. This page is the design; the first part of it is in
`omsi_sim::incidents`.

## The three questions, kept apart

1. **When** an incident happens. A Poisson process: with a frequency of *r* incidents an hour,
   the wait for the next one is drawn from an exponential distribution of rate *r*. A process,
   not a timer, so that a player who has waited a long time is not "owed" an incident, and two
   in a row is possible but rare.
2. **Where and what.** The caller hands in the places it has — junctions, the midpoints of road
   segments, the map's stops — and one is chosen; then the kind (an accident, a breakdown,
   roadworks) and how long it stays. Roadworks last longest (10–30 min), an accident 2–7 min.
3. **What it does to the world.** Not in this part. A lane that the AI traffic brakes for, a
   mesh and a warning triangle on the road, the player's own route around it.

## Frequencies

| setting | incidents an hour | on the road at once |
|---|---|---|
| `off` (default) | none | — |
| `low` | 0.25 | 1 |
| `medium` | 1 | 2 |
| `high` | 3 | 4 |

`Frequency::parse` reads the words and the numbers `settings.cfg` writes, and anything it does
not understand is `off`: a mistyped setting never fills the road with crashes.

## Determinism

The scheduler is seeded (`Scheduler::new(frequency, seed)`): the same seed and the same calls
give the same incidents. That is what lets a replay show the same road again, and what a
multiplayer session needs to agree on without sending every incident over the network — the
host's seed and clock are enough.

## What exists today, and what does not

**Exists**:

* the scheduler (`crates/omsi-sim/src/incidents.rs`): frequencies, kinds and durations, wait and
  expiry logic, active cap, turning the feature off mid-drive, and setting parsing;
* `ai_incidents` (`off` / `low` / `medium` / `high`, default `off`) in `settings.cfg`, the in-game
  options window and the launcher;
* traffic integration (`crates/omsi-sim/src/ai_traffic/incidents.rs`): picks eligible street lanes
  away from junctions, existing closures, the player and AI vehicles, closes the affected lane via
  `lane_closures` so multi-lane traffic merges around it, stops approaching single-lane traffic
  until expiry, and shows a road-closure barrier mesh (`omsi_scene::barriers`).

**Does not exist yet**:

* dedicated incident props (wrecked vehicles, tow trucks, cones) beyond the shared road-closure
  barrier mesh;
* sound or HUD alerts ("an accident ahead");
* multiplayer seed/clock replication of scheduled incidents.
