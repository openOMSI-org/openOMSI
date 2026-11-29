# Dedicated-server AI crossing follow-up

The multiplayer report included vehicles standing indefinitely across several maps.
Server logs explicitly recorded vehicles waiting over 20 seconds for somebody on
foot. The supplied performance capture was for `1121ef81`, before this correction.

## Reproduced cause

`PeopleSim::may_cross` treated every vehicle as a circle whose radius was half its
length plus 1.5 m. A stationary 12 m bus in the adjacent lane therefore appeared
to occupy a crossing 4 m to its side, even though its actual body did not touch it.
A pedestrian could remain in the other lane waiting for that bus, while an
approaching vehicle waited for the pedestrian. Increasing the server tick budget
cannot release this mutual wait.

The crossing query now retains each body's width, heading and bounding-box centre
and uses its oriented footprint with pedestrian clearance. The player's bus and
its articulated sections use the same body geometry as pedestrian avoidance.
Approaching-vehicle time gaps, crossing lights and actual obstructions still apply;
there is no timeout that tells traffic to drive through people.

## Synthetic regression

The fixture uses generated vehicle/human definitions and production `TrafficSim`
and `PeopleSim` updates, without original map assets or rendering. It places a
stationary bus in an adjacent lane, a pedestrian at the crossing entrance and an
approaching vehicle. Each run covers 45 seconds at 15, 30 or 60 simulation updates
per second.

Restoring the old circular occupancy condition makes the scene fail: at 15 Hz the
pedestrian remains at x=1.32 m, the approaching vehicle reaches only y=51.59 m and
stands for 40.04 seconds. With the oriented footprint the pedestrian clears the
road and the vehicle progresses beyond y=100 m at all three rates. A separate
regression keeps vehicles genuinely over the crossing blocking it, including a
bus rotated across the road. Existing moving-vehicle and island-crossing checks
also remain in the people suite.

This reproduces one cause consistent with the reported waits. It does not establish
that every unexplained stop on every map has the same cause, or validate pavement
geometry visually.

## Supplied Windows performance capture

Grundorf, 1989-05-30 09:00, traffic limit 160, passengers/timetable enabled,
512 human limit, two clients in all 60 observed connection samples. Three
consecutive 120-second measurements followed 120 seconds of warm-up.

| Run | Mean TPS | Tick p95 / p99 (ms) | Process CPU / total machine (%) | Mean / peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: |
| 1 | 60.05 | 9.98 / 10.56 | 88.72 / 4.44 | 286.55 / 286.66 |
| 2 | 60.01 | 8.64 / 9.02 | 87.28 / 4.36 | 286.53 / 286.53 |
| 3 | 60.03 | 6.04 / 6.53 | 72.64 / 3.63 | 286.87 / 286.95 |

Process CPU is expressed relative to one logical core; total-machine CPU divides
by 20 logical processors. Tick percentiles cover the server's last 1,024 ticks,
not all measured ticks. These are consecutive runs of the same process, not
independent restarts. The operator supplied the commit identifier. These are
measurements of `1121ef81`, not performance measurements of this follow-up or a
matched comparison against another build.

## Cost and scope of the crossing correction

The correction does not increase traffic density, human limits or the 60 Hz host
target. It adds no worker thread, network message, disk I/O or graphical work.
It reuses the existing crossing query and body buffers. A conservative cheap
bound rejects distant bodies before their oriented-footprint calculation;
that bound contains the expanded rectangle even when rotated.

A manual production-query microbenchmark scans the same 160 non-blocking vehicle
bodies on this Linux machine. After one warm-up batch, seven batches each execute
10,000 `PeopleSim::may_cross` calls. Inputs, build profile and query decisions are
identical. Restoring the former circular occupancy condition gives 565.9–582.6 ns
per query (median 576.5 ns); the corrected condition with the cheap bound gives
553.9–563.5 ns (median 556.5 ns). No slowdown was observed in this specific query
workload. The difference is small and is not claimed as a server-wide speedup.

Run the ignored measurement with:

```sh
cargo test --locked -p omsi-sim --lib crossing_query_cost -- --ignored --nocapture
```

This measures the crossing query, not complete Windows server TPS, CPU or RSS.
The earlier Windows field capture and this synthetic query measurement must not
be presented as a before/after whole-server benchmark. Actual obstructions and
nearby rotated bodies remain covered by the functional regressions.

## Other prolonged pauses

The supplied logs identify waits for people; they do not identify a second root
cause. The shared simulation also has waits for lights, occupied junction exits,
priority, queued vehicles, scenery and timetable dwell. Existing scenarios cover
resumption after an exit clears, light changes and right-of-way deadlock recovery.
The crossing fix does not disable those safety rules or establish that every
reported pause is resolved. Other unexplained prolonged stops remain a follow-up.
