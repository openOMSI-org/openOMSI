# Accessibility and passenger props — implementation handoff

## Branch and synchronization
Fork PR #484, `feat/accessibility-passengers`, preserves upstream #4836 (Thibaut, 5da07d02bf8ac6ea60ce03de6b62ba6122cb760d).

Status 2026-12-21: synced with fork main `1f35cc97` (merge commit on the branch; the two
textual conflicts, `crates/omsi-app/src/settings.rs` and
`crates/omsi-launcher-core/src/lib.rs`, were resolved semantically - main's defaults plus
`pax_belongings` on by default, the launcher's moved `shared_defaults` kept).

Update 2026-12-21 (later): the mod-driven contract is implemented on this branch and
documented in `docs/MODDING.md` ("Accessible buses") and `docs/FORMATS.md`: `{wheelchair}`
bay on a standing `[passpos]` (exclusive both ways; no bay declared keeps the standing
place by a door), `[wheelchair_path]` door-to-bay checked in `Cabin::load_train` (invalid
path warned and ignored, bay still reservable on the ordinary network), `[accessible_ramp]`
0/1/2 with `[accessible_platform]` and `[accessible_ramp_trigger]`, `PAX_Ramp_Req` /
`PAX_Ramp_Ready` handshake (state machine in `crates/omsi-sim/src/people/access.rs`: wait
at the door / in the bay, cross only still + door open + ready, 45 s timeouts, stop where
they are if the bus moves or the door shuts), lift platform height/heading following over
the first two path points (sideways travel not followed - documented). Still open:
replacement prop models (below) and Isaac's manual validation (preferential seats
were added 2026-12-22: `{preferential}` on a seated `[passpos]`)
(example declaration in `~/workspace/openomsi-reviews/acessibilidade-484/exemplo-acessivel/`,
outside the repo). The PR stays draft; nothing goes upstream until Isaac validates.

## Mod-provided accessibility (primary design)
- The vehicle mod owns accessibility hardware, its geometry, animations, controls and script state. The engine provides a documented optional capability contract, passenger pathing, reservations and boarding/exit orchestration. No synthetic lift/ramp, automatic mesh fabrication, or overriding working scripts by default.
- Support explicit metadata for an accessible door, step-free/level access (no deployable ramp needed), ramp or lift, actual ready/stowed state, platform anchors and wheelchair bay(s), plus preferential seat identifiers. Exact config/API spelling is to be designed with existing OMSI formats and script conventions; preserve existing mod compatibility and consider opt-in interoperability with RotaSim metadata.
- Unknown/unsupported vehicles are not eligible for wheelchair boarding; passengers remain at the stop. A standing place or a door alone does not prove accessibility. **Implemented 2026-12-21** as `[accessible]` `1`/`0` in the `.bus` file (`Vehicle.accessible: Option<bool>`, resolved to `Cabin.accessible` in `Cabin::load_train`; undeclared = not accessible, one-line default in `ACCESSIBLE_WHEN_UNDECLARED`, `crates/omsi-sim/src/people/cabin.rs`). One section of an articulated bus declaring `1` makes the whole bus accessible. Wheelchair boarding is gated in `PeopleSim::bus_for` and in the place reservation; prams are not gated. No extra multiplayer synchronization: each game reads the declaration from its own copy of the mod, and passengers never board a remote bus locally. Ramp/lift ready state, accessible-door/bay anchors and preferential seats are **not** implemented yet. Validate boarding and alighting paths, capacity, door state, stationary vehicle, and a mod-reported ready ramp/lift when required. No stairs, clipping or teleporting. A wheelchair on a lift travels with the mod's moving platform. Never leave a passenger stranded on a moving platform.
- Preferential seats: mod declares the relevant cabin positions; reduced mobility passengers get priority, with appropriate reachable ordinary seats as fallback when safe. Do not reserve invented seats. Prams use reachable space and may fold if supported; bags/luggage should not obstruct boarding unrealistically.
- Reuse the current multiplayer authority and script/vehicle synchronization paths. Replicate only additional authoritative accessibility state that is actually missing; do not create an independent multiplayer subsystem. Verify remote appearance, crew ownership, reconnect/late join, reservations and cancellation, mismatched/missing mod capabilities, and AI/player vehicles. A client must not independently claim a bay or force a lift.
- Keep accessibility separate from purely visual belongings: an absent props pack must not alter simulation decisions.

