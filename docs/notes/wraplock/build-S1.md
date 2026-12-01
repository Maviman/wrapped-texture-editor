# Build note: package S1 (STEADY_WRAP_PLAN 5 S1: the steady drag, the flag, the file, the panel)

Branch `stickers` (worktree `_stk`), on 5d19a39 (E0, checked). Limits: `docs/notes/wraplock/e0.md` section 5 (frozen).
As the plan says, the core layout ignores the flag in this package: a steady stamp bakes exactly like a legacy one, but
it has the locked drag, the probe, the flag in the file and the reuse key.

## Status

**Done.** Every S1 item of the plan is built with its tests. Every frozen S1 limit is met, including
`steady_probe_drops_an_antenna_hit` at 4.5 degrees for the tip **and** the side. The two E0 findings on the probe are
fixed in the real probe (section "The probe"). S3 was not touched, because the main session's decision is pending.

## What was built

| File | What |
|---|---|
| `wte_core/src/stamp.rs` | `Projector::steady: bool` (after `wrap`; plan 2.1, C1) |
| `wte_core/src/stamp_bake.rs` | `from_surface` sets `steady: false`; `Projector::moved_locked(position, normal, w, view)` and `moved_locked_right` (plan 3.1; f64 inside); `LOCK_MIN_FACING = 0.1`. `moved_to` and `rotated` untouched |
| `wte_core/src/footprint.rs` (new, LF) | `FootprintProbe`, `PROBE_*` constants, `Document::footprint_probe`, `footprint_probe_by` / `probe_detail` (crate: any ray caster, the residuals for the tests), `solve_spd` (crate) |
| `wte_core/src/lib.rs` | `pub mod footprint; pub use footprint::*;` |
| `wte_core/src/wrap_param.rs` | `SteadyInfo` (plan 2.1, C2); `WrapParam::steady` and `steady_info` (fields and accessors; `SteadyInfo::default()` for every build in S1); `serves_with` returns false when `p.steady != self.steady` |
| `wte_core/src/doc_stamps.rs` | `Document::stamp_wrap_steady(id) -> Option<SteadyInfo>` (from the cache, as `stamp_wrap_stats`) |
| `wte_core/src/project/manifest.rs` (CRLF kept) | `PlacementEntry::Projected::wrap_steady` (`#[serde(default, skip_serializing_if = "is_false")]`), read and written next to `wrap_overlap`; the test helper's one line `steady: false` (the only edit to existing core test code the plan allows); new test `steady_flag_round_trips` |
| `wte_core/src/project/save.rs` (CRLF kept) | `required_reader`: 4 when any projected stamp has `steady` (also a Project stamp keeping it); doc comment |
| `wte_core/src/wrap_steady_tests.rs` | the S1 tests and helpers (`screen_dir_along`, `lock_of`, `locked`, `antenna_views`, `dome_and_rod_objects`), `steady_fingerprint` now also hashes `SteadyInfo`, ignored `measure_s1_probe` |
| `wte_core/tests/project_roundtrip.rs` | new test `steady_old_files_open_off` |
| `wte_app/src/state.rs` | `StampSettings::steady` (`#[serde(skip)]`, default true); `wrap_layout_from_env` + test |
| `wte_app/src/app.rs` | `WTE_WRAP_LAYOUT=centre` read once next to `WTE_STAMP_MODE`, logged ("new wrapped stamps: Steady wrap on / off ...") |
| `wte_app/src/tools/mod.rs` | `steady_frame(doc, xf, ray, m)` (the shared helper of plan 3.2); test support `state_with_doc` |
| `wte_app/src/tools/transform.rs` | `Drag::lock: Option<Lock>`, `struct Lock { s, from_right, m }`, `lock_of` (at the press, Body handle, Wrap, 3D view), `locked_move`, the Wrap arm of `dragged` before the Project arm; the Project arm is the same text as before (the diff shows only the import line changed). Tests |
| `wte_app/src/tools/stamp_place.rs` | `StampPlaceTool::projector` takes the pointer position: in Wrap with the tools' Steady wrap the frame is built on the probe's origin and normal and `steady = true`; Project never carries the flag. Tests |
| `wte_app/src/panels/tool_options.rs` | `STEADY_HOVER`, `steady_control` (checkbox "Steady wrap" under the mode selector: tools and selected stamp), `pressed_text` and the "Pressed over ..." line (shown only when `islands > 0`: never in S1), `placement_fields(.., steady_default, ..)`: Project -> Wrap sets the tools' setting in the same Final edit, Wrap -> Project keeps it. Test of the line |
| `wte_app/src/control_sweep/panel_tests.rs` | new test `the_steady_checkbox` only (the two round-6 tests unedited) |
| `ARCHITECTURE.md` | 1.6e (new), 2.1 (the two new files), 5.12 (`steady`, `moved_locked`, `LOCK_MIN_FACING`, the probe API and algorithm, `SteadyInfo`, `serves`), 5.20 (`stamp_wrap_steady`), 7.2 (`wrap_steady`), 7.3 (`required_reader`, the frozen fixtures), 8.x `StampSettings::steady`, 8.6 (a "Steady wrap" paragraph: placement / hover with the probe, the locked drag, the checkbox, `WTE_WRAP_LAYOUT`), 9.1 / 9.2 (the tests) |
| `HANDOFF.md` | 4.2 `WTE_WRAP_LAYOUT`; 5.5 Steady wrap (E0, S1); section 6 the user's decisions D1-D12 and the main session's points; section 8 item 8 |

