# Road vehicle physics: OMSI 2's model and the realistic road model

openOMSI drives road vehicles with OMSI 2's model. The **Realistic road physics** setting that
chose the other model is withdrawn for now: players who had it on drove on ice and snow far
from OMSI 2 (the bus spun on the handbrake like a cardboard box), so the game no longer offers
it, and a `realistic_road_physics=1` an older build saved in the settings file is ignored. The
realistic model stays in the code for development only, behind the developer flag
`OMSI_REALISTIC_ROAD=1`:

* **The game: OMSI 2's original physics.** The aim is compatibility with OMSI 2.2.032,
  not modern vehicle engineering: the bus follows its wheels until the bend asks more than the
  road's grip, the vehicle scripts make the air drag, and no road unevenness or wind is added.
* **Developer flag only: openOMSI's realistic road model.** Slip-angle tyres (a stretched-string contact patch
  with the friction ellipse), grip, rolling resistance and roughness by surface, and the wind.

No graphics mode, preset or renderer selects a model (a test reads every graphics mode with an
old `realistic_road_physics=1` and finds it ignored). The flag also switches the rail extras
beyond the original (pantograph against the wire, the tram body on its springs, the AI trams'
power curve, and for a train its scripts drive the grade, the curve's and the air's drag and the
adhesion of its wheels, which Omsi.exe leaves out: `rail::dynamics::step_original`;
`rail::realistic`), which are not part of this document. The log says which model the player's bus runs and where that came from
(`physics: OMSI 2 original physics; new bodies take ...`).

## What differs between the two models

