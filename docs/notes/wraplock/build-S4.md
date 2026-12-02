# Build note: package S4 (STEADY_WRAP_PLAN 5 S4: levelling)

Branch `stickers` (worktree `_stk`), on a227ca7 (S3, checked). Binding inputs: the plan's S4 section and 3.6, `e0.md`
section 5 (frozen S4 limits), the S5 go / no-go table (plan 5 S5) and the main session's decisions file. Builds and tests
used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`, the S1-S3 cache; disk G: is loaded by the user's own
jobs); the release exe was copied to `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s4.exe`.
Raw outputs: `target\wraplock\s4\`.

## Status

**Blocked (the S5 table's "stop and ask" row).** Levelling (plan 3.6) is built with every test the plan lists; the
tests of the levelling itself pass (zeroing, rigidity, exact seeds untouched, continuity, reuse, threads, closed spines,
winding and mirroring). The three drag-smoothness tests of S4 miss their frozen limits, the far points and the coarse
vertex by more than 2 x: by plan 5 S5 the main session asks the user. The limits are not changed; the three tests keep
them and are ignored with the reason "S4 limits not met ... the S5 decision is the user's". The centre limits miss too
(the S5 table never loosens them), and the diagnosis below says the centre's step does not come from anything B4 (S5)
changes.

## What was built

| File | What |
|---|---|
| `wte_core/src/wrap_base.rs` | `LEVEL_WINDOW` 0.5, `LEVEL_MIN_DEG` 0.25, `LEVEL_MAX_DEG` 15; `LevelAngle`; `level_angle` (plan 3.6 steps 1-3), `level_turn` (steps 3-4: the skips, the clamp, the ramp of deviation 2), `turn_layout` (step 4: corners and seam-edge ends), `level`; test-only `level_knob` (levelling off, a turn by hand before it, the record of the angle before / the turn / the angle after, the f64 layout captured before and after) |
| `wte_core/src/wrap_param.rs` | the constants re-exported; in `wrap_param_from`, per turn, after the projected parts and the hole offset and before `make_layer`: levelling for a steady build (test builds: also a `converge_knob` build) whose turn was relaxed (`!exact`), one turn, open spine; `SteadyInfo::level_deg`; `layout.laid()` computed once for the levelling and the owner context |
| `wte_core/src/wrap_steady_tests.rs` | the S4 tests and harness (below) |
| `ARCHITECTURE.md` | 1.6e (levelling, the S4 outcome), 2.1 (`wrap_base.rs`, the test file), 5.12 (`level_deg`, the constants), 6.5a "Steady wrap" (S4: levelling), 9.1 (the S4 tests) |
| `HANDOFF.md` | 5.5 the S4 line (status blocked, the numbers); section 8 item 8 |

No app code changed. `steady_summary` (the `steady: case X ...` log line) already prints `level`.

## The levelling

Per laid, non-degenerate, unpressed stored triangle: the 2 x 2 map from its layout corners to its patch corners seen
along the stored `out` in the stored `(right, up)` plane; its angle = the angle of the map's closest rotation (deviation
1); weight `area x max(0, n . out) x max(0, 1 - (d / rho)^2)^2` with `n` the winding normal turned with the stored layout
triangle's orientation (deviation 3), `d` the layout distance of its centroid from the picture's centre, `rho =
LEVEL_WINDOW min(reach)` of the bucketed reach. `phibar = atan2(sum w sin, sum w cos)`; skipped under `1e-12 diag^2`,
under three triangles, or at `|phibar| <= LEVEL_MIN_DEG`; the turn ramps to the whole `phibar` at `2 LEVEL_MIN_DEG`
(deviation 2); clamp `+-min(LEVEL_MAX_DEG, asin(min(1, 0.5 across / along)))`. Every stored corner and seam-edge end is
turned about (0, 0) (after the hole offset, so about the picture's centre on the axis). f64, serial, stored order.

### Measured against the plan's levelling tests (all pass)

| Test | Limit | Measured |
|---|---|---|
| `steady_levelling_zeroes_the_mean_angle` (Sphere sample, dome pole, welded rod tip (case C), rough field, faceted icosphere of level 3; turned by hand -+1, 5, 14, -+20) | after the turn `|phibar| < 0.01` degree; by 20: turned by exactly 15 | after the turn at most 2.4e-14 degree (core) and 4.5e-7 degree by an independent re-derivation from the stored f32 layer (it pins the sign: a wrong sign would leave 2 x); a hand turn moves the measured angle by exactly the turn (1e-9 rad); -+20 turned by exactly 15.000; `level_deg` reports the turn |
| `steady_levelling_is_rigid` (the five above, most of the Sphere sample, most of the icosphere, a fine cube corner with its S4 / S5 cuts, a dome with a hole; each turned 6.8-9.0 degrees) | lengths, areas, `g`, flips, seams, covered equal within 1e-9; seam edges turned with the triangles | lengths and areas within 2.2e-14, depths bit for bit, every corner and every seam-edge end (46 seam edges) exactly the turned one, flips equal; seams, cuts and covered equal on the seven fixtures where the picture lies on whole surface without seams. The cube corner (seams 6 -> 5, covered 0.807 -> 0.812) and the holed dome (covered 0.937 -> 0.936): their counts are of the picture's rectangle, which does not turn, so a cut or a hole meeting it is counted differently after a turn (reading 4 below) |
| `steady_exact_seeds_are_never_levelled` (plane, flat grid, WA1's cylinder away from and on its seam, a cone's side, a 90-degree fold, WA5's cube edge, Jump across WA16's coplanar blocks; Jump off and on) | `level_deg == 0`, fingerprints bit-equal to the flag off | not relaxed, no levelling ran (even with a hand turn armed), `level_deg` 0, `layout_print` bit-equal to the flag off on all 16 builds |
| `steady_levelling_is_continuous` (200 positions 1e-3 hw apart through a vertex of the faceted icosphere of level 3, across its facet edges; whole new path) | `level_deg` steps <= 0.2 degree | 0.039 (with a hard threshold: 0.28, deviation 2). Turned by hand by 5 degrees (every position fully levelled): the turn equals the measured mean angle at all 200 positions (1e-4) and leaves under 0.01; it steps 0.21 there, exactly as the layout's own mean angle does at the vertex (the centre angle on the screen then steps 0.11, against 0.28 at the layouts' own angles, mostly under the threshold) |
| `steady_reuse_and_threads_with_levelling` (the turned positions of E0's rough-field drag: `level_deg` 1.08, -1.89, -3.58, 0.97) | S2 / S3 reuse and serial = parallel, now with levelling | 20 sizes reused within their buckets bake and report as fresh builds (`level_deg` equal); 1 and 8 threads equal (Preview, Full). No icosphere position on the ball line turns by 0.5 or more |
| `steady_closed_spines_and_overlap_are_not_levelled` (WA16, WA18 1.5 / 2.5 turns, WA3 Ends meet, WA32's sample helix with and without Overlap) | `level_deg == 0`, results equal the flag off | no levelling ran; `layout_print` equals the flag off relaxed the same way, and the plain flag off where the seed is kept (5 of 6; the helix is relaxed) |
| `steady_levelling_ignores_the_winding_and_a_mirrored_picture` (checker's list: a mirrored stamp, a reversed component) | - | `flip_x` + `flip_y`: the same angle, turn and layout bit for bit; every triangle's winding reversed (all `orient < 0`): all 25 / 13 triangles still counted, the turn within 0.0011 degree (the re-wound mesh's converged layout) |
| The S2 / S3 tests | unchanged | all 60 pass; `converge_knob` now levels the legacy build too, so their "case A / B = the legacy collect and anchor treated as a steady build" comparisons keep their meaning |

## The drag limits (frozen in e0.md section 5): not met

The whole new path: the footprint probe's origin and normal, the screen lock from the start frame, the steady layout
(levelled); E0's 48 drag positions; the laid picture's angle on the screen. Old = `moved_to` + the legacy layout.
`measure_s4_drag`, `measure_s4_drag_detail`, `measure_s4_continuity` (`target\wraplock\s4\`).

| Fixture | point | old step / drift | new, not levelled | **new, levelled** | limit (step / drift) | 2 x |
|---|---|---|---|---|---|---|
| faceted uv_sphere(8, 6) | centre | 10.82 / 10.82 | 15.60 / 13.44 | **15.60 / 13.44** | 2 / 3 | 4 / 6 |
| | -0.8 hw | 21.38 / 13.91 | 6.38 / 17.17 | **6.38 / 17.17** | 2 / 3 | 4 / 6 |
| | +0.8 hw | 31.93 / 21.38 | 22.01 / 19.30 | **22.01 / 19.30** | 2 / 3 | 4 / 6 |
| rough_field(24, 0.35, 7) | centre | 8.56 / 7.68 | 8.02 / 8.27 | **8.02 / 8.27** | 3 / 4 | 6 / 8 |
| | -0.8 hw | 24.55 / 19.87 | 23.59 / 21.07 | **23.59 / 21.07** | 3 / 4 | 6 / 8 |
| | +0.8 hw | 13.61 / 12.88 | 13.94 / 12.99 | **13.94 / 12.99** | 3 / 4 | 6 / 8 |
| control uv_sphere(64, 32) | centre | 3.82 / 7.39 | 2.94 / 2.55 | **2.94 / 2.55** | 1 | 2 |
| | -0.8 / +0.8 hw | 4.82 / 9.19, 2.61 / 8.48 | 2.41 / 1.52, 2.05 / 2.62 | **2.41 / 1.52, 2.05 / 2.62** | 1 | 2 |
| seam_cube(1.5) across an edge | centre | 0.44 / 0.44 | 2.14 / 2.14 | **2.14 / 2.14** | 2 | - |
| seam_cube(1.5) round a corner | centre | 91.18 / 49.11 | 44.81 / 24.33 | **44.81 / 24.33** | 2 | - |
| faceted icosphere (other rows of E0) | centre, -0.8, +0.8 | 11.50 / 23.16, 13.19 / 15.66, 22.58 / 29.39 | 8.41 / 8.10, 5.79 / 18.83, 22.53 / 12.50 | same | (not a plan row) | |

`steady_centre_on_a_coarse_vertex` (rows left of the centre against right of it, centre row / half way up; limit 2):
icosphere smooth 8.55 / 8.55 (old 8.55 / 8.55), faceted 8.56 / 8.57 (8.56 / 8.57), uv_sphere(8, 6) smooth 9.19 / 8.65
(9.18 / 8.66), faceted 11.80 / 11.66 (9.23 / 8.62). `level_deg` 0 on all four.

What holds (`steady_drag_keeps_its_frame_where_the_old_path_turns`, passing): the old path's centre steps >= 2 L on the
faceted ball (10.82 >= 4), the rough field (8.56 >= 6) and the cube's corner path (91.18 >= 4); the new path's frame keeps
its screen angle on every drag (0.00 / 0.00). WA5's exactness on the cube's faces holds where the seed is kept (23 of 48
edge positions, edge ratios exact); WA23's limits with the flag on are S3's `steady_cone_tip_and_cube_corner_keep_legacy_layout`
(passes; the Cube sample's corner is never levelled: no triangle centroid in the window).

### Why the levelling does not reach them (diagnosis, for the main session)

1. **The levelling rarely acts on these fixtures.** Per position (`measure_s4_drag_detail`): the faceted 8 x 6 ball is
   relaxed at 15 of 48 positions and the levelling there counts at most 1 triangle centroid in its window (`rho` = 0.5 x
   the smaller reach, about 0.12 world units; the ball's triangles are 0.4-0.7 wide): it never turns. The faceted
   icosphere (80 triangles) the same (1). The smooth control counts 13 and measures at most 0.13 degree (under
   `LEVEL_MIN_DEG`). The rough field counts 3 and turns at 5 of 48 positions. A window integrated over each triangle's
   area instead of its centroid (tried with a test knob, removed) acts on the coarse balls but moves the numbers little:
   faceted ball centre 15.60 -> 13.81, +0.8 hw 22.01 -> 18.52, the icosphere 8.41 -> 7.69, the rough field's far point
   23.59 -> 21.33, and the cube corner gets worse (turns up to 14.8 degrees, its centre's step 44.8 -> 31.1, its far
   point 37.8 -> 53.4) (`target\wraplock\s4\measure_s4_drag_with_integrated_window.txt`).
2. **The centre's step is the anchor frame's tilt seen obliquely, not a turn about `out`.** The steady frame's normal is
   the probe's averaged normal; the layout's spine starts on the anchor triangle, turned onto it by the shortest arc from
   `out` (plan C8). On a facet tilted against `out` that arc tips the picture's up out of the frame's tangent plane; seen
   along any view other than `out`, the tipped direction shows turned on the screen by about the tilt times the view's
   obliqueness. Levelling (plan 3.6) measures the turn about `out`, where the tilt is invisible (second order). Evidence:
   with the lock and the hit's own normal (the drag a non-steady wrapped stamp gets since S1; the anchor facet is then
   the frame's plane) the centre steps 4.89 on the faceted ball (15.60 steady), 0.00 on the cube edge (2.14), 5.17 on
   the faceted icosphere (8.41), 34.84 round the cube corner (44.81). A view-independent layout cannot do better than
   that at the centre: only the camera knows which tilt shows as a turn.
3. **The far points cross facets.** On a polyhedron an exact unfolding is straight in the picture and bent on the
   screen at each facet edge (the facets face the camera differently); the far points' angles change wherever the
   picture's end moves onto another facet (6-22 degrees on the 8 x 6 ball, 13-24 on the field) whatever the layout's
   mean angle. 33 of the ball's 48 positions are exact seeds, which nothing relaxes (B4 included).
4. **A coarse vertex's angle defect** (720 degrees over the 80-triangle icosphere's 42 vertices: about 17 each on
   average, not measured per vertex) is split between the two halves of the spine, which is pinned straight through the
   vertex; a rigid turn of the whole layout cannot change the difference between the two sides (8.6-11.8, unchanged
   from the old path's 8.6-9.2 but for the faceted 8 x 6 ball, whose probe frame tilts against the anchor facet: 11.8).

So B4 (S5: a free ARAP solve with the exact region flooded from the anchor triangle only, then the windowed angle fit)
would address part of the far points of relaxed layouts only; it changes neither the centre's step (2), nor exact seeds
(3), nor the vertex (4) as specified.

### The S5 go / no-go table, applied

| Result after S4 | Measured | Row |
|---|---|---|
| far points (+-0.8 hw) step <= 2, drift <= 3 (rough 3 / 4) | ball 6.38 / 17.17, 22.01 / 19.30; field 23.59 / 21.07, 13.94 / 12.99 | over 2 x (4 / 6, rough 6 / 8) on every far point |
| coarse vertex <= 2 | 8.55-11.80 | over 2 x (4) |

**Stop: the main session asks the user (D10)** whether to build B4 (about 1.5-2 x wrap time on curved models) or ship
with the leftover wobble; S5 is not built. Per the plan the centre limits and the old-path rows stay as they are; the
three tests keep the frozen limits and are ignored until the decision. Diagnosis 2-4 is the input for that question: in
my reading B4 alone would not bring these fixtures under the limits.

## Time

**The machine was saturated**: the user's own jobs held the CPU at 100 % (Windows' processor load 100 during the perf
run) and disk G: busy; the same 48-position drag took 1.0 s at the start of the session and 4.9 s at its end. Absolute
times are not comparable with S3's; ratios measured interleaved are.

- **Levelling's own cost** (`measure_s4_times`: every placement of the perf list and S3's dome fixtures, 894, with the
  flag on, built with levelling switched off and on, interleaved, best of three, test profile): 74,020 ms not levelled
  against 74,370 ms levelled, **ratio 1.0047** (the largest single difference, 337 ms on a separate-rod dome placement,
  is noise: levelling is one pass over the stored triangles in the window plus a turn of the stored corners). Exact seeds,
  several turns and closed spines skip it entirely (`laid` is computed once, as before).
- `perf_steady_overhead_within_the_cap` and `perf_steady_parameterizations_within_200_ms` **failed in this run, and so
  did the untouched legacy `perf_wa7_parameterizations_within_200_ms` (216 ms; S3's builder 100.5 ms) and
  `perf_check_a_own_meshes_within_200_ms` (662 ms) and six sticker benchmarks**: the load, not S4 (`git diff a227ca7`
  touches no legacy path; the exact seeds that read over 1.10 x in the overhead test are never levelled). The plan's
  timing lines (4.2, as changed by the S3 decision) are left for the gate on an idle machine
  (`target\wraplock\s4\perf_and_measure.txt`).
- Not measured again under this load: the drag preview cadence and ABeautifulGame's Final (S3's numbers stand; the
  levelling adds about 0.5 % to a parameterization).

## Deviations (with reasons)

1. **The angle of a triangle is that of its map's closest rotation** (`atan2(c - b, a + d)` of the 2 x 2 map from the
   layout to the `(right, up)` plane), not the angle of the image of the layout's x axis (plan 3.6 step 1). The two are
   equal for a conformal map. Turned by `theta`, the rotation's angle turns by exactly `theta`; the x axis's image also
   picks up a term of the triangle's shear, so the plan's own check (`|phibar| < 0.01` degree after the turn) would
   depend on the layout's anisotropy: measured after the turn with the plan's definition, 0.007 (Sphere sample), 0.196
   (dome pole), 0.094 (welded rod), 2.19 (rough field), 0.016 degree (icosphere) are left; with the rotation's angle 4.5e-7.
2. **The skip at `LEVEL_MIN_DEG` is a ramp**: no turn at or below 0.25 degree (as the plan says), the turn growing
   linearly to the whole mean angle at 0.5 degree, the plan's turn from there on. With a turn that sets in at full size,
   `level_deg` jumped 0.28 degree on the icosphere line where the mean angle crosses 0.25, against the plan's own
   continuity limit of 0.2 per step; with the ramp 0.039. Every turn by hand of the zeroing test (1 degree and more) is
   the plan's.
3. **"`orient` < 0 mirrors" (plan 3.6 step 1)**, read as: the triangle's facing is its winding normal times the sign of
   its stored layout area, so a triangle laid against its winding (`orient < 0`: an inverted component) counts with its
   normal reversed and a triangle the relaxation flipped weighs nothing. Plain `geo . out` would leave an inside-out
   mesh unlevelled (`steady_levelling_ignores_the_winding_and_a_mirrored_picture`: 25 of 25 triangles counted).
4. **Readings of the tests.** Rigidity: "seams, covered equal" holds where the picture's rectangle holds whole surface and
   no seam; where a cut or a hole meets it, the counts are of the rectangle, which does not turn (asserted on the seven
   such fixtures, printed for the other two; the turn's own rigidity is asserted on all nine). Continuity: the plan's
   "across facet edges and a vertex" on the faceted icosphere of level 3 (the 8 x 6 ball and the 80-triangle icosphere
   are never levelled: no centroids in the window); on the rough field's line the turn follows the layout's own jump at
   the anchor's change (`level_deg` steps 5.7, the centre angle 8.9 levelled / 8.4 not; `measure_s4_continuity`): that is
   the drag fault of the ignored tests, not the levelling's. Reuse and threads: the S2 / S3 tests run with levelling
   (their fixtures measure under 0.25 degree, so nearly none is turned); the new test takes turned drag positions.
5. **`converge_knob` (test builds) also levels the legacy build**: the S2 / S3 comparisons of a steady case A / B build
   with "the legacy collect and anchor relaxed the same way" stay exact. Legacy builds without the knob are untouched
   (`check_s3_legacy_layouts_are_frozen` passes).
6. **The three limit tests are ignored**, with their frozen limits (not weakened), so the workspace keeps WA20 as its
   one red; their companion `steady_drag_keeps_its_frame_where_the_old_path_turns` asserts the old-path rows and the
   lock.

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, final code): **2,045 passed / 1 failed (WA20) / 103 ignored**: wte_app 788 / 0 / 28, wte_core lib
  1,198 / 1 / 75, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27. WA20 fails with the same value (`cells
  0.689751281166193..1.9861376786437033`). The brief's link test passed (the app's 788).
- **New tests**: passing (8) `steady_levelling_zeroes_the_mean_angle`, `steady_levelling_is_rigid`,
  `steady_levelling_ignores_the_winding_and_a_mirrored_picture`, `steady_exact_seeds_are_never_levelled`,
  `steady_levelling_is_continuous`, `steady_reuse_and_threads_with_levelling`,
  `steady_closed_spines_and_overlap_are_not_levelled`, `steady_drag_keeps_its_frame_where_the_old_path_turns`; ignored
  (7) `steady_drag_is_smooth_on_a_faceted_ball`, `steady_drag_across_a_cube_edge_and_corner`,
  `steady_centre_on_a_coarse_vertex` (limits not met), `measure_s4_drag`, `measure_s4_drag_detail`,
  `measure_s4_continuity`, `measure_s4_times`. Against the S3 check's 2,037 / 1 / 96: + 8 / + 7.
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK; SHA-256 `a0da5e70a960109f20830ab7127a1e7ad9f9ef0cc526d85e635911ddb8241e20`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s4.exe`.
- **Identity sweep, legacy run** (`WTE_WRAP_LAYOUT=centre`, `tools/wraplock/jobs_identity.txt`): 25 / 25 ok after one
  rerun: `wrap_surface` failed its timing assert (6b) once ("the drag started 1 Preview jobs, 0 landed": an asynchronous
  Preview job had not landed under the load) and passed alone on the rerun (kept as
  `target\wraplock\s4\identity_legacy_wrap_surface_flaky\`); S4 changes no legacy path. **305 / 305 files the same as the
  S3 checker's legacy run** (`compare_legacy_vs_s3check.txt`); against the E0 baseline the same 14 files differ as in
  S1-S3 (the wrapped body drags of `wrap_surface`, `stamp_wrap`, `workflow_path_wrap`; the fading toasts of
  `export_checks` and `export_flow`).
- **Identity sweep, steady run** (no variable): 25 / 25 ok, **305 / 305 files the same as the S3 checker's steady run**
  (`compare_steady_vs_s3check.txt`). Of the scenarios' 61 steady builds (42 case A, 19 case B), four were levelled, all
  of one text stamp on ABeautifulGame in `workflow_path_wrap` (after its move: 2.27 degrees; after its scale: 1.65; and
  the same two again on undo / redo); the scenario undoes them before every output it saves, so no file changes. Looked
  at `identity_steady/stamp_wrap/shot.png`: the round logo wrapped on the Sphere, "Steady wrap" ticked. S4 names no
  scenario.
- **Audits**: `git diff a227ca7 -- wrap_tests.rs wrap_stable_tests.rs` empty; no `Cargo.toml` / `Cargo.lock` change; no
  app file changed; every edited file keeps LF (`git ls-files --eol`); this note LF. Format 4 unchanged (no file key).

## Open issues

1. **The S5 decision** (the user's): see "The S5 go / no-go table". Diagnosis 2 suggests a different question for the
   main session than "B4 or not": the centre's on-screen step on faceted models comes from the frame's averaged normal
   meeting a tilted anchor facet (S1's probe with C8's anchor rule); a frame normal taken from the anchor facet where
   the centre is kept would give the lock's exact screen angle at the centre on a facet (the cube edge 0.00, the ball
   4.89 at facet borders) at the price of a frame normal that jumps between facets.
2. Levelling is inert on coarse meshes by its window (fewer than three centroids within half the smaller reach); a
   window integrated over the triangles was tried and does not change the verdict.
3. The plan's limits for the faceted 8 x 6 ball under the screen-angle measure may not be reachable by any
   view-independent layout (diagnosis 2, 3); the smooth control misses its 1-degree line at the centre too (2.94).
