# Check note: package S1 (STEADY_WRAP_PLAN 5 S1: the steady drag, the flag, the file, the panel)

Checker of 48d47cc (builder's note `build-S1.md`), branch `stickers`, worktree `_stk`. Limits: `e0.md` section 5
(frozen). Builds and tests used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`, the builder's cache; disk G:
is loaded by the user's own jobs); the release exe was copied into the worktree.

## Verdict: **pass after fixes**

One major finding (the probe's height fit depended on the model's units) is fixed with a test; the rest of S1 matches
the plan item by item, every frozen S1 limit holds, and the tests catch the feature broken on purpose. Two minors stay
open for the main session (below); neither is a blocker.

## Plan S1 item by item

| Plan item | Where | Result |
|---|---|---|
| 2.1 `Projector::steady` after `wrap`; `from_surface` false; `Copy + PartialEq` kept | `stamp.rs`, `stamp_bake.rs:178` | ok |
| 2.1 manifest `wrap_steady` (`serde(default, skip_serializing_if = "is_false")`), next to `wrap_overlap`; no migration; no new float | `manifest.rs` (CRLF kept) | ok; the only edit to existing core test code is the helper's `steady: false` (C1) |
| 2.1 `required_reader` 4 when any projected stamp has `steady` (also a Project stamp keeping it), before the wrap test; doc comment | `save.rs` (CRLF kept) | ok |
| 2.1 reuse key: `WrapParam::steady`, `serves_with` compares it by hand | `wrap_param.rs:3794` | ok |
| 2.1 `SteadyInfo` (not in `WrapStats`, C2), `WrapParam::steady_info`, `Document::stamp_wrap_steady` | `wrap_param.rs`, `doc_stamps.rs` | ok; default for every build in S1 |
| 2.1 `WrapLayer::pressed`, the layout | - | not in S1 (plan: "without `pressed` and the layout") |
| 2.2 `StampSettings::steady` (`serde(skip)`, default true); `WTE_WRAP_LAYOUT=centre` read once in `app.rs` next to `WTE_STAMP_MODE`, logged; `wrap_layout_from_env` + test | `state.rs`, `app.rs` | ok |
| 2.2 `projector`: `steady = mode == Wrap && tools.stamp.steady` | `stamp_place.rs:323` | ok; Project never carries it (new test, below) |
| 2.2 selector: Project -> Wrap sets the tools' value in the same Final edit; Wrap -> Project keeps it | `tool_options.rs:845` | ok; the selected stamp's selector is the only place that switches a stamp's mode (grep) |
| 2.2 checkbox "Steady wrap" under the selector (tools and selected stamp), greyed out in Project with `WRAP_ONLY_HOVER`, hover text verbatim, one Final per click | `tool_options.rs` | ok |
| 2.2 "Pressed over N small raised parts" after `wrap_stats_lines`, only with `islands > 0` | `tool_options.rs:855` | ok (never shown in S1) |
| 2.2 `Drag::lock` (drag state only) | `transform.rs` | ok; `Lock` also carries the probe's `m` |
| 3.1 lock at the press (Body, Wrap, 3D): `w0 = a - v0 (a.f)/(v0.f)`, right branch below 1e-4; each frame `up' = w - v (w.n)/(v.n)`, `None` below `LOCK_MIN_FACING` -> `Some(d.current)`; everything else copied, `backface_cull` kept; Project arm verbatim; depth auto-fit as before | `transform.rs`, `stamp_bake.rs` | ok; derived independently: the image-plane direction of `up'` along `v` is exactly `w` (perspective included), and at the press point with the start normal it returns the start frame. `git diff` of the Project arm and of `moved_to`: unchanged |
| 3.2 probe: 19 rays through `Document::raycast`, fixed order, normal filter, height fit, depth filter, two rounds, fallbacks, dead band, the dropped centre | `footprint.rs` | ok with the builder's three documented deviations (rings-only fit, plane fallback, nearest point with its normal), which the main session's brief asked for; **finding 1** fixed |
| 3.2 app side: `steady_frame`, `m` from the bake placement for a placed stamp, the tool's half size at placement; text: probe at the click, then `anchored` | `tools/mod.rs`, `transform.rs`, `stamp_place.rs` | ok; **finding 2** (minor) |
| Core tests (12 named) | `wrap_steady_tests.rs`, `manifest.rs`, `tests/project_roundtrip.rs` | all present and green |
| App tests (7 named) | `transform.rs`, `stamp_place.rs`, `panel_tests.rs`, `state.rs` | all present and green; `panel_tests.rs` only appended to (the two round-6 selector tests unedited) |
| Scenario: none new; identity run | - | see "Identity sweep" |
| Hard rules 0.3 | - | 1: Project arm / `moved_to` / `bake_projected` / `fit_projector_depth` unchanged. 2: v1-v3 fixtures open off, v3 re-saves to `E0_V3_RESAVE_MANIFEST`. 3: `git diff 5d19a39 -- wrap_tests.rs wrap_stable_tests.rs` empty, WA20 the one red with the same value. 4: `FORMAT_VERSION` 4. 5: test. 6: one entry per drag and per click (tests). 8: the probe uses `Document::raycast` only (hidden rod test). 9: f64, serial, fixed order. 10: no `Cargo.toml` / `Cargo.lock` change; `git ls-files --eol` of every touched file unchanged (manifest.rs, save.rs CRLF; the rest LF; new files LF). 12: clippy 0 |

## Frozen S1 limits, re-measured (my runs)

| Test | Limit (e0.md 5) | Measured |
|---|---|---|
| `steady_moved_locked_keeps_the_screen_angle` | 1e-4 rad; None below 0.1; start frame 1e-6 | worst 7.09e-7 rad; start frame back 6.72e-7; 306 edge-on cases None |
| `steady_moved_locked_drags_compose` | new <= 1e-5; old >= 2e-2 | 20 degrees: 5.8e-9 / 0.29364 rad; 40 degrees: 5.7e-10 / 1.20830 |
| `steady_moved_locked_has_no_pole` | 1e-4 rad per step | 1.24e-7 (circle), 1.36e-7 (line), 1.14e-7 (through the pole) |
| `steady_probe_on_a_smooth_ball_is_the_hit` | bit-equal, 64 head-on points | green |
| `steady_probe_averages_facets` | probe step <= 0.5 x hit step | 14.81 / 43.61 = 0.339 |
| `steady_probe_drops_an_antenna_hit` | dropped; normal <= 4.5 degrees; origin <= 1.5 r; old side >= 60 | tip 45: 0.06 / 0.02 r; side 0.15: 2.13 / 0.86 r; side 0.05: 2.27 / 0.95 r; from above 0.00 / 0.03 r; tip 30: 0.22 / 0.03 r; old side 90.0 (Welded and Separate equal; unchanged by fix 1) |
| app `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball` | 0.1 degree; old >= 0.2 | 0.0000 steady and legacy, ball and Cube edge; one entry; gizmo 0.00 px; old 21.21 (ball), 2.70 (Cube edge) |
| app `a_drag_over_an_antenna_centres_on_its_foot` | 1.5 r; gizmo reported | tip 0.02 r off the axis, gizmo 33.7 px; side 0.85 r, gizmo 15.3 px (C7); frame turn along the cursor's ray 0.0000, at the frame's origin 0.39 / 0.15 degrees |
| app `hover_click_and_drag_agree` | hover = click = zero-length drag | bit-equal; the tip placement 0.02 r off the axis |
| the rest of the S1 table | as written | green |

## Findings

### 1. Major, fixed: the probe's height fit depended on the model's units

`fit_heights` built the normal equations of `h = k0 + k1 x + k2 y + k3 (x^2 + y^2)` in world units, so the diagonal
spans `1 .. m^4`, and `solve_spd` refuses a pivot under `1e-12 x` the largest diagonal element. With the ring samples
the paraboloid's pivot is about `0.06 m^4 N` against `1e-12 N`: for a picture whose smaller half size `m` is under about
2.5e-3 model units (a small glTF model in metres, e.g. the Avocado sample at 5 %) or over about 3,500 (a large model in
millimetres) the paraboloid was declared singular and the probe silently used the plane. On the dome with a welded rod
scaled by 1e-3 .. 5e-3 and by 1e4 (the same views as `steady_probe_drops_an_antenna_hit`) the result was 11.1 degrees /
1.50 r off the unit-scale answer for the tip at 45 degrees, 15.6 degrees / 2.06 r for the tip at 30 degrees and 7.6
degrees for the side: far outside the 4.5-degree / 1.5 r limit that holds at unit scale.

Fix (`footprint.rs::fit_heights`): the system is built in units of `m` (`x / m, y / m, h / m`) and the coefficients
scaled back (`k0 m, k1, k2, k3 / m`); the regularity test and the solution no longer depend on the units. At unit scale
every number above is unchanged. Test `steady_probe_is_scale_invariant` (new): the five rod views on the dome scaled by
1e-3, 2e-3, 5e-3, 1e-2, 2e-2, 5e-2, 1e3, 1e4 give the same kept count and dropped flag, the normal within 0.05 degree
and the scaled origin within 0.05 r of the unit dome's (measured: 0.000 / 0.000 at every scale). Red before the fix
(scale 1e-3, tip 45 degrees: 11.13 degrees, 1.50 r). ARCHITECTURE 5.12 (step 4) and 9.1 updated.

### 2. Minor, open: a styled sticker's probe size differs between placement and drag

At placement and in the hover the probe's `m` is the tool's half size; in a drag it is the bake placement's
(`Document::bake_placement`: a sticker style's margin grows it, e.g. about 9 % for a 12-px stroke on a 256-px
picture). This is the plan's wording (3.2: "the tool's half size at placement"), so not changed; the effect is that the
first drag frame of a styled sticker placed over a raised part can re-seat its centre slightly (a zero-length drag is
exempt: it returns the start placement). Fixing it means knowing the style margin of a stamp before it exists.

### 3. Minor, open (main session): the dead band holds only near head-on views

As the builder reported (open issue 1) and e0.md marked: on a smooth ball seen 45 / 60 degrees off the normal the
probe's normal is up to 1.06 / 2.55 degrees off the hit's and the 0.5-degree dead band is not taken. The frozen test is
head-on. The effect is a smooth tilt (no jitter); I did not change it.

### 4. Minor, for S2: the sweep's placement-bits line has no steady flag

`wrap_surface` step (10) logs the placement as bits "so a core probe can rebuild this parameterization exactly"; the
line does not log `steady`. Harmless in S1 (the layout ignores the flag); from S2 a rebuild from that line would build
the legacy layout for a steady stamp. S2 should add the flag to the line.

### Observations (no change)

- A text stamp with an off-centre anchor: the placement probe is centred on the click (the anchor), the drag probe on
  the frame's centre (the ray through the gizmo's centre), as the plan says; on a raised part the first drag frame can
  re-seat the frame.
- `Bvh::raycast` misses a ray running exactly along a shared edge (pre-existing; the builder's deviation 3). With 19
  rays per probe this is met more often, but a missed or far-side sample is dropped by the depth filter.

## Tests that would pass with the feature broken: mutation runs

Each mutation applied alone (or in groups that touch different tests), the named tests run, the code restored:

| Mutation | Tests that went red |
|---|---|
| M1: the Wrap arm of `dragged` disabled (wrapped stamps back on `moved_to`) | `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`, `a_drag_over_an_antenna_centres_on_its_foot`, `hover_click_and_drag_agree` |
| M2: `locked_move` ignores the probe for steady stamps | `a_drag_over_an_antenna_centres_on_its_foot` |
| M3: `StampPlaceTool::projector` ignores the probe | `hover_click_and_drag_agree` |
| M4: the dead band never taken | `steady_probe_on_a_smooth_ball_is_the_hit` |
| M5: a dropped centre goes straight down along `nbar` with `nbar` as the normal (the plan's original step 7) | `steady_probe_drops_an_antenna_hit` |

The flag in the key, the reader rule, the manifest key and the panel are each guarded by a test that compares the
exact value (`steady_is_part_of_the_reuse_key`, `steady_required_reader`, `steady_flag_round_trips` /
`steady_old_files_open_off`, `the_steady_checkbox`); read, not mutated.

## The plan's checker list

| Try | Result |
|---|---|
| A drag that starts with the stamp's up along the view ray | `lock_of` takes the right instead (`|s| < 1e-4`), `moved_locked_right` keeps it; derived: at the press point the right comes back exactly and `up = n x right` is right-handed. Core test `steady_moved_locked_right_branch`; the app path read (no app harness can put a stamp's up along the view and still press on it) |
| Through the silhouette and back | stateless against the start frame: a miss is no move (`None`), an edge-on frame keeps `d.current`, coming back gives the frame of the start lock again (no drift) |
| Perspective and a steep view | the core test's 500 perspective cases; the app tests use the app's perspective camera |
| A back-face hit | `Hit::normal` faces the viewer; `moved_locked` uses it as `moved_to` did; `backface_cull` is kept (it was only reset for Project stamps) |
| Wheel rotate during a drag | `ToolController::scroll` returns early while busy (unchanged) |
| Esc, Save during a drag, undo / redo | unchanged paths (`cancel_pending_edit`; the interaction guard's `finish` = one Final; history stores placements, so undo gives the exact quaternion back); one entry per drag in the app tests |
| Pen and companion input | both feed egui events (`raw_input_hook`: `pen::route`, `companion::input`), so they reach the same `ToolController` press / drag / release; no separate path to test |
| Text curve-point drag | `path_drag` is untouched (checked before the gizmo, its own Preview / Final) |
| Sticker editor | not touched by S1 (no file of `sticker/` in the diff) |
| Text with an off-centre anchor; sticker with a wide stroke | observation above; finding 2 |
| A Project file gains no `min_reader_version` | new test `a_projected_stamp_placed_after_wrap_was_tried_needs_reader_1`: tools in Wrap (hover with the probe), back to Project, click: no flag, default options, reader 1 |
| Struct literals and hashes that now see `steady` | three exhaustive `Projector` literals (C1) all set it; scenario keys that hash `{:?}` of a placement (`sticker_flow`, `sticker_tab`, `sticker_doors`) compare within one run only; `serves_with` is the only hand-written key |

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`): on 48d47cc as committed **1,991 passed / 1
  failed / 83 ignored** (the builder's numbers); after the fixes **1,993 passed / 1 failed (WA20) / 83 ignored**:
  wte_app 788 / 0 / 28, wte_core lib 1,146 / 1 / 55, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27. WA20
  fails with the same value (`cells 0.689751281166193..1.9861376786437033`). New passing tests: wte_core
  `wrap_steady_tests::steady_probe_is_scale_invariant`, wte_app
  `tools::stamp_place::tests::a_projected_stamp_placed_after_wrap_was_tried_needs_reader_1` (S1 total now 23 passing, 2
  ignored). The brief's link test
  (`link::tests::an_own_write_is_used_up_when_seen_so_the_same_bytes_from_the_editor_are_reported`) passed in both full
  runs: no change.
- **Clippy** `--workspace --all-targets`: **0 warnings** (after the last code change).
- **Release build** OK; exe SHA-256 `827acb076023c49bf93ae39624999af30a067669b061511c51d5098ed9c79d69`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s1c.exe` (the builder's
  `wte_s1.exe`, 0b9e79b7..., is kept).
- **Perf** (`perf_steady_drag_frame`, ignored, run alone, test profile): Sphere sample Project max 0.25 ms, steady 0.27
  ms (limit 30.25); `high_poly_sphere.obj` (the main tree's copy) Project 0.79 ms, steady 1.36 ms (limit 30.79).
- **Identity sweep, legacy run** (plan 5 S6 (b) step 2: `WTE_WRAP_LAYOUT=centre`, `tools/wraplock/jobs_identity.txt`,
  the new exe; outputs `target\wraplock\s1check\identity_legacy`, report `compare_legacy.txt`): **25 / 25 ok**; against
  the E0 baseline 291 files the same and the **same 14** that differ as in the builder's run (wrapped body drags:
  `wrap_surface` shot / before_save / text / wtep, `stamp_wrap` shot, `workflow_path_wrap` shot / wtep / Chessboard
  exports; toasts: `export_checks` shot and shot_hidden, `export_flow` shot). Against the builder's legacy run: 304 of
  305 files the same, the one difference `export_flow/shot.png` inside the toast box (max channel difference 14, a fading
  toast). `wrap_surface` composites: `ws_h0`, `ws_h1`, `ws_h2`, `ws_hov`, `ws_front` equal the baseline's, `ws_h8` /
  `ws_saved` (after the step-6 body drag) differ; manifest reader 3 (expected 3). The export bytes of `export_flow` and
  `export_checks` equal the baseline's. I looked at the crops: `export_checks/shot_hidden.png` differs only by one more
  "Exported 4 files to shot_ec_vis" toast above the "Exported 5 files" one (the same 8,694 px box in both the builder's
  run and mine; the baseline run was slower, so that toast had faded), `stamp_wrap` is the same stamp turned a few
  degrees, `wrap_surface` differs by at most 2 levels on the wrapped stamp (invisible).
- **Steady run** (no variable; `target\wraplock\s1check\identity_steady`): **25 / 25 ok**; against the builder's
  steady run 304 of 305 files the same, the one difference `export_checks/shot.png` in the toast box. So fix 1 changes
  no output of the sweep (no sample model there is small enough to hit it). `wrap_surface` (9): reader 4 (expected 4).
  The full shot shows the "Steady wrap" checkbox under "On the model: Project | Wrap", unticked for S (switched to Wrap by
  a scenario edit that keeps the flag off), as the plan says.

## Files changed by the check

`crates/wte_core/src/footprint.rs` (fix 1), `crates/wte_core/src/wrap_steady_tests.rs` (test of fix 1, appended),
`crates/wte_app/src/tools/stamp_place.rs` (the reader-1 test, appended), `ARCHITECTURE.md` (5.12 step 4, 9.1, 9.2;
also two raw backspace characters in the rows of `sticker_live_copy` and the live copy, written by stickers S2 where
`\badge` was meant: put back), `HANDOFF.md` (5.5 S1 line), this note. Line endings unchanged (all LF).
