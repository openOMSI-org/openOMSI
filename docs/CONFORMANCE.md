# Conformance bench: a bus here against the same bus in OMSI 2

Four manoeuvres are driven with the same bus in the original OMSI 2 and in openOMSI, both write the
same CSV, and a script prints the gap in percent. The tools are in `tools/conformance`.

**No recording of the original has been made yet.** Until one is, the table's *original* column is
empty and nothing here says how close the two games are.

| Manoeuvre | What is driven | What is measured |
| --- | --- | --- |
| `accelerate` | full throttle from standstill to 55 km/h | time from 1 to 50 km/h |
| `brake` | the same, then full brake to the stop | distance from 50 to 1 km/h |
| `coast` | the same, then no pedal down to 25 km/h | time from 50 to 30 km/h |
| `turn` | the wheel at its lock for 40 s, the throttle easing off towards 15 km/h (the stock MAN buses settle near 11) | radius of the circle the rear axle draws: speed / yaw rate |

The pedals change at 55 km/h and the measure starts at 50, so that the pedal's own travel stays out
of it.

## openOMSI's side

```sh
python3 tools/conformance/run_openomsi.py --game target/release/openomsi --root "/path/to/OMSI 2" \
  --out ~/openomsi-conformance/openomsi \
  Vehicles/MAN_SD200/MAN_SD80.bus Vehicles/MAN_NL_NG/MAN_EN92_main.bus
```

Each manoeuvre is one offscreen run with default settings, *CAVOK* weather and no traffic. The
simulation's step is 1/60 s whatever the frame rate, and a run repeats itself: with the SD80, the
D92 and the EN92, the traces of `accelerate`, `brake` and `coast` were identical to the last digit
up to the tick where their pedals part. `--straight` and `--yard` (`x,y,heading`) choose the places;
the defaults are on Berlin-Spandau, on 1 June 1992.

`OMSI_DRIVE_TRACE=<csv>` writes the trace, for any offscreen `--drive`.

## The original's side

On a Windows PC with OMSI 2, Steam running, and Rust with the Visual Studio C++ build tools:

```powershell
powershell -ExecutionPolicy Bypass -File tools\conformance\capture.ps1 -Bus MAN_SD80 -Omsi "D:\SteamLibrary\steamapps\common\OMSI 2"
```

The script has not been run with the game yet: Windows PowerShell 5.1 reads it without an error, and
it has been played through against a pretended game that starts late, starts twice, never starts or
crashes. Nor has the plugin been loaded by the original: its logic is unit-tested, it type-checks for
32-bit Windows, and a trial link on a Mac exported the four procedures under their plain names.

It builds the plugin, puts it into the game's `plugins` folder and starts the game. When the game
ends it moves the recordings to `%USERPROFILE%\openomsi-conformance\original\<Bus>` and takes the
plugin out again. It gives the game ten minutes to appear, Steam's own start included, and takes it
for ended once it has been gone for a minute. One run records one bus; `-Bus` is its `.bus` file's
name without the ending.

The script refuses a bus that already has recordings. To add a go later, record into another folder
with `-Out`, then copy the new files beside the first ones under the next free numbers: they start at
`-1` again.

In the game:

1. Berlin-Spandau, 1 June 1992, 12:00, no traffic, *CAVOK* weather, the bus of `-Bus`, empty, at
   the entry point *Spandau Freudstr.* The straight openOMSI's side uses starts 700 m west of it,
   on the road to Falkensee (heading 295 degrees, 2 km, 1 m of fall). The turn wants any level place
   40 m wide; openOMSI's side takes the yard of the depot *Betriebshof Spandau*.
2. Start the engine, let the air build up, select D, release the parking brake.
3. Stand on the straight and press **Ctrl+Alt+1** (accelerate). A beep starts it, and another says
   it is over: the pedals are yours again, **so brake**.
4. The same with **Ctrl+Alt+2** (brake) and **Ctrl+Alt+3** (coast). A beep also marks the change of
   pedal at 55 km/h. Steer only as much as the road needs.
