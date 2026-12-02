# Check note: package S6 (STEADY_WRAP_PLAN 5 S6: scenario, sweeps, documents)

Checker of S6, branch `stickers` (worktree `_stk`), on 5361e08 (the builder's S6). Binding inputs: the plan's S6
section, 0.3 and section 1, `steady_common.txt`, the S3 decisions file, DESIGN.md section 8 (S4b adopted, S5 not
built, build-S4b.md's final limits). Builds used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`); the
machine was loaded by other jobs, no timing-sensitive test failed. Raw outputs: `target\wraplock\check-s6\`.

## Verdict

**Fail on one open point that S6 cannot settle: the 17-model sweep with Steady wrap on (plan S6 (c), gate line 7).**
Everything else of S6 is confirmed: the scenario `wrap_steady` is right and repeatable, every shot shows what its
`expect` says, both identity runs equal the builder's file for file, tests / clippy / the release build reproduce, and
the documents match the code. Four findings were fixed (the scenario now asserts what ARCHITECTURE says it asserts; a
wrong claim in the builder's analysis and in the docs was corrected). The open point is a property of S3 / S4b's
layout, decided by the main session, and the builder's reading of it was wrong (finding 1): the largest regressions
come from S4b's lock view, not from the footprint probe's placement. Most of the seven models are within the noise of
a frame turned a few degrees; high_poly_sphere and noisy400's coverage are not.

## What was run

| What | Result |
|---|---|
| `cargo-gnu test --workspace --no-fail-fast` on 5361e08 | **2,066 passed / 1 failed (WA20, `cells 0.689751281166193..1.9861376786437033`, the known value) / 109 ignored** (`test_workspace.txt`), = the builder's |
| the same after the fixes | see "Results after the fixes" |
| clippy `--workspace --all-targets` | 0 warnings, before and after the fixes |
| release build on 5361e08 | SHA-256 `3047c61f046d75f719e15cbda73440ad7f7ab2315c18ac4f39850ff1fce9fecb` = the builder's, = `target\release\wrapped_texture_editor.exe` |
| `wrap_steady` with that exe | ok (`run1`), every shot pixel for pixel and every JSON number (frame times aside) equal to the builder's `rep1` |
| identity sweep, legacy run (`WTE_WRAP_LAYOUT=centre`, `jobs_identity.txt`) | 25 / 25 ok; **305 / 305 files equal to the builder's legacy run**; against the E0 baseline the same 14 files differ that every package listed (`compare_legacy_vs_e0.txt`) |
| identity sweep, steady run | 25 / 25 ok; **305 / 305 equal to the builder's steady run** (`compare_steady_vs_builder.txt`) |
| the faceted ball's OBJ (plan: "the checker confirms ... `vn` lines") | 80 faces, 80 `vn` lines, one per face; every `vn` within 7.6e-6 degree of its face's normal (computed from the file) |
| 17-model sweep | the builder's logs read again; core rebuilds with and without the lock's view and under turns of the frame (finding 1); both sweeps run again with the fixed exe (`sweep17_steady`, `sweep17_legacy`) |
| mutations (env-gated in a separate exe, source restored, release rebuilt) | finding 2 and the table "Tests that must go red" |

## Plan S6 item by item

**(a) The scenario.** `wrap_steady.rs`, in `NAMES` (75 -> 76; the plan's 82 -> 83 is the gate's job list,
`tools/sticker/jobs_gate.txt`, now 83 lines with `wrap_steady|-|`), off-screen, 1280 x 800, about 10-13 s, no focus
(opened in the background like every exe of this branch). The models are written with `samples::to_obj` and imported
with the dialog accepted; the Cube sample is opened as a sample. Drags go through `Step::Pointer` (injected egui events,
the app's pointer path); a `Step::Watch` function records each frame's placement and the ray the drag frame was made
along (`ToolProbe::body_drag_ray`, written in `TransformTool::drag` with exactly the expression `dragged` uses).

| Step | Plan | Checked |
|---|---|---|
| 1 | faceted ball, Wrap, arrow, zigzag over >= 5 facets in 24 frames; screen angle within 0.1 degree; on-surface step <= the S4 limit; one entry; no frame over 50 ms; `steady` saved; Rotation logged | 6 facets, 24 frames in two drags of 12 (deviation 1: a shot between them, one entry each); frame 0.0000 degrees in all 24 (old rule on the same rays 18.71); mean up 6.19 / 4.01 against S4b's 6.4 / 8.8 (old 14.94 / 14.63); centre 4.81 / 4.81 (old 19.06 / 18.71); longest UI frame 12.7-15.3 ms (the Project drag of step 7: 2.6 ms, so plan 4.2's "Project + max(30 ms, 25 %)" holds too); saved with `wrap_steady` and `wrap_view`, reader 4; the panel's Rotation logged (0.57). The arrow is a real layered sticker (deviation 2). |
| 2 | Cube, arrow turned 30 degrees; across an edge, round a corner; screen angle; exact on the edge; one entry per drag | Rotation 50 shows 25.2 degrees on this view (deviation 4: the tool's Rotation is measured from the camera's up projected onto the face); frame 0.0000 in all 12 + 12 frames; the edge layout not relaxed; one entry per drag; corner: cut (2 cut triangles, lost 4 %). |
| 3 | ring on the rod's tip, side, beside; roundness <= 0.03 at 0.8; islands 1; the panel line; one entry per drag | 0.0261 / 0.0265 / 0.0253; islands 1 (624 pressed triangles); "Pressed over 1 small raised part" read from the drawn panel; one entry per drag. Fixed: the placement's one entry and the ring's centre at the origin were not asserted (finding 2). |
| 4 | untick: the old look, >= 0.5 x E0's legacy; one entry; ticked again = step 3's bytes | 1.82 >= 0.84; one entry per click; saved without `wrap_steady` / `wrap_view`, reader 3. "Ticked again = step 3's bytes" cannot hold since S4b (unticking drops the view; check-S4's `the_steady_checkbox_drops_the_lock_view`); the scenario asserts the ring limits ticked again (0.0279) and that undoing both clicks gives step 3's composite (deviation 5). Accepted: hand test 27 tells the user "the exact layout may differ a hair until the next drag". |
| 5 | sticker ring with a 12-px stroke, text "STEADY" over the rod; ring limits; rows within 2 degrees | the bake grown 1.109 x, ring 0.0261; text rows within 1.15 degrees. Fixed: the text's `islands == 1` (ARCHITECTURE said it was asserted; it was not, finding 3). |
| 6 | save, reopen: composites equal, reader 4, `wrap_steady` present on 1-5, absent after 4's untick | four saves (deviation 6): ball and cube with the key, the unticked dome without it (reader 3), the dome's three stamps with `wrap_steady` and `wrap_view` after the reopen, composite equal. |
| 7 | Project stamp, the same zigzag, `moved_to` bit for bit | 25 placements (press frame + 24 moves), each `start.moved_to(hit)` on its ray bit for bit (origin and rotation bits, every field but the re-fitted depths). |

The builder's ten deviations were read one by one; all are sound (the two that change what is measured, 1 and 5, are
forced by the runner and by S4b).

**The shots** (looked at in my run and the three reps; identical to the builder's):

| Shot | Matches its `expect`? |
|---|---|
| `steady_ball_start` | yes: the red arrow sticker on a facet left of the centre, pointing up, gizmo on it, Steady wrap ticked |
| `steady_ball_mid` | yes: on the front facet below the middle, pointing up |
| `steady_ball_end` | yes: on the right side at a slant, the shaft pointing up; the head lies on the next facet and is sheared there (the facet look the user is told about) |
| `project_ball_end` | yes: the projected arrow at the zigzag's end with its depth box; the steady layer hidden |
| `steady_cube_edge` | yes: turned about 25 degrees (the up handle's stem 24 degrees, the arrow's shaft about 29 on the screen), folded over the vertical edge, unbroken |
| `steady_cube_corner` | yes: centred on the top face by the corner, the up handle still about 26 degrees; the outline's notch where the corner is cut; the panel's cut line and "4 % ... lost"; no smear |
| `steady_ring_tip` | yes: round blue ring centred on the rod's foot, the rod in its clear middle, "Pressed over 1 small raised part" |
| `steady_ring_side` | yes: the same ring after the drag with the cursor on the rod's side |
| `steady_ring_beside` | yes: moved a little left, round, the rod inside off its centre. The panel's Rotation reads -105.0 degrees for a picture upright on the screen (observation 6) |
| `legacy_ring_tip` | yes: torn over the rod, pieces below, the panel's overlap and "Only 88 %" warnings; next to `steady_ring_tip` the fault is obvious |
| `steady_sticker_ring` | yes: the black stroke round both edges, round, centred on the rod |
| `steady_text` | yes: STEADY in one line over the dome; the rod stands at the A's left leg ("in the A" is close enough) |
| `steady_reopened` | yes: the ring image round the rod after the reopen |

**(b) Identity sweep.** Repeated (above): the builder's 14 differing files against E0 are the same files with the same
reasons; both runs equal the builder's 305 / 305.

**(c) 17-model sweep.** The legacy run equals E0 in every metric and hash (the builder's comparison, and my rerun with
the fixed exe). The steady run fails "no metric worse beyond noise"; finding 1 has the corrected analysis.

**(d) Documents.** ARCHITECTURE 1.6e, 2, 8.6, 8.11, 9.1, 9.2 and HANDOFF read against the code: they match, except
the 8.11 row's claims of asserts the scenario lacked (fixed in the code, finding 3) and the 17-model attribution
(fixed in the text, finding 1). 5.12, 5.20, 6.5a, 7.2, 7.3 were written by the earlier packages; the S6-relevant names
(`moved_locked`, `footprint_probe`, `SteadyInfo`, `stamp_wrap_steady`, `wrap_steady`, `wrap_view`, `WTE_WRAP_LAYOUT`,
`required_reader`, `lock_view`, `stamp_wrap_look`) are all there. HOW_TO_TEST 26-29: read; each step can be done in
the built exe (the checkbox "Steady wrap" is under "On the model" in the Tool tab, as the shots show; the panel line is
the one the scenario reads). Release notes and README carry the plan's sentence plus the facets sentence.

**Hard rules (0.3)**, for what S6 touches: Project path untouched (`moved_to` and the Project branch of `dragged` have
their text; step 7 bit for bit); no core production code changed in S6 (`git diff 30b9acb 5361e08 -- crates/wte_core`
touches only `wrap_steady_tests.rs`); `git diff ef3fab4 -- wrap_tests.rs wrap_stable_tests.rs` empty; format 4; no
`Cargo.toml` / `Cargo.lock` change; every changed file `i/lf w/lf`; undo one entry per drag and per click (asserted);
the new probe writes (`body_drag_ray`, the checkbox rect, `pressed_line`) are self-test bookkeeping with no effect on
the document; no new ray or query in production code (hidden objects: nothing new to skip).

## Findings

### 1. Major, open (for the main session): the 17-model regressions come mostly from S4b's view, and two are outside the noise

The builder rebuilt the steady placements "like for like" without the lock's view and said the view's carry and
levelling are "rigid turns of the same relaxed shape", hence that most of the change comes from the probe's other
placement. That is not so: the view sets the anchor axes (`anchor_axes` -> `base::oblique_axes`), so the spine, the
seed and the whole relaxation change with it. New ignored measurement `measure_check_s6_sweep17_with_view` rebuilds
each placement also with the click's view, reconstructed from the default camera framed on the model
(`OrbitCamera::default`, `frame`) and the legacy run's origin (the raw hit of the same click; list
`target\wraplock\check-s6\sweep17_placements_with_legacy_origin.txt`). It reproduces the app's logged metrics exactly
on 10 of the 17 models and within 2 seams / 1 flip / 0.0006 coverage on the others (ABeautifulGame Jump on: 73,183
against 73,133 flipped), so the split below is what the app does (`with_view.txt`):

| model | Jump | metric | E0 | legacy on the steady placement | steady, no view | steady + view (rebuilt) | app |
|---|---|---|---|---|---|---|---|
| high_poly_sphere | off | seams | 0 | 4 | 6 | **54** | 54 |
| | | flipped | 0 | 0 | 2 | 3 | 3 |
| | | shown | 1.0000 | 0.9923 | 0.9867 | 0.9890 | 0.9891 |
| noisy400 | off | covered | 0.8620 | 1.0000 | 1.0000 | **0.7786** | 0.7784 |
| | | shown | 0.4730 | 0.7572 | 0.7589 | **0.5495** | 0.5495 |
| | | lost_cut | 0.0254 | **0.2428** | 0.2411 | 0.2085 | 0.2085 |
| | | seams | 2623 | 3166 | 3241 | 2129 | 2127 |
| torus_knot | off | seams | 48 | 57 | 61 | 72 | 70 |
| klein_bottle | off | flipped | 0 | 0 | 0 | 2 | 3 |
| Lantern | off | shown | 0.7311 | 0.7279 | 0.7038 | 0.6868 | 0.6868 |
| | | covered | 0.9029 | 0.9667 | 0.8693 | 0.8418 | 0.8418 |
| | | flipped | 1 | 1 | 0 | 5 | 5 |
| | | lost_cut | 0.1211 | 0.1575 | 0.1843 | 0.0967 | 0.0967 |
| DamagedHelmet | on | seams | 70 | 69 | 72 | 74 | 75 |
| ABeautifulGame | on | lost_cut | 0.0012 | **0.0062** | 0.0062 | 0.0062 | 0.0062 |

(Jump on equals Jump off for high_poly_sphere, noisy400, torus_knot, klein_bottle and Lantern.) So: the view gives
high_poly_sphere's seams (6 -> 54), noisy400's coverage drop that turns its assert red on another line (covered 0.78
< 0.85; noisy400 is red in E0 too, on dup) and its shown, and klein_bottle's flips; the placement gives noisy400's
lost_cut and ABeautifulGame Jump on's; the converged layout most of Lantern's coverage; torus_knot grows at every
stage. dup / scatter (torus_knot, klein_bottle) come from the bake and were not split.

**How much is noise.** `measure_check_s6_sweep17_turn_band` lays the same seven placements turned about their normal
by -6 .. 6 degrees in steps of 2 with the legacy layout, the steady one without a view and the steady one with the
view (`turn_band2.txt`; seams / flipped per turn are printed):

| model | legacy (7 turns) | steady, no view | steady + view |
|---|---|---|---|
| DamagedHelmet (on) | seams 34-69, flipped 4-11, lost_cut 0.8-2.6 %, shown 0.871-0.985 | 32-72, 2-7, 0.3-7.0 %, 0.883-0.971 | 33-74, 2-11, 1.7-8.6 %, 0.888-0.976 |
| Lantern | seams 22-30, flipped 0-3, shown 0.687-0.741, covered 0.770-0.967 | 26-29, 0-5, 0.664-0.731, 0.811-0.928 | 26-30, 0-13, 0.669-0.824, 0.842-1.000 |
| ABeautifulGame (on) | seams 361-380, lost_cut 0.60-0.72 % | 361-394, the same | 361-394, the same |
| torus_knot | seams 48-82, shown 0.442-0.620 | 50-84, 0.445-0.613 | 56-83, 0.481-0.611 |
| klein_bottle | flipped 0-2 | 0-2 | 0-3 |
| high_poly_sphere | seams 0 0 3 4 29 4 0, flipped at most 1 | seams 0 0 38 6 78 7 0, flipped at most 3 | seams 0 0 **250** 54 **198** 31 23, flipped at most **36** |
| noisy400 | covered 0.849-1.000, shown 0.487-0.778 | covered 0.859-1.000 | covered **0.757**-1.000, shown 0.550-0.650 |

A screen-locked, levelled frame differs from the legacy one by a few degrees by design (D1), so a metric that moves as
far under a 2-6 degree turn of the legacy layout is noise for this rule. On DamagedHelmet, Lantern, ABeautifulGame,
torus_knot and klein_bottle the app's steady values lie inside the legacy layout's own band (Lantern's shown 0.6868 is
the legacy band's lowest value; DamagedHelmet's lost_cut band is wider with the view, 8.6 % against 2.6 %, worth a
look). **Outside the noise:** high_poly_sphere (the spiky 155,000-triangle sphere: legacy at most 29 seams / 1 flip over
the turns, steady without a view 78 / 3, steady with the view 250 / 36, its relaxation at the 900-iteration CG cap) and
noisy400's coverage with the view (down to 0.757; legacy and steady without a view at least 0.849 / 0.859).

Not fixed: it is S3's converged relaxation and S4b's carry along the view, both decided by the main session, and any
change moves S4b's frozen drag limits. Options for the main session (none built):
- (a) accept, reading the 17-model rule with the turn band as the noise, and record high_poly_sphere (spiky surfaces)
  and noisy400's coverage as known limits of Steady wrap;
- (b) carry the anchor frame along the view only where it buys something (exact seeds: the cube edge's centre 2.14 ->
  0.00), and lay relaxed builds by C8's shortest arc, leaving the view to the levelling (a rigid turn): the "steady, no
  view" column, which is inside the noise on noisy400 and smaller on high_poly_sphere (78 / 3); costs a second seed
  when the first is not exact, and S4b's drag tables must be measured again;
- (c) fall back to the shortest arc when the anchor facet's normal is far from the probe's averaged normal (spiky or
  noisy surfaces only), with the same re-measurement.

### 2. Minor, fixed: "centred on the rod's foot" was not asserted

`ring_check` asserted the ring's roundness about its **own** centre and the stamp's origin within 1.5 r of the rod's
axis, but not that the ring is centred on the origin. A layout that lays the picture off its origin (the hole offset of
S2 / S3 turned the wrong way: mutation M3) put the ring's centre 0.23 hw away from the rod and was caught only because
its roundness came out 0.0303 against the limit 0.03. Added: the ring's centre at 0.5 and 0.8 hw within
`RING_CENTRE_HW` = 0.04 hw of the stamp's origin (the S3 decisions' centre limit of the hole case; measured 0.0006-0.0029
at 0.5 and 0.0011-0.0041 at 0.8; written to "data" as `centre_off_origin_hw` / `centre_off_origin_hw_05`).

### 3. Minor, fixed: ARCHITECTURE 8.11 claimed asserts the scenario did not make

The row says step 3 checks "after each placement or drag: one entry" and step 5 "the text steady, `islands == 1`". The
ring's placement on the tip had no history check and the text's island count was only logged. Both are asserted now
(the placement: one entry; the text: one island, measured 1).

### 4. Minor, fixed: the builder's analysis text

The doc comment of `measure_s6_sweep17_like_for_like` ("the view's carry and levelling are rigid turns of the same
relaxed shape"), ARCHITECTURE 1.6e's S6 bullet and HANDOFF's S6 paragraph ("mostly the probe's other placement")
were corrected and point to finding 1; build-S6.md (c) has a correction paragraph. ARCHITECTURE 1.6e's S6 bullet also
had a broken line wrap and "round within 0.026" (the side is 0.0265, ticked again 0.0279): now 0.027.

### 5. Observation: the mean up step on the ball's zigzag is close to its limit

6.19 against S4b's 6.4 (3 % margin), on a path and camera the limit was not frozen on. The scenario is deterministic
(three reps and the builder's identical), so it is not flaky, but another path or camera could go over; the builder
lists it too.

### 6. Observation (D9, not S6's): the panel's Rotation near a pole

`steady_ring_beside` shows "Rotation -105.0 degrees" for a ring that stands upright on the screen (tip and side: 1.2,
-0.1). The number is measured against world Y projected onto the surface (`projector_angle`), which is ill-defined near
the dome's pole; a screen-locked drag there flips it. D9 leaves the number as it is; the user may notice it in hand
test 27.

## Tests that must go red (mutations)

One exe (`target\wraplock\check-s6\bin\wte_mut.exe`, `wte_mut2.exe`) with env-gated mutations, then the source restored
(`git diff` of `transform.rs` / `wrap_param.rs` empty) and the release rebuilt:

| Mutation | Result |
|---|---|
| none (the same exe, no variable) | ok, every shot equal to `run1` |
| M1: the wrapped body drag goes the old way (no lock, no press rule) | red: "(1) one history entry, 12 frames: 13 frames made a placement" |
| M1B: `moved_to` on each frame's ray, the press rule kept | red: "the frame turned 18.70575 degrees on the screen" (the 0.1-degree lock assert) |
| M3: the steady hole offset negated (core) | red on the tip's ring: roundness 0.0303 > 0.03, the ring's centre 0.23 hw off the rod (finding 2: now also caught by the 0.04 hw centre limit) |

The Project assert of step 7 compares with `moved_to` bit for bit and cannot pass with any change to that path; the
checkbox, the panel line, the saved keys and the history counts are asserted directly.

## Results after the fixes

Changes (commit of this check): `wrap_steady.rs` (the three asserts of findings 2 and 3), `wrap_steady_tests.rs` (two
ignored measurements, one doc comment), ARCHITECTURE 1.6e / 8.11 / 9.1, HANDOFF S6, build-S6.md (c), this note. No
production code changed.

- `wrap_steady` with the fixed exe: ok in three runs (`rep1..rep3`), every shot pixel for pixel equal to each other and
  to the builder's, every JSON number equal (frame times aside) but the new key `centre_off_origin_hw_05`.
- **Workspace tests: 2,066 passed / 1 failed (WA20, the same value) / 111 ignored** (`test_workspace2.txt`; + 2 ignored:
  `measure_check_s6_sweep17_with_view`, `measure_check_s6_sweep17_turn_band`); wte_app 791 / 0 / 28, wte_core lib
  1,216 / 1 / 83, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27.
- **Clippy** `--workspace --all-targets`: 0 warnings (`clippy2.txt`).
- **Release build** OK, SHA-256 `29af85db22df1b1e9afcf61c6733ded6708704477d3168a055b8b834d24b85e7` (differs from the
  builder's by the scenario's asserts), copied to `target\release\wrapped_texture_editor.exe` and
  `target\wraplock\check-s6\bin\wte_cs6.exe`.
- **17-model sweeps with the fixed exe**: legacy run 17 / 17 step (10) logs (stats, coverage, placement bits, composite
  hashes) equal to the builder's legacy run and to E0, exit codes E0's (nonmanifold, noisy400, tiles300 red; E0's own
  many_islands (6b) flake aside); steady run 17 / 17 equal to the builder's steady run. Lantern's first steady run was
  red on the timing-sensitive "(6b) the drag's wrapped Previews ran as jobs and landed" (1 started, 0 landed, machine
  loaded); run again alone it is ok and its step (10) lines equal the builder's.
- Identity sweeps (above): legacy and steady 305 / 305 equal to the builder's (run with 5361e08's exe; the fix changes
  only `wrap_steady`).