## Candidate replacement assets (not imported or visually approved)
Source pages advertise Creative Commons Attribution; confirm exact license version, author, download entitlement, provenance and any third-party content before inclusion. Preserve attribution, source URL, license and change notices in NOTICE/README/pack credits. Prefer realistic everyday urban objects, not stylized toys or military equipment. The existing builder requires a legitimate SKETCHFAB_TOKEN or locally cached GLBs; never commit credentials.

| Piece | Candidate | Source |
| --- | --- | --- |
| Wheelchair | Wheelchair — alixbaur (PBR) | https://sketchfab.com/3d-models/wheelchair-4ca9864cf95744608114e8bbe978111e |
| Rollator | Rolator, walker, deambulateur — maxipub | https://sketchfab.com/3d-models/rolator-walker-deambulateur-4ed75bdd98304b95a62523a6272cd14c |
| Pram | Baby Stroller — fernand_artt | https://sketchfab.com/3d-models/baby-stroller-db3f16cf7230449bbf493eb42101793b |
| Pram alternative | Stroller — Dawn | https://sketchfab.com/3d-models/stroller-d5d852ac4a1241b69b34f3b9c3a8f299 |
| Cane | Walking Stick — kai9987kai | https://sketchfab.com/3d-models/walking-stick-0c53ab3e0606404f8eb9a0cd3fb4b3cc |
| Backpack | Backpack — theglenster | https://sketchfab.com/3d-models/backpack-f028cb3ba68a4f6193fb32214f17abcf |
| Handbag | Simple Handbag — kane_sk06 | https://sketchfab.com/3d-models/simple-handbag-mockup-asset-gameready-c79e728aab9042aea6865889a130ab5f |
| Shopping bag | Shopping Bag — NoLagHere | https://sketchfab.com/3d-models/shopping-bag-cce3843714f74f85858a325f29ec6991 |
| Briefcase | Bag — Akram090 (office bag) | https://sketchfab.com/3d-models/bag-d43616f5144b415cb2ae24568363bcb9 |
| Suitcase | Old Suitcase — Alex Murias | https://sketchfab.com/3d-models/old-suitcase-game-ready-1c927d3999e643bcaba078f03b7b2ee7 |

## Asset acceptance
- Render existing and candidate props side-by-side with Rocketbox avatars and stock/legacy characters; inspect standing, pushing, seated and boarding poses. Choose based on silhouette, materials, correct physical dimensions, no brand infringement, and realistic handles/wheels.
- Keep current GLB contract, shared geometry, deterministic color palettes and existing 600–6000 triangle budgets as ceilings initially; 512px max textures; prefer no increase above original 3.9 MB pack without measured justification. Add lower-cost LODs if necessary; no per-passenger mesh/texture allocation.
- Recalibrate model yaw, anchors, handle grips, seat height, wheels and IK; material indices cannot be blindly reused. Validate license individually and update `models.json`, `build.mjs` if needed, `tools/props/README.md`, NOTICE and packaged credits together. Do not publish until the assets have actually been downloaded, built and visually inspected.
- Test missing pack/asset fallback, rendering on Vulkan/DX12/GLES, dense pedestrian crowds, VRAM/RAM, p99 and draw calls. Provide screenshots and A/B numbers; no merge or upstream PR until Isaac validates.

## Handoff order
1. ~~Sync #484 with fork main and resolve conflicts.~~ Done 2026-12-21.
2. Validate the inherited #4836 behavior and asset pipeline. (CI on the synced branch;
   manual validation by Isaac still pending.)
3. Improve props in a dedicated commit; include before/after screenshots. (Blocked on
   model downloads/calibration - see above. `tools/props/build.mjs` now also accepts a
   direct `url` per model in `models.json`, so CC0/CC BY models hosted as plain GLB
   downloads need no Sketchfab token; credits take each model's `source`/`licence`.)
4. Implement mod-driven accessibility contract and behavior in isolated commits.
   (Done 2026-12-21: `[accessible]`, bay, path, ramp/lift handshake, platform anchor;
   preferential seats still open.)
5. Validate multiplayer through existing systems, then benchmark and report.