| Part of the physics | OMSI 2 model (off) | Realistic model (on) | Shared |
|---|---|---|---|
| Lateral tyre force | `hold_across`: two states, *holding* (the body follows its wheels; a tyre may pass up to 8x its grip for the moment a quick steering input takes) and *sliding* (each tyre at most mu x load until every tyre's side speed is under 0.1 m/s) | `slip_across`: stretched-string patch, cornering stiffness of a measured city-bus tyre by its load, a twin pair's 1.91 times one tyre's, the steer axle's in series with the steering's give (0.064° per kN), relaxation 0.9 radii, friction ellipse | - |
| A sliding (locked / spinning) wheel | full mu N along and, separately, up to mu N across (no ellipse); the wheel's turning takes mu N along. It lets go, slides and grips again by Omsi.exe's law, one step a tick of 1/60 s (`rigid::wheel_step`) | Coulomb friction against the slide, along and across together, mu N in all (`tyre::sliding`); the wheel's turning takes the same force along (`Contact::sliding_pull`), its spin, locking and regrip in every substep (`advance_spin`) | - |
| Longitudinal force, standing hold | - | - | drive from `M_Wheel`, brakes from `Axle_Brakeforce_*`, static hold shared by brake capacity |
| Grip by weather | OMSI's friction for each tyre (`omsi_tyre_mu`): the ground's moisture, the water standing in the puddles, the temperature and the rain | road grip from `StreetCond` and temperature (`road_grip_for`), times the surface's factor (`realism::grip_scale`) | - |
| Grip by surface (`Axle_SurfaceID`) | OMSI's, per tyre, with the texture's `[moisture]` and `[puddles]` | by surface | - |
| Rolling resistance | `[rollwiderstand]` as given, split over the wheels, none without it | the same, scaled by surface, speed and load | - |
| Air drag | none of the body's own: the scripts add it to the brake force (`bremse.osc`) | only what the weather changes (wind, air density) on top of the scripts' | - |
| Road roughness | none | ISO 8608 profile by surface | - |
| Pitch under drive and brakes | the tyres' pull times the centre of gravity's height, plus the wheel torques (lever a radius longer) | the pull times the height only | - |
| Suspension, body damping of pitch and roll | - | - | `achse_feder`, `achse_daempfer`, `achse_maxforce` as OMSI's strut; sin(x)/x damping per OMSI frame |
| Steering geometry | - | - | every axle aimed at the turning centre on `[rot_pnt_long]`, `[inv_min_turnradius]` the full lock |
| Articulated rear sections | - | the joint of a bus pushed by its rear section is damped (`rigid::joint::hydraulic_damping`) unless a script declares `articulation_<n>_damping` | the player's road vehicle with one part behind it: a body of its own, held by the joint (`rigid::joint`). Otherwise following the joint, with drive, brakes, weight and mass handed to the front body (`CoupledPart`) |
| ABS, ASR | - | - | the vehicle's own scripts (read `Wheel_RotationSpeed_*`, write brake/throttle) |

What only the realistic model reads - the wind, the air's density, the road's wetness beside its
grip - leaves OMSI 2's model's result unchanged to the bit (a test brakes the same bus in a bend
on wet cobbles in a gale and on asphalt in still air, with the grip held). The surface under a tyre
the OMSI 2 model reads too, for OMSI's grip on it, once the vehicle hands the body the weather
(`RigidBody::ground`). The two
models share the drive and brake forces, the struts and the steering geometry; how a wheel lets go
of the road, slides and grips again, the lateral tyre force, rolling-resistance scaling, air,
roughness, surface grip and the drive torques' pitch are each the model's own.

A `.bus` file read again keeps the model, the weather's grip and the tag-axle override.

## Where the numbers come from

There is no public specification of OMSI 2's physics. Each value is marked with what it rests
on: **D** documented by the original's own files or community documentation, **B** replicated
from the original's behaviour by openOMSI contributors, **M** measured on a real vehicle's part
and published, **C** calculated in a published source, **E** an openOMSI estimate or fallback,
**U** unknown.

### `.bus` keywords

| Keyword | Meaning and unit as used | Source | Default here when missing |
|---|---|---|---|
| `[mass]` | vehicle mass, t (values over 100 read as kg) | D (forum "Physikalische Fahrzeugdaten": "Masse in t") | none; at least 500 kg (E) |
| `[momentofintertia]` | inertia, t m², three values: pitch, yaw, roll in OMSI's y-up frame | D (unit), B (order) | values under 5000 scaled x1000 (E); at least 100 kg m² (E) |
| `[schwerpunkt]` | height of the centre of gravity over the ground, m | D | 1.0 m (E) |
| `[rollwiderstand]` | rolling resistance, a constant force, N | D ("als Kraft in N") | 0 - OMSI leaves it at 0 (B; was 0.008 m g before #4207) |
| `[rot_pnt_long]` | longitudinal coordinate of the point the bus turns about, m | D | - |
| `[inv_min_turnradius]` | 1 / minimum turning radius, tan(max steer) / s, 1/m | D ("inv_turnradius = tan(alpha)/s") | from a 10-60 deg lock (E) |
| `achse_long` | axle position along the bus, m | D | - |
| `achse_minwidth`, `achse_maxwidth` | width of the tyres' contact band (inner / outer), m; the spring is measured mid-band, it turns the body from maxwidth / 2 | D (maxwidth "ungefähr die Busbreite"), B | maxwidth / 2 x 0.85 (E) |
| `achse_raddurchmesser` | wheel diameter, m | D | at least 0.3 m (E) |
| `achse_feder` | spring rate per side, kN/m | D ("PRO SEITE in kN/m") | 150 kN/m (E) |
| `achse_maxforce` | the strut's maximum load, kN | D ("Höchstbelastung in kN") | 200 kN (E) |
| `achse_daempfer` | damper rate, kN s/m | D | 12 kN s/m (E) |
| `achse_antrieb` | driven axle (0/1) | D | 0 |
| `achse_inertia_inv` | inverse rotational inertia of the wheel | B (LoadFromFile default) | 0.002 (B) |

Static wheel loads balance the vehicle's weight and centre of gravity. When three or more
axles make the load split indeterminate, the axle spring rates determine how that weight is
shared; an axle that would otherwise need to pull on the body is left unloaded.

### Script variables

| Variable | As used | Source |
|---|---|---|
| `M_Wheel` | drive torque at the driven wheels, N m, shared by every driven wheel of the train | B |
| `Axle_Brakeforce_<a>_<L/R>` | brake force per wheel, N; the stock `bremse.osc` adds the air drag here | B, D (scripts) |
| `Wheel_RotationSpeed_<a>_<L/R>` | wheel turning, read by the ABS/ASR scripts | D (NL202 ABS/ASR thread) |
| `StreetCond` | 0 dry .. 1 wet .. 2 snow; above 1 under snow, the water on it | D (sound configurations fade over 0..1 and 1..2), E (the meaning of the fraction) |
| `Axle_SurfaceID_<a>_<L/R>` | `[surface]` id of what the tyre rolls on (the low five bits of OMSI's surface byte); the tyre's grip in both models | B |
| `Axle_Springfactor_<a>_<L/R>` | spring rate factor (air suspension pressure) | B |

### Physics constants

| Constant | Value | Source |
|---|---|---|
| OMSI 2 model: tyre grip, dry | asphalt (0) 0.78, concrete (1, 16) 0.85, cobbles (2, 15) 0.7, gravel (5) 0.65, dirt, grass and the rest 0.5 | B (one μ for rolling and sliding) |
| OMSI 2 model: wet | a texture with `[moisture]` (or `[puddles]`) whose ground's moisture (the first `[groundwet]`, the road's wetness here) over 79 passes 0.1: asphalt and concrete 0.73, cobbles 0.4; a texture without stays dry | B (the surface byte gets 0x20 and 0x40 from the texture's `.cfg`) |
| OMSI 2 model: standing water | a `[puddles]` texture with the third `[groundwet]` (`Bodennaesse`) over 255 past 0.2: 0.65 on asphalt and concrete | B (the three `[groundwet]` values in that order) |
| OMSI 2 model: ice | wet below -5 degC, or wet in rain below 0: 0.2 at -10 degC to 0.15 at 0 on asphalt, concrete and cobbles; `[surface]` 9 always | B |
| OMSI 2 model: snow | `[surface]` 6 and 7: 0.3 at -5 degC to 0.2 at 5, 0.15 in rain; 8: 0.2 to 0.26. Under the weather's snow every tyre is on snow (OMSI swaps each texture for its winter one, as a rule `[surface]` 6) | B; the swap to snow for every texture is E |
| OMSI 2 model: the body's own grip (coupled parts, trailers) | OMSI's for the surface byte 0x30 with no puddle | B |
| OMSI 2 model: puddle depth under the tyre | none measured (-3, OMSI's "none") | E: OMSI also reads a puddle under the tyre (100 x depth over 0.2 is 0.65; ice in one 0.125 to 0.05) that openOMSI's physics does not model |
| Realistic model: grip, dry / wet / snow / black ice | 0.85 / 0.60 / 0.30 at StreetCond 2 / 0.12 below -2.5 degC | E (truck tyre textbook values) |
| OMSI 2 model: the wheels' step | 1/60 s, the simulation's tick, as the scripts run | E: a choice, for the scripts' clock: they set the brake force and read the wheels once a tick. Omsi.exe steps its wheels once a picture, however long that is (the pitch and roll damping below takes 1/30 s for it). As a check, not the reason: the stock NL202's anti-lock brakes cut in 14 times a stop with it, 16 times in the recording of item 6, 26 times with 1/30 s |
| Holding / sliding switch, 8x reach, 0.1 m/s return | as in `hold_across` | B |
| Pitch and roll damping, sin(x)/x per 1/30 s frame | x = 1.5 sqrt(springs / mass) frame | B |
| Realistic model: one tyre's cornering stiffness | 88.7 kN/rad at 10 kN, 158.7 at 20, 201.9 at 30 | M (a 12R22.5; `tyre_cornering_stiffness`) |
| Realistic model: a twin pair's | 1.91 x one tyre's at the same load per tyre | M (`TWIN_PAIR`) |
| Realistic model: the steering's give on the steer axle | 0.064° per kN of side force | C (from a truck handbook's calculated reference axle; `STEERING_GIVE`) |
| Realistic model: which axles run twins | by the axle's role (`runs_twin_tyres`) | E: a `.bus` file does not say |
| Realistic model: the tyres' relaxation length | 0.9 radii | E |
| Surface grip, rolling and roughness factors | realistic model only | E (`realism.rs`) |

OMSI 2 gives a tyre one friction coefficient, rolling and sliding alike. Before this revision the OMSI 2 model held the estimates above
for every surface (0.85 dry, 0.6 wet whatever the texture).

## History of the OMSI 2 model in openOMSI

| Revision | What the OMSI 2 model was |
|---|---|
| first public release, 0.1.7 (cd5232a) | follow-the-wheels lateral rule, `road_grip` with today's estimated values (and its snow bug, below), default rolling resistance 0.008 m g |
| dd22eeb (30 Sep), so in 0.2.30 | OMSI's strut; a wheel in the air drops the holding state |
| parent of 68b1968 | as 0.2.30 plus the road model's surfaces (b56d1a8) |
| 68b1968 (21 Oct) | slip-angle tyres made the default; OMSI's rule behind `OMSI_CLASSIC_TYRES=1` |
| f6b315b (22 Oct) | OMSI's rule the default again; the slip-angle tyres behind the opt-in setting |
| 0.3.52, 0.3.54 | as f6b315b (articulated driven-wheel slip from 8ef1705 later) |
| upstream main (Dec) | no air drag of the body's own and no default rolling resistance (#4207), wheel torques in the pitch for OMSI 2's model only (#4639), no settling of a braked standing bus (#4683), roads that stay wet below 0 degC (#4677) |
| this change (Dec) | the fixes below |

An older revision is not a reference in itself: each step above was made to match a reading of the
original, and the comparison that settles it is against OMSI 2.2.032 driving the same bus.

## Defects found and fixed here

Measured on the test bus of `rigid::tests` (10.2 t, two axles, SD202-like data), 60 fps unless said.

1. **A snow-covered road was black ice (both models).** Snow with no water on it reads
   `StreetCond` 1.0, as a soaked road does, and below -2.5 degC the grip took it for a frozen
   film: 0.12 on every road of a winter map with `[snowOnRoad]`, a quarter of what the same snow
   gave with a little water (0.51 at 1.3). The host now carries `snow_on_road`, and snow is snow
   (0.60 at 1, as just above 1 it always was). Present since the first public release.
2. **Realistic model: a bus braking into a bend on locked wheels turned round.** A sliding
   wheel gave nothing across. Peak yaw against the steering's, 40 km/h bend, wheels locking:

   | | dry | wet | snow | ice |
   |---|---|---|---|---|
   | before | 1.20 | 5.24 | 10.64 | 14.69 (ends at -48 deg) |
   | after | 1.02 | 0.93 | 0.55 | 1.49 |

   With pulsed (ABS-like) brakes it went from 4.6-7.0 to at most 1.56, and the result no longer
   depends on the frame rate (wet: 34 deg turned at 30 fps against 45 at 144 before). Straight-line
   stopping distances are unchanged. OMSI 2's model was not affected and is not changed: it never
   passes 1.0 in the same tests.
3. **A `.bus` file read again dropped the tag-axle override** (and took the default model and a
   dry road until the next frame).
4. **Puddle grip follows current road wetness.** Rain and melting snow add water, and the
   game's air, wind and sunlight model dries the road when temperatures rise above freezing.
   A soaked road has 115 units of standing water, and the amount falls to zero as it dries.
5. **Realistic model: a sliding wheel rubbed along its tyre, and its turning took a force the
   road did not give.** The friction of item 2 mixed mu N along the tyre with mu N against the
   slide, weighted by the slide along against the slide across, while the wheel's turning took
   mu N along whatever the tyre slid across. A locked wheel sliding sideways (the bus turned
   across its path) then rubbed along its tyre and hardly against its slide, and a wheel that
   slid across while its brake was beyond the grip never developed the slide along that would
   carry its brake. Now the friction is Coulomb against the slide and the wheel's turning takes
   the same force along. Against references that know nothing of openOMSI's tyres
   (`rigid::tests::sliding`):

   | | before | now | reference |
   |---|---|---|---|
   | rear axle locked on ice at 40 km/h: peak yaw rate | 49 °/s | 27 °/s | single-track model 28 °/s |
   | the same: heading after 7 s | 155° | 120° | 123° |
   | every wheel locked in a bend on ice: heading at the end | 8° (its yaw turned round) | 29° | four Coulomb contacts 28–33° |

   The NL202 and NG272 with their stock scripts, the parking brake pulled at 40 km/h on ice: 50
   and 49 °/s before, 29 and 27 °/s now. The spin itself stays: a locked rear axle on ice has no
   hold across. The bend of item 2 now peaks at 0.53–1.23 times the steering's yaw (no ABS 1.04,
   1.22, 0.99, 0.53 dry to ice); straight-line stopping is unchanged, and so is OMSI 2's model.
6. **OMSI 2's model: a wheel at the limit of its grip did not behave as in OMSI 2.** Omsi.exe steps
   its wheels once a picture; here they stepped with the body, every 4 ms. A wheel that lets go
   still turns as fast as the road ran a step ago, so for one step it pushes the braked bus on and
   drops well under the road's speed. In a step of 4 ms that is hardly anything, and the stock
   buses' anti-lock brakes, which answer a wheel 10 rpm too slow, mostly stayed silent. Now the
   wheels step once a tick (1/60 s) by Omsi.exe's law: with the load of the step before, since it
   reckons that after its wheels; the slide held against the one kept from the step before, not
   against one worked out anew; and no margin above mu N. A wheel that comes down again passes
   nothing on until its next step, as there. Held against four straight full stops of the stock
   NL202 recorded in OMSI 2 (from 23 to 30 km/h, pictures of 22 to 45 ms):

   | mean of the four | OMSI 2 | before | now | the same law at the recorded picture |
   |---|---|---|---|---|
   | slowing | 5.5 m/s² | 6.3 m/s² | 6.0 m/s² | 5.4 m/s² |
   | times a wheel fell 10 rpm behind | 16 | 6 | 14 | 17 |

   So the law is Omsi.exe's, and at sixty ticks a second it brakes about 0.5 m/s² harder than OMSI 2
   did at 22 to 45 pictures; how OMSI 2 brakes at sixty was not recorded. One stop alone is no finer
   a measure than about 0.4 m/s². Two more stops were braked in a bend and are not in the table: 4.4
   and 4.4 m/s² in OMSI 2, where the same law gave 5.1 and 5.0 on the straight.

   Not as in OMSI 2, on purpose: below 0.15 m/s a tyre still holds like static friction and only a
   drive stronger than its brake makes it let go, so that a braked bus comes to rest; Omsi.exe has
   its standing state of the whole vehicle for that. What such a tyre passes on is cut at mu N in
   every substep: uncut, its whole brake kept a bus sliding off on ice at a crawl. The driven
   wheels of a part that follows (a vehicle with two or more parts behind it) keep stepping with
   the body. And a wheel that stands under a rolling bus asks for what the slope pushes its own
   section with; Omsi.exe counts the pull of the section behind in there too, which here comes
   after the wheels.

## Frame rate in OMSI 2's model

The body runs substeps of the same length (4.2 ms) at 30, 60, 120 and 144 fps and its wheels step
sixty times a second at any of them, so the result hardly depends on the frame rate: a stop just
above the grip comes out up to 4 % shorter at 144, where the substeps do not divide the wheels'
step. The game itself runs sixty ticks a second whatever it draws. Measured, braking 22 kN per wheel into a 40 km/h bend:

| Turned while braking, brake pulsed every 0.1 s | dry | wet | snow | ice |
|---|---|---|---|---|
| 30 / 60 / 120 fps (deg) | 36.2 / 36.2 / 36.1 | 40.5 / 40.4 / 40.4 | 39.0 / 39.0 / 39.0 | 52.0 / 52.0 / 52.0 |

With the brake held on a wet road it turns 26.1, 26.1 and 25.9 deg at 30, 60 and 144 fps.

The 3 deg that 30 fps differed by on a wet road in the first measurements came from the test's
own brake pulse: 50 ms on and off is one frame or two at 30 fps, so the bus was braked in another
rhythm than at 60. An ABS script that switches per frame does the same in OMSI 2, whose scripts
also run once a frame.

## Known, not changed here

* **`StreetCond` for the scripts is unchanged**: `snow_on_road` only tells the grip snow from a
  soaked road at `StreetCond` 1; the value the vehicle scripts read is the same. Only the sound
  configurations hear it otherwise under snow: the liquid water on it, none at or below 0 degC
  (`soundset::set_snowy_road`).
* **The player's articulated bus runs its rear section as a body of its own**
  (`vehicle/rear_body.rs`, `rigid/joint.rs`), as OMSI 2 runs it as a vehicle of its own: its own
  wheels, springs, tyres and riders, in both models. The joint acts on both sections at once and
  keeps them together; a bus joint (`[coupling_front_character]` of a type other than 0) holds the
  rear section's roll to the front's and stops at its angle limits. This holds for a road vehicle
  with exactly one part behind it. Not as in OMSI 2, on purpose: the joint's force reaches the
  front at once rather than a step late, and the two sections stand only once the wheels of both
  stand. Checked in unit tests (`vehicle/tests/rear_section_*.rs`), not yet against an OMSI 2
  recording; #4103 (rear swing of three-axle buses) still wants one.
* **The other rear sections follow the joint.** AI articulated buses, with no tyre model of their
  own, follow their wheels, as rail vehicles do; other players' sections stand where their game
  puts them. A player's vehicle with two or more parts behind it turns each about its joint
  (`vehicle/trailer.rs` `Swing`): the turning its wheels ask against its inertia and the
  coupling's acceleration, the difference made up by its tyres' side force up to the road's
  friction. The front section gets the reaction across the first rear part's axis (along it that
  part pulls, pushes and brakes through `CoupledPart`), averaged and held to 100 kN as OMSI does;
  the further parts' push does not reach it. Their pitch and roll are their own springs under a
  pose drawn from the joint, not a free body's.
* **ABS/ASR** are each bus's scripts (#3500); the engine only gives them the wheel speeds.
* **The stock MAN scripts' ABS in the realistic model.** Its reference is the speed over the
  ground (`Velocity_Ground`), not one taken from the wheels: once the body drifts, a wheel
  rolling freely along its tyre turns slower than that reference, the script reads every wheel
  as locked and keeps the brakes released. Braking with it into a bend on ice (NL202 data, the
  front tyres past their grip) the bus turned 94° and stopped after 86 m, against 43° and 53 m
  with an ABS that takes its reference from the fastest wheel. In OMSI 2's model the body
  follows its wheels and never drifts, so it never shows there.

## What still needs checking against OMSI 2.2.032

But for the full stops of the NL202 (item 6 of the defects above) nothing here was held against an
original installation, so nothing claims parity. Each item is
the same bus, map spot, weather and inputs in OMSI 2.2.032 and in openOMSI with the setting off:

* MAN SD200, SD202, NL202 and NG272 (articulated), plus a two-axle, a three-axle and an articulated
  mod; dry, wet, snow (`[snowOnRoad]`), "Ueberfrierende Naesse".
* Steady bends at 10, 30, 50 km/h: yaw rate, side slip, turning radius at full lock.
* Full-throttle start (wheel spin duration, ASR on the NL202), emergency stop (distance, ABS
  cycling, heading kept), braking in a bend, hill start and parking brake on 6-8 %.
* Articulated: start, braking and bends - articulation angle, rear swing (#4103).
* The same runs at 30, 60 and 144 fps, and with every graphics preset (the physics must not
  change with them).
* A frosty session with `[groundwet]` 0.25 or more, and one with freezing rain: check that
  water remains below freezing and dries after it warms up.
* Coasting from 50 km/h on the flat and 0-50 km/h, in OMSI 2.2.032, openOMSI 0.3.58 and this
  branch, with the bus's own scripts: whether the bus's brake script adds the air drag
  (#4207 leaves it to `bremse.osc`) and whether its `.bus` has `[rollwiderstand]`.
* A snow map with `[snowOnRoad]` below -3 degC: the bus must hold as on snow, not as on ice.
* Logged per frame: speed, yaw rate, lateral speed, per-wheel load and turning, `StreetCond`,
  the grip in force. `cargo run --release -p omsi-sim --example handling -- <file.bus>` gives
  the openOMSI side of a steering step.
