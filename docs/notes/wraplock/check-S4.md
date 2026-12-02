# Check note: packages S4 (levelling) and S4b (the lock's view)

Checker of 5551e34 (S4, `build-S4.md`), 09202be (S4b spike) and c761b18 (S4b implementation, `build-S4b.md`), branch
`stickers`, worktree `_stk`. Binding inputs: the plan's S4 section and 3.6, `steady_common.txt`, the S3 decisions file,
the main session's S4b decisions (DESIGN.md section 8, build-S4b.md "Final limits": S5 not built; the view stored only
with `wrap_steady`; the carry along the view; the view-plane levelling of the picture's mean up with the 0.5 window;
exact seeds never turned; limits = measured x 1.15 where the old path is >= 1.5 x, else no regression; geometric rows
recorded). Builds and tests used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`). The machine was loaded by
the user's own jobs (CPU 94 % before the first build; a test build took 12-20 minutes): every time below is a ratio of
interleaved runs. Raw outputs: `target\wraplock\check-s4\`.

## Verdict: **fail** (one design consequence for the main session; the implementation itself passes)

S4 and S4b match the plan and the S4b decisions item by item; every limit of the final table holds and is enforced as
written; the legacy path and Project mode are untouched (legacy sweep 305 / 305 equal to S4's; the same 14 files against
the E0 baseline as in S1-S4); a steady stamp without a view keeps S4's layout by construction; the view levelling costs
under 1 % and the drag preview cadence is within 0.91-1.18 x of S4's. One small fault is fixed with a test (a view
without the flag in a file, finding 3), and two binding rules that had no red test have one now (findings 4, 5).

What keeps the verdict at **fail** is finding 1, a property of the adopted design that the S4b measurements could not
see (they drag under one camera): **a steady stamp's layout depends on its stored view, so the first frame of a drag
under a camera turned since the placement (or the last drag) re-levels it along the new view, and the picture turns on
the screen at that frame** by up to 17 degrees at the centre and 22 in the mean on the rough field for a 45-degree orbit
(4.5 / 5.4 for 10 degrees); the old path does not (0), S4 hardly does there (at most 1.1). It goes against D1 ("the picture
keeps pointing the same way as seen on screen while it is dragged") and the user's "rotates on its own". It is not a
coding error and cannot be fixed without changing S1's lock rule (below), so it is the main session's to decide.

## Plan S4 / S4b item by item

| Item | Where | Result |
|---|---|---|
| 3.6 conditions: steady, relaxed (`!exact`), one turn (`multi` counts as exact), spine not closed, every case A-D | `wrap_param.rs` (`converge && !exact && !(met_itself \|\| passed)`) | ok; `converge` is `p.steady` in production (test builds: or the S3 knob) |
| 3.6 step 1: the triangle's angle | `wrap_base::level_angle` | Deviation 1 (the closest rotation of the layout -> `(right, up)` map) accepted: re-derived by hand (`[x3 y3] = [f1 f2][e1 e2]^-1`, `atan2(c - b, a + d)`); turning the layout by `theta` lowers it by exactly `theta`, so the turn is `+phibar` |
| 3.6 step 2: weight, window from the bucketed reach | `level_angle`, `ViewLevel::new` | ok; `rho = LEVEL_WINDOW x min(reach.reach)` in both, never from `half_size` (mutation M10 below) |
| 3.6 step 3: skips | `level_turn`, `level_view` | ok with Deviation 2 (the ramp 0.25 -> 0.5 degree). S4b counts samples, not triangles, for "three" (a window inside one facet is levelled): consistent with S4b's purpose, noted |
| 3.6 step 4: clamp, every corner and seam-edge end turned (C3), `edge_pts` left | `turn_layout`, `level_turn` | ok; the 8 : 1 clamp checked (finding 6) |
| 3.6 step 5: exact seeds never turned | `exact` | ok, now also tested with views (finding 5) |
| S4b: `lock_view` stored (click ray, each Preview frame's ray, the Final the last frame's) | `stamp_place.rs`, `transform.rs::locked_move` | ok; edge-on frames keep the last good frame's view with its frame |
| S4b: saved only with `wrap_steady`, reader 4, float check | `manifest.rs`, `save.rs` | ok; read back now only with the flag too (finding 3) |
| S4b: restored by undo, one entry per drag | app test `a_steady_drag_stores_its_view_and_undo_restores_it` | ok (M4 turns it red) |
| S4b: in the reuse key only with the flag | `steady_view_bits`, `serves_with` | ok (M3 red); reuse = fresh and 1 = 8 threads with views: new test (finding 4) |
| S4b: the anchor frame carried along `v` in both places (steady anchor offset, spine) | `anchor_axes`, `wrap_base::oblique_axes` | ok: `up_a . nu = 0` exactly, `up_a - up` is along `v` (same screen direction), `(up_a x nu, up_a)` right-handed like the shortest arc's `(R right, nu x R right)`; edge-on -> shortest arc |
| S4b: levelling of the mean up seen along `v`, grid samples, 0.5 window | `ViewLevel`, `level_view`, `zeroing_turn` | ok: the sample `R(-theta) p` and its up `R(-theta)(0, 1) = (sin, cos)` re-derived; `e_right = e_up x (-v)` is the screen's right; the Newton slope is about 1 (`f - g ~ d`); serial, stored order, first containing triangle |
| S4b: no view -> S4's path exactly | `anchor_axes(.., None)` is the old expression; `level_view` is `None` -> `level`; S4's four functions unchanged (`git diff 5551e34 c761b18 -- wrap_base.rs` adds only) | ok by reading; every S2 / S3 / S4 test (no views) passes |
| S4b: unticking drops the view; session = reloaded file | `tool_options.rs` | ok; it had no test (finding 4) |
| Hard rules | - | 1: Project untouched (`steady_lock_view_is_ignored_without_the_flag`, sweeps). 2 / 3: legacy untouched (sweep), `git diff a227ca7 -- wrap_tests.rs wrap_stable_tests.rs` empty, WA20 the one red with its value. 4: format 4. 6: one entry per drag. 7: sizes from the bucketed reach. 8: no new ray or query (patch only). 9: f64, serial, stored order. 10: no Cargo change; `manifest.rs` / `save.rs` CRLF kept, the rest LF. 12: clippy 0 |
| UI thread | `locked_move`, `projector` | only `p.lock_view = Some(ray.dir)`; the levelling runs inside the parameterization (job) |

## The limits table (build-S4b.md "Final limits"), enforced as written

`check_row` asserts `new <= l` and `old >= 1.5 l` for `Limit`, `new <= l` for `Cap`, `new <= 1.1 old` for
`NoRegression`, nothing for `Recorded`; every row of `s4b_rows` matches the note's table. My runs printed the builder's
numbers to the digit. Each "old >= 1.5 x" claim holds: faceted ball mean 12.98 >= 9.6 and 15.45 >= 13.2; icosphere
centre 11.50 >= 9.6, 23.16 >= 6.75, mean drift 17.84 >= 10.8; rough field centre 8.56 >= 8.4 (the thinnest margin),
mean 9.36 >= 3.45, 6.24 >= 4.8; control centre drift 7.39 >= 4.65, mean 5.01 >= 0.9, 10.41 >= 1.2. Each row marked
"no regression" because the old path is under 1.5 x (ball centre 10.82 < 16.65, icosphere mean step 12.48 < 14.25,
rough centre drift 7.68 < 8.55, control centre step 3.82 < 5.4) is so. The cube edge's `Cap(0.5)` is the build note's
floor (the old path was steady there: its mean step 0.04 cannot be a no-regression base); I could not see that floor in
my brief, the table is binding as written. Note: the cube edge's mean step rises 0.04 -> 0.38 (within the cap).

## Findings

### 1. Major, not fixed (design; for the main session): the first frame of a drag under a turned camera turns the picture

Measured (`measure_check_s4_view_change_detail`, E0's drag cases, every fourth position): a steady stamp placed under
camera A (its view the click ray), the camera turned by `t` (about y, and `t / 2` about x), then the drag's first frame
at the same point. Turn of the laid picture on the new screen, centre / mean up, degrees (max over the positions):

| fixture | orbit | S4b: only the stored view changes | S4b: the drag's first frame | S4 (no view): first frame |
|---|---|---|---|---|
| rough_field(24, 0.35, 7) | 10 / 20 / 30 / 45 | 4.52 / 5.40, 8.69 / 9.22, 11.89 / 16.64, 16.92 / 22.41 | the same | 0.16 / 0.38, 0.12 / 0.40, 0.44 / 0.38, 0.91 / 1.11 |
| faceted uv_sphere(8, 6) | 10 / 20 / 30 / 45 | 2.19 / 4.74, 4.34 / 6.77, 6.38 / 8.58, 9.61 / 10.02 | the same | 3.96 / 2.77, 8.48 / 7.21, 9.57 / 5.91, 10.49 / 6.39 |
| faceted icosphere | 10 / 20 / 30 / 45 | 2.39 / 2.22, 4.13 / 3.75, 5.89 / 5.13, 8.51 / 6.87 | 8.76 / 6.87 at 45 | 1.51 / 1.50, 4.81 / 5.03, 4.69 / 4.23, 7.31 / 2.85 |
| control uv_sphere(64, 32) | 10 / 20 / 30 / 45 | 0.31 / 0.34 ... 0.79 / 0.93 | the same | 0.44 / 0.40 ... 4.10 / 3.32 |

The old path keeps the frame and the layout at the same point (`moved_to` of the same hit): 0. With S4b the whole jump
is the view's (the second column equals the first: the carry absorbs the probe's frame change); with S4 the coarse balls
jump about as much, from S1's screen-aligned probe finding another normal under the turned camera. So on coarse balls
S4b replaces one start-of-drag turn by another of the same size, on the smooth ball it removes it, and **on the jagged
field (the plan's fixture for the user's "jagged") it adds 4.5-17 degrees at the centre and 5-22 in the mean**, growing
with the orbit. Placing, orbiting and then nudging a sticker is the everyday flow. A click without motion changes
nothing; the corner, wheel and Rotate knob keep the stored view (no jump); undo restores.

Why it is not a checker's fix: the jump is the difference between "level as seen along A" and "level as seen along B"
of the same layout. Removing it needs the drag's lock to keep the **laid picture's** look at the press instead of the
frame's up (plan 3.1: `s` = the start frame's up seen along `v0`): at the press, measure the current layout as the first
frame will be measured (the mean up along `v0` over the levelling's window for a relaxed layout, the centre for an exact
seed; `Document::stamp_wrap_surface` gives the points, a few hundred grid look-ups) and turn `s` by the difference. The
frame then turns at the first frame while the picture does not, which changes what S1's binding tests assert (the
frame's screen angle within 0.1 degree). Options for the main session: (a) that re-based lock (S1 + S4b, tests reworded
to the picture's angle); (b) accept and tell the user that a sticker settles to the new view when it is first dragged
after the camera moved; (c) store no new view on a drag whose camera differs from the stamp's view by more than a few
degrees (keeps the old look, loses the exact centre for that drag).

### 2. Minor, not fixed (for the main session): at a cone tip the view levelling's mean is ill-defined

`measure_check_s4_cone_tip_drag` (WA23's 48-segment cone, a drag over the tip, half 0.4 x 0.4 / 0.4 x 0.2; centre and
mean-up step / drift): along the axis old 54.36 / 50.37, S4 8.73 / 12.63, S4b 10.17 / 12.09 at the centre; `level_deg`
of S4b ranges -15 .. +15 with a step of 15.00 between neighbouring positions. Seen 30 degrees off the axis: centre old
11.66 / 77.01, S4 12.95 / 69.10, S4b 18.17 / 38.16; `level_deg` -15 .. +8.06, step 23.06. The picture's up round a cone
apex spans about 200 degrees on the screen (the 161-degree surface spread over the full circle), so the circular mean
is ruled by the facing weights and swings with the view or a small move. The levelling still does what the decision says
(D8: "kept level on average"); the old path is worse at the centre along the axis and better off it. A cheap guard would
fade the turn out where the samples' resultant length `|sum w e^(i phi)| / sum w` is low (e.g. from 0.9 to 0.8): no
turn where "the mean up" has no meaning, unchanged on the drag table's fixtures (to be measured). Not built: it is a new
levelling rule.

### 3. Minor, fixed: a view without the flag in a file was kept

`PlacementEntry::to_placement` read `wrap_view` whatever `wrap_steady` said. WTE never writes that combination, but a
hand-edited or foreign file did load a non-steady stamp with a view: ticking Steady wrap then laid it along that view,
while the same stamp saved first (the view dropped) and reloaded laid without one, against "the session and a reloaded
file lay the stamp the same way". Fix (`manifest.rs`, CRLF kept): `lock_view: wrap_view.filter(|_| wrap_steady)`.
Test `check_s4_a_view_without_the_flag_is_dropped_on_load`. ARCHITECTURE 7.3 says so.

### 4. Minor, fixed (tests): two S4b rules had no test that went red when broken

- Unticking Steady wrap drops the view (`tool_options.rs`): mutation M5 (keep the view) left every test green. New app
  test `control_sweep::panel_tests::the_steady_checkbox_drops_the_lock_view`: untick drops it in the same entry, tick
  again leaves the stamp without one, undo restores it, Wrap -> Project keeps flag and view, Project -> Wrap with the
  tools' Steady wrap off drops both, and at every step the session's placement equals the manifest entry read back.
- Reuse and threads with a view: S4's `steady_reuse_and_threads_with_levelling` builds stamps without a view. New
  `check_s4_reuse_and_threads_with_the_view`: drag positions of the rough field, the faceted icosphere (levelled
  -3.42 .. 4.39 degrees) and the cube edge (exact seeds, carried) with their rays as views: 1 = 8 threads (Preview,
  Full), 38 reused sizes bake and report as fresh builds. M10 (the view window from the raw size) turns it red.

### 5. Minor, fixed (test): exact seeds with a view were never checked to stay unlevelled

M8 (exact seeds levelled when there is a view, the spike's "All" variant) kept every builder test green (on E0's drags
it changes no digit, build-S4b.md). New `check_s4_exact_seeds_with_the_view_are_never_levelled` (S4's exact-seed
fixtures with views along `out`, 25 degrees off and 30 degrees sideways, turned by hand first: no levelling ran) and
`check_s4_closed_spines_with_the_view` (WA16, WA18, WA3, WA32 with views: never levelled, the same turns / closure /
jumps, covered within 0.02; measured equal). Both go red under M8.

### 6. Checked: the sign of the turn, a long picture's clamp, WA23 with a view

- `check_s4_the_turn_levels_the_picture_on_the_screen` (plan S4's checker list, derived with the tests' own metric
  `mean_angles`, no levelling code): on the Sphere sample a hand turn of +10 / -10 degrees shows on the screen as
  +9.96 / -9.82 (no view), +9.96 / -9.82 (view along `out`), +11.06 / -10.84 (25 degrees off), +8.56 / -8.56 (30
  sideways), i.e.
  a counter-clockwise layout turn turns the picture clockwise on the screen; levelled, the picture shows +0.06 / +0.04 /
  +0.06 / +0.28 degrees off the lock (the last: this metric weighs samples equally, the levelling also by their facing),
  `level_deg` for +10: -10.01 / -10.03 / -10.05 / -9.71 (for -10: +9.99 / +9.97 / +9.95 / +10.29; the levelled result
  is the same from both sides). M2 (the turn's sign flipped) and M7 (the screen's up taken from the frame's right) leave
  19.9 / 14.9 degrees, far over the test's 0.5; M7 kept the builder's zeroing test green (it measures with the same
  code), the drag tests caught it.
- `check_s4_a_long_picture_is_clamped`: an 8 : 1 strip turned by hand -+10 is turned back by exactly the clamp of its
  bucketed reach, 3.8479 degrees (`asin(0.5 x 0.1219 / 0.9081)`), with and without a view.
- `check_s4_wa23_with_the_view`: WA23's cone tip and Cube corner as steady stamps with views along `out`, 30 degrees off
  up and sideways: one cut from the tip / corner, smear 0, covered 0.673 / 1.000, as WA23 asks. (The cone tip seen 30
  degrees off up is turned by the clamp, 15.00 degrees: finding 2.)

## Mutation runs (temporary environment switches, removed; core and app test binaries)

| Mutation | Red tests |
|---|---|
| M1 no carry (shortest arc with a view) | `steady_carry_makes_the_centre_exact_on_exact_seeds`, both drag tests, `steady_lock_view_is_part_of_the_reuse_key` |
| M2 the view levelling's turn negated | `steady_view_levelling_zeroes_the_mean_and_is_continuous`, both drag tests, `check_s4_the_turn_...` |
| M3 the view not in the reuse key | `steady_lock_view_is_part_of_the_reuse_key` |
| M4 a drag stores no view | app `a_steady_drag_stores_its_view_and_undo_restores_it` |
| M5 unticking keeps the view | only the new `the_steady_checkbox_drops_the_lock_view` |
| M6 the manifest writes the view without the flag | `steady_lock_view_in_the_file` |
| M7 the screen's up from the frame's right | both drag tests, `steady_centre_on_a_coarse_vertex`, `check_s4_the_turn_...`, `check_s4_a_long_picture_is_clamped` (not the builder's zeroing test) |
| M8 exact seeds levelled with a view | only the new `check_s4_exact_seeds_...`, `check_s4_closed_spines_with_the_view` |
| M10 the view window from the raw size | `check_s4_reuse_and_threads_with_the_view`, `steady_view_levelling_zeroes_...`, `check_s4_a_long_picture_is_clamped` |

## Time (test profile, loaded machine, interleaved best of three)

- **The view levelling's cost** (`measure_check_s4_times`, the perf list and S3's dome fixtures, 894 placements, a view
  25 degrees off `out`; 68 are turned by it): legacy 76,779 ms, S4 (no view) 75,240, S4b 75,396, S4b with levelling
  off 74,685: S4b / S4 **1.002**, the levelling at most **0.95 %** (an upper bound: test builds also measure before and
  after the turn). The largest single difference (260 ms on WA7's fold, a tiny picture with Jump and Overlap) is load
  noise: one levelling is about 35 evaluations of a 200-sample grid. The perf tests the gate runs
  (`perf_steady_overhead_within_the_cap`, `perf_steady_parameterizations_within_200_ms`) now take every placement also
  with a view; they were not run here (load; the gate on an idle machine).
- **The drag preview cadence** (`measure_check_s4_cadence`: per drag position the frame, the parameterization and the
  Preview bake, as one drag frame's Preview job; medians over 24 positions): S4b / legacy 0.71-1.14, S4b / S4 0.91-1.18
  (rough field 101.8 ms against S4's 86.3: the view levelling turns most of its positions; faceted ball 86.8 / 89.8,
  icosphere 82.7 / 80.9, control 89.9 / 98.8, cube edge 106.8 / 107.9, corner 137.7 / 129.2, plain dome 381.0 / 358.3,
  welded dome 355.0 / 346.4, Sphere sample 264.1 / 276.8). Maxima are dominated by the load.
- ABeautifulGame's Final was not measured again: S4b adds under 1 % to a parameterization (S3's numbers stand).

## Results

- **Workspace tests** on c761b18 as built (my run): 2,053 passed / 2 failed / 102 ignored: WA20 (same value) and WA19,
  whose timing assert ("8 turns within 8 x one turn + 50 ms") missed in all four attempts under the load (557-677 ms
  against limits of 448-652 ms); WA19 passed in the final run. **Final** (this commit): **2,062 passed / 1 failed (WA20,
  `cells 0.689751281166193..1.9861376786437033`) / 107 ignored**: wte_app 790 / 0 / 28, wte_core 1,213 / 1 / 79,
  brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27 (+ 8 tests, + 5 ignored measurements).
- **Clippy** `--workspace --all-targets`: 0 warnings.
- **Release build** OK, SHA-256 `d16ca39db8aa8a1647204f9b82146f3fd202d9eb0a8cac32516e163b5abd8ab6`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_check_s4.exe`.
- **Identity sweep, legacy run** (`WTE_WRAP_LAYOUT=centre`, `tools/wraplock/jobs_identity.txt`): 25 / 25 ok
  (`wrap_surface`'s (6b) Preview assert passed); **305 / 305 files equal to S4's legacy run**; against the E0 baseline
  the same 14 files as in S1-S4 (the S1 lock on legacy wrapped drags, fading toasts).
- **Identity sweep, steady run**: 25 / 25 ok; against S4's steady run 37 files of 6 jobs differ (`stamp_wrap`,
  `text_wrap`, `wrap_surface`, `workflow_path_wrap`, `fuzz_path_wrap`, `export_flow`): each places or drags a steady
  stamp with the Stamp / Text / Transform tool, which now stores a view (carry and view levelling). Looked at
  `target\wraplock\check-s4\steady_vs_s4_shots.png` (S4 left, this exe right): the logo on the Sphere, "WTE 2026",
  "WRAP AROUND", the pawn's stamp and the Cube's two logos are all laid whole, turned by a few degrees against S4 (the
  Cube's second logo, dragged near an edge, by the carry onto the anchor face); nothing missing or torn.
- **Audits**: no `Cargo.toml` / `Cargo.lock` change; `manifest.rs` keeps CRLF, every other edited file LF; no
  mutation switch left (`WTE_CHECK_MUT` absent); this note LF.

## Files changed by the check

`crates/wte_core/src/project/manifest.rs` (finding 3), `crates/wte_core/src/wrap_steady_tests.rs` (seven tests, five
ignored measurements, `closed_spine_cases` and `exact_seed_cases` shared with S4's tests, the two perf tests with
views), `crates/wte_app/src/control_sweep/panel_tests.rs` (one test), `ARCHITECTURE.md` (7.3, 9.1, 9.2), `HANDOFF.md`
(5.5), this note.