5. In the level place, hold the wheel at its lock, then **Ctrl+Alt+4** (turn), and keep it there until the
   beep 40 s later.
6. End the game.

**Ctrl+Alt+0** stops a manoeuvre. Play each one two or three times: every go is a file of its own
(`accelerate-1.csv`, `accelerate-2.csv`...), `compare.py` takes their median and prints how far they
spread, also in percent of it. Delete the file of a go that went wrong before comparing. No beep at the start means the
game's folder cannot be written to.

### If the bus does not move by itself

The plugin writes `Throttle` and `Brake`, which the interface allows. Whether the original keeps the
written value for the bus's scripts, or puts the player's pedal over it first, has not been checked.
If the bus stands still after the beep, do what the table above says by hand: the pedal to the floor
at the first beep, the change at the second. The recording and the measures are the same. For the
turn, keep 11 km/h by eye. The script notes a pedal that was not fully down.

The CSV holds the pedals **as the game shows them** to the plugin, before the plugin writes. If the
original shows the player's foot there and still drives by what the plugin wrote, the file says 0 and
the script notes `throttle down to 0.00` on a good recording. The bus tells the two apart: if it drove
off with your feet away from the pedals, the plugin's values reached it, and that note can be left
aside.

Steering has no writable variable, so it is always by hand; the lock is the one angle a hand can
repeat.

## Comparing

```sh
python3 tools/conformance/compare.py ~/openomsi-conformance/original ~/openomsi-conformance/openomsi
```

No CI job runs the tools' own tests. After a change to them:

```sh
python3 tools/conformance/test_compare.py
cargo test --manifest-path tools/conformance/plugin/Cargo.toml
```

The gap is openOMSI against the original: +5 % on the braking distance means this game's bus needs
5 % more road. Read the notes under the table first: a pedal not fully down (but see above) makes the
line worthless, and so do wheels at different angles, which are noted when the turns of a bus are more
than 3 % apart, between the two sides or between the goes of one.

Publish the table only. The recordings come from licensed content: keep them out of the repository.

## The CSV

`t,speed_kmh,x,y,heading,throttle,brake,steering_deg,gear,rpm`, one line a frame in the original and
one a tick (1/60 s) here. A variable the bus does not have leaves its cell empty.

| Column | Original (plugin) | openOMSI |
| --- | --- | --- |
| `t` | sum of `Timegap` since the start (s) | simulation time (s) |
| `speed_kmh` | `Velocity_Ground` | `Velocity_Ground` |
| `x`, `y`, `heading` | **worked out** from the speed and `A_Trans_X` (yaw rate = lateral acceleration / speed), from 0,0,0 | the bus's own, world metres and degrees |
| `throttle`, `brake` | `Throttle`, `Brake` | the same |
| `steering_deg` | mean of `Axle_Steering_0_L` and `_R` | the same |
| `gear`, `rpm` | `antrieb_getr_aktugang`, `engine_n` (the stock MAN buses' names) | the same |

The original's plugin interface gives neither position nor heading. The plugin reads nothing else:
no memory of the game, no code of it.

## What the numbers do not prove

- Four manoeuvres on a dry level road say nothing of rain, ice, hills, load, bends at speed,
  articulated buses' rear sections or suspension. [PHYSICS_MODES.md](PHYSICS_MODES.md) lists what
  still needs checking.
- The original's results may move with its frame rate: a gap no wider than the spread of the
  repeats is none.
- The original's radius rests on `A_Trans_X` being the acceleration across the body with nothing
  of gravity in it. A yard that is not level, or a bus that slides, falsifies it.
- The radius takes `Velocity_Ground` for the speed along the body, as it is here. Were it the speed
  of the body's centre in the original, its radius would read a few percent larger for the same
  circle.
- A small gap on one bus is a fact about that bus: most of the drivetrain and the brakes are its
  own scripts.