## Measured numbers against the frozen limits

### Core

| Test | Limit (e0.md 5) | Measured |
|---|---|---|
| `steady_moved_locked_keeps_the_screen_angle` (1,000 seeded cases, half of them perspective, 3 moves each) | screen angle within 1e-4 rad; `None` below `LOCK_MIN_FACING`; start frame back within 1e-6 | worst 7.1e-7 rad; 306 edge-on moves give `None` and every `None` is below 0.1; start frame back within 6.7e-7 (chord of the axes) |
| `steady_moved_locked_right_branch` (extra) | the right direction keeps its screen angle | within 1e-4 rad (start frame with its up along the view) |
| `steady_moved_locked_drags_compose` (pentagon round +Z on `uv_sphere(64, 32)`, one perspective camera) | new <= 1e-5 rad; old >= 2e-2 rad | 20 degrees: new 5.8e-9 rad, old 0.29364 rad; 40 degrees: new 5.7e-10, old 1.20830 (E0 with radial rays: 0.29280 / 1.20450) |
| `steady_moved_locked_has_no_pole` (dome top seen from straight above, perspective) | step <= 1e-4 rad | circle of 361 positions 1.2e-7; line beside the pole 1.4e-7; line through the pole 1.1e-7; every frame made |
| `steady_probe_on_a_smooth_ball_is_the_hit` (head-on, 64 points) | bit for bit | 64 / 64 (points turned by 0.37 of a segment, see deviation 3) |
| `steady_probe_averages_facets` (`faceted(uv_sphere(8, 6))`, 48 positions) | probe step <= 0.5 x hit step | 14.81 / 43.61 = **0.339** |
| `steady_probe_drops_an_antenna_hit` | 45 degrees, tip and side: dropped, normal <= 4.5 degrees, origin <= 1.5 r; old side >= 60 degrees | table below: tip 0.06 degrees / 0.02 r, side 2.13 / 0.86 r, old side 90.0 |
| `steady_probe_edge_cases` | no hit `None`; < 7 hits the hit; thin rod the hit; hidden objects not sampled | as stated (hidden rod = the dome alone bit for bit, 5 views; the rod changes the probe when shown in >= 4) |
| `steady_probe_is_deterministic` | bit-equal | every probe of the 7 drag lines and the 10 rod views, twice, bit-equal |
| `steady_flag_round_trips`, `steady_required_reader`, `steady_old_files_open_off`, `steady_is_part_of_the_reuse_key` | as written | pass; `required_reader`: 1 projected, 3 wrapped / option kept, **4** steady wrapped and steady kept on a Project stamp, 2 text effect, 4 styles; the saved file says 4 and loads the flag back; the three frozen fixtures open with the flag off (2 projected stamps, both in v3) and the v3 re-save hashes to `E0_V3_RESAVE_MANIFEST`; the param made off does not serve on and the reverse, same fingerprint, default `SteadyInfo` |

The probe on the dome with a rod (r 0.04, h 0.3, picture half 0.35; Welded and Separate give the same numbers;
`measure_s1_probe`; E0's prototype in brackets):

| aim, view | hit normal vs +Y | dropped | kept | normal vs +Y | origin from the foot | centre residual / m | others / m |
|---|---|---|---|---|---|---|---|
| tip, 45 degrees | 0.0 | yes | 10 | **0.06** (8.44) | **0.02 r** (1.11 r) | 0.868 | 0.001 |
| side 0.15 up, 45 degrees | 90.0 | yes | 14 | **2.13** (3.24) | **0.86 r** (1.21 r) | 0.429 | 0.001 |
| side 0.05 up, 45 degrees | 90.0 | yes | 16 | 2.27 (0.50) | 0.95 r (1.01 r) | 0.139 | 0.003 |
| tip, from straight above | 0.0 | **yes** (fallback) | 18 (12) | **0.00** (0.00) | **0.03 r** (7.50 r) | 0.854 | 0.000 |
| tip, 30 degrees (added) | 0.0 | yes | 18 | 0.22 | 0.03 r | 0.887 | 0.002 |

The side 0.05 up is 2.27 degrees against E0's 0.50: the origin now lies on the dome where the side point's nearest
point is (0.95 r from the foot, normal 2.2 degrees off +Y there: the dome's own normal at that point), not at the
foot's normal; well inside 4.5.

The probe on E0's drag lines (`measure_s1_probe`; m = the smaller half size):

| fixture | hit normal step max | probe normal step max | ratio | centre dropped | dead band taken | probe vs hit normal max |
|---|---|---|---|---|---|---|
| faceted uv_sphere(8, 6) | 43.61 | 14.81 | 0.339 | 0 of 48 | 34 | 23.93 |
| smooth uv_sphere(8, 6) | 2.20 | 3.10 | 1.413 | 0 | 41 | 2.99 |
| faceted icosphere | 22.46 | 10.93 | 0.487 | 0 | 4 | 19.76 |
| control uv_sphere(64, 32) | 2.58 | 2.79 | 1.082 | 0 | 35 | 1.22 |
| rough_field(24, 0.35, 7) | 5.80 | 2.85 | 0.492 | 0 | 1 | 10.87 |
| seam_cube(1.5) across an edge | 90.00 | 41.99 | 0.467 | 0 | 44 | 41.99 |
| seam_cube(1.5) round a corner | 90.00 | 32.47 | 0.361 | 0 | 32 | 50.48 |

Where the centre is kept the real probe gives the same normals as E0's prototype (same rows as e0.md section 3); no
centre is dropped on a faceted, rough or cube fixture. Smooth ball, 64 points, the view turned off the normal by 0 / 20
/ 45 / 60 degrees: the dead band is taken at 62 (E0's exact points; 64 at the shifted points) / 64 / 0 / 0, the probe's
normal at most 0.09 / 0.00 / 1.06 / 2.55 degrees off the hit's (see open issue 1).

### App

| Test | Limit | Measured |
|---|---|---|
| `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`: zigzag over `faceted(uv_sphere(8, 6))`, 24 frames | frame's screen angle within 0.1 degree; one entry; no parameterization in a frame; gizmo within 3 px (centre kept); old `moved_to` >= 0.2 degree | steady and legacy: **0.0000** degrees (also 0.0000 at the frame's origin), 1 entry, gizmo 0.00 px, every frame a new placement; old rule **21.21** degrees |
| the same across an edge of the Cube sample, arrow turned 30 degrees (finding 2 of check-E0: the path made harder) | as above | steady and legacy: 0.0000 degrees, 1 entry, gizmo 0.00 px; old rule **2.70** degrees (>= 0.2) |
| `a_projected_drag_is_unchanged` | 24 frames bit for bit = `moved_to` | equal (origin and rotation bits, every field; depth re-fitted as before) |
| `a_drag_over_an_antenna_centres_on_its_foot` (Welded dome, seen 57 degrees above the horizon) | origin within 1.5 r of the axis on the dome; gizmo distance reported (C7) | tip: 0.02 r off the axis, on the unit sphere within 1e-4, gizmo **33.7 px** from the cursor; side: 0.85 r, 4e-4, gizmo **15.3 px**; frame turn along the cursor's ray 0.0000 degrees, at the frame's origin 0.39 / 0.15 degrees (the frame sits at the foot, seen along another ray) |
| `new_wrapped_stamps_are_steady_and_projected_ones_are_not` | image, sticker, text: Wrap steady, Project never, `centre` none | pass; a projected image stamp's project needs reader 1, a steady one 4 |
| `the_steady_checkbox` | greyed out in Project, one entry per click, Project -> Wrap sets it, Wrap -> Project keeps it, locked: nothing; tools queue nothing | pass (images and texts) |
| `hover_click_and_drag_agree` (Welded dome, cursor on the tip and beside it) | hover = placed = zero-length drag | bit-equal corners; the placed frame on the tip is 0.02 r from the axis on the dome; the zero-length drag keeps the placement and adds no entry |

### Time (plan 4.2)

Machine: i7-9700K, RTX 5070, Windows 11; disk G: was saturated by the user's own jobs when S1 started (0 % idle) and
26-36 % idle at the end; builds on C: (deviation 7). Test profile (opt-level 1).

| Line | Limit | Measured |
|---|---|---|
| Drag frame of a steady wrapped stamp, UI thread, max (`perf_steady_drag_frame`, 24 frames, Preview bakes deferred as in the app, picture 15 % of the model) | <= the same drag of a Project stamp + max(30 ms, 25 %) | Sphere sample: Project max 0.25 ms (median 0.23), steady 0.26 ms (median 0.24), limit 30.25 ms. `high_poly_sphere.obj` (998,000 triangles, `WTE_HIGH_POLY_SPHERE` = the main tree's copy): Project 0.98 ms (0.69), steady **1.63 ms** (0.58), limit 30.98 ms |
| 19 probe rays | reported | the whole probe (19 rays and the fit), best of 200 (`measure_s1_probe`): 9.6 us on the Sphere sample, 5.4 us on the dome with a rod; E0's 19 raycasts alone: 5.4 us (Sphere), 10.2 us (high_poly_sphere) |
| One parameterization with steady on | <= 1.10 x legacy + 2 ms (S2 measures it) | not changed in S1: the layout ignores the flag (`steady_is_part_of_the_reuse_key`: the same fingerprint flag on and off) |

## Deviations (with reasons)

1. **The probe differs from plan 3.2 in three points** (the main session's brief asked for the two E0 misses to be fixed
   in the real probe):
   - The height fit takes the **ring samples only**; the centre sample is tested against the surface round it, never
     fitted with it. With the centre in the fit (the plan's text) a rod's tip seen from straight above bends the
     paraboloid, the inner ring is thrown out with the centre, and the outer ring alone (one radius) makes the fit
     singular: E0's fallback to the tip.
   - A **singular paraboloid falls back to a plane fit** of the same samples (the brief's suggestion), then to the hit.
   - A **dropped centre goes to the nearest point of the fitted surface** (Gauss-Newton from the point straight below,
     64 steps; straight below when it does not settle or moves farther than the outer ring), and the normal is the
     fitted surface's normal there. The plan moves the centre along `-nbar` and keeps `nbar`, the samples' mean normal:
     seen at 45 degrees the samples land beside the rod (where the view line meets the dome), so `nbar` is the dome's
     normal there, 8.4 degrees from the foot's, and the drop along it misses the foot by 1.1 r. The fitted paraboloid's
     slope at the foot is the dome's normal at the foot within 0.06 degrees.
   - Where the centre is kept everything is as the plan says (`nbar`, the dead band, the hit's position); the numbers on
     the drag lines equal E0's prototype's.
2. **`moved_locked_right`** is a second public function (the plan's signature has no place for `from_right`).
3. **The smooth-ball test's 64 points are E0's turned by 0.37 of a segment.** E0's points lie on whole segments, so
   every view ray runs exactly along a meridian edge of `uv_sphere(64, 32)`; at two of them `Bvh::raycast` hits neither
   triangle of the edge (a crack of the ray test, not new) and the centre ray goes through to the far side of the ball.
   The real probe rightly drops that far sample and gives the front surface, so it is not "the hit"; E0's prototype fell
   back to the far hit and counted it. The claim of the test (head-on, bit for bit) is unchanged; the same crack is
   why the hidden-object check aims 0.0031 off the dome's z = 0 meridian.
4. **A click without motion on a wrapped stamp** returns the start placement in `dragged` (the press position itself):
   with the lock a re-made frame differs from the stored one in the last bits, which would have made a click an edit.
5. **`a_drag_over_an_antenna_centres_on_its_foot` and `hover_click_and_drag_agree` look from 57 degrees above the
   horizon.** At 40 degrees (first try) 12 of the 18 ring rays pass beyond the 60-degree rim of the dome fixture, so
   the probe keeps the hit (fewer than 7 samples: plan step 2, as it should); the core test's 45-degree view keeps 10.
6. **The locked-drag measure skips frames that made no new placement** (no hit or edge-on: the stamp keeps the last
   frame, made along an earlier ray); the faceted-ball and Cube tests assert that all 24 frames made one.
7. **Builds and tests used `CARGO_TARGET_DIR` on C:** (`<scratchpad>\cargo-target\s1`): disk G: was saturated by the
   user's own jobs (0 % idle when S1 started). The release exe was copied to `target\release\wrapped_texture_editor.exe`
   in the worktree.
8. Extra tests beyond the plan's list: `steady_moved_locked_right_branch`, `the_pressed_line_names_the_raised_parts`,
   `wrap_layout_env_switch_and_session_only_steady`, ignored `measure_s1_probe`.
9. **Scenario `wrap_surface` step (9) expects `min_reader_version` 4 when the text is steady** (the plan says "Scenario:
   none new"; the change is to an existing assert). The text placed by the Text tool in Wrap is steady by default, so
   the saved project needs reader 4 (plan 2.1); the assert expected 3 and failed in the default run. It now asserts 4
   with `wrap_steady` on the text only, and 3 with no key when the tools' Steady wrap is off (`WTE_WRAP_LAYOUT=centre`,
   the legacy run). Scenario doc and ARCHITECTURE 9.2 updated.

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, final run on the committed code): **1,991 passed /
  1 failed (WA20) / 83 ignored**: wte_app 787 / 0 / 28, wte_core lib 1,145 / 1 / 55, brush_tips 15, end_to_end 9,
  objects 8, project_roundtrip 27. WA20 fails with the same value as before (`cells 0.689751281166193..1.9861376786437033`).
  Baseline after E0 1,970 / 1 / 81, plus S1's **21 new passing** and **2 new ignored** tests:
  - wte_core lib (12): `wrap_steady_tests::steady_moved_locked_keeps_the_screen_angle`,
    `steady_moved_locked_right_branch`, `steady_moved_locked_drags_compose`, `steady_moved_locked_has_no_pole`,
    `steady_probe_on_a_smooth_ball_is_the_hit`, `steady_probe_averages_facets`, `steady_probe_drops_an_antenna_hit`,
    `steady_probe_edge_cases`, `steady_probe_is_deterministic`, `steady_required_reader`,
    `steady_is_part_of_the_reuse_key`; `project::manifest::tests::steady_flag_round_trips`.
  - project_roundtrip (1): `steady_old_files_open_off`.
  - wte_app (8): `tools::transform::tests::a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`,
    `a_projected_drag_is_unchanged`, `a_drag_over_an_antenna_centres_on_its_foot`;
    `tools::stamp_place::tests::new_wrapped_stamps_are_steady_and_projected_ones_are_not`, `hover_click_and_drag_agree`;
    `control_sweep::panel_tests::the_steady_checkbox`; `panels::tool_options::tests::the_pressed_line_names_the_raised_parts`;
    `state::tests::wrap_layout_env_switch_and_session_only_steady`.
  - ignored (2): `wrap_steady_tests::measure_s1_probe`, `tools::transform::tests::perf_steady_drag_frame`.
- The link test of the brief
  (`link::tests::an_own_write_is_used_up_when_seen_so_the_same_bytes_from_the_editor_are_reported`) passed in both full
  runs and 3 of 3 times alone (G: 26-36 % idle): no change made.
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK; exe SHA-256 `0b9e79b7a6dc5d762e17677c87aea3684284dac9c618e9346cc54d8cbe167b58`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s1.exe`.
- Audits: `git diff 5d19a39 -- wrap_tests.rs wrap_stable_tests.rs` empty; `moved_to` and the Project arm of `dragged`
  unchanged (the diff of `transform.rs` removes only the import line); no `Cargo.toml` / `Cargo.lock` change;
  `FORMAT_VERSION` 4; `manifest.rs` and `save.rs` keep CRLF on every line (961 / 1,435 lines), every other edited and
  new file is LF.

### Identity sweep (plan 5 S6 (b) step 2: the legacy run)

`WTE_WRAP_LAYOUT=centre sh tools/objtabs/sweep.sh target/release/wrapped_texture_editor.exe target/wraplock/s1/identity_legacy
tools/wraplock/jobs_identity.txt`, then `tools/sticker/compare_baseline.py target/wraplock/baseline/identity ...`
(report `target\wraplock\s1\compare_legacy.txt`). **25 / 25 jobs ok.** 291 files the same; the 14 that differ, each
with its reason:

| File | Why |
|---|---|
| `wrap_surface/shot.png`, `shot_before_save.png`, `shot_text.png`, `shot_wrap.wtep` | written after step (6), the body drag of the wrapped S (allowed: the lock is not gated); max 2 levels on the screen; the composites of steps 1-5 (H0, H1, H2 and the others) are the same hashes as the baseline's, steps 8 and 9 differ (after the drag) |
| `stamp_wrap/shot.png` | the `stamp` scenario with `WTE_STAMP_MODE=wrap` drags the wrapped stamp's body after placing it (allowed); the picture is in the same place, turned a few degrees (screen lock against `moved_to`; looked at) |
| `workflow_path_wrap/shot.png`, `shot.wtep`, `shot_export/ABeautifulGame_Chessboard.{ora,png,psd}`, `..._L02_text_WTE.png` | the workflow moves wrapped stamps (allowed); the Pawn set's files are the same |
| `export_checks/shot.png`, `export_checks/shot_hidden.png`, `export_flow/shot.png` | **not S1**: the stack of info toasts in the view's lower right corner. Toasts fade by wall-clock time; the baseline runs took 12 s / 23 s (loaded machine), these 4 s / 20 s, so one or two older toasts ("Exported 4 files...", "Exported 5 files...", "Exported flow_cube.zip...") are still visible. The two runs of this one exe (legacy and steady) differ from each other in the same place of `export_checks/shot.png` (8,687 px): the picture varies from run to run. `export_checks/shot_hidden.png` is the same in both runs of this exe, so for it the timing explanation is plausible, not proven. Both scenarios' exports are byte for byte the baseline's |

`text_wrap` and `fuzz_path_wrap` are the same as the baseline; `export_flow`'s export bytes are the same as the baseline's
(plan step 4). Screenshots are compared inside the central view only (the side panel, which has the new checkbox row,
is outside the compared box).

### The steady run (for the record; plan step 3 belongs to S6)

The same jobs without `WTE_WRAP_LAYOUT` (`target\wraplock\s1\identity_steady`): **25 / 25 ok** (after deviation 9).
Besides the legacy run's list, the outputs of wrapped stamps placed through the tools now differ, as they should:
`export_flow`'s wrapped "Logo" stamp (`L04`) and the composites holding it (gltf / glb / fbx flows; the OBJ flow's is
the same: there the probe takes the hit), `fuzz_path_wrap` (its project needs reader 4), `workflow_path_wrap` (reader
4, the Pawn set too) and `wrap_surface` (reader 4: the text placed in step 7 is steady). The export_flow texture looked
at side by side: the same picture, the wrapped stamp's edge shifted by sub-texels (on the glTF cube its centre lies
0.023 from an edge, so the probe's normal is the two faces' mean, as plan 3.2 step 3 says).

## Open issues

1. **The dead band holds bit for bit only near head-on.** At views 45 / 60 degrees off the normal of a smooth ball the
   samples land asymmetrically (the far side lies farther away), the probe's normal is up to 1.06 / 2.55 degrees off the
   hit's and the dead band (0.5 degrees) is not taken: a smooth surface seen obliquely gets a normal tilted by about a
   degree. The frozen test is head-on (e0.md: "narrowed by E0, to be confirmed by the main session"). I tried the
   fitted surface's slope at the centre instead of `nbar` for a kept centre: the dead band then holds at every view on
   the smooth ball, but the coarse smooth-shaded 8 x 6 ball gets worse (the geometry's facets against its smooth
   normals: step ratio 2.30, 12.8 degrees off the hit) and the rough field too (ratio 1.36); not kept.
2. `Bvh::raycast` misses a ray that runs exactly along a shared edge (deviation 3). Pre-existing; real drags hit it
   with probability near zero, a symmetric test fixture can.
3. The steady drag's gizmo sits at a rod's foot, not under the cursor (C7, 15-34 px in the app test): hand test 27
   (S6) tells the user.
4. The layout does not use the flag yet: S2-S4.
