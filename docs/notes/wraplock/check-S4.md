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

## Fixer (2026-12-02): the check's open items

Fixer of the three items the check left open (finding 1, finding 2, the gate perf tests), branch `stickers`, worktree
`_stk`, on 152fc41. Binding inputs as the check's, plus the main session's S4b decisions (S5 not built; the stored view,
the carry, the view levelling of the mean up, exact seeds never turned; the final limits table). Builds used
`CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`); the machine was loaded by the user's own jobs while building
(CPU 96 %) and idle (9-13 %) for the perf tests. Raw outputs: `target\wraplock\fix-s4\`.

### Verdict as a checker: **pass after fixes**

Finding 1 is fixed (option (a) of the check: the press re-bases the lock to the laid picture's look), which is a
deviation from plan 3.1's lock for steady stamps whose layout the cache holds: **for the main session to confirm**.
Finding 2 is not fixed: the suggested guard was built, measured and removed (it cannot tell a cone tip from a cube
corner); it stays for the main session with the evidence below. The gate perf tests pass on the idle machine.

### Finding 1: fixed, the press keeps the laid picture

Why (a): D1's second sentence ("Turning the camera between drags does not turn it", plan 0.1) is the user's; S4b made the
layout depend on the stored view, so keeping S1's reference (the frame's up) breaks it at the first frame after an orbit.
(b) accepts the break; (c) keeps the old view for the whole drag under the new camera, losing the carry's exact centre
and the view levelling exactly where the user drags. (a) keeps every S4b decision (the drag stores its own ray, the
carry, the levelling along it, exact seeds never turned) and S1's rule during the drag (one screen angle from the first
frame on); only the reference taken at the press changes, and only for a steady stamp whose layout the cache holds.

What was built:

| File | What |
|---|---|
| `wte_core/src/wrap_base.rs` | `Look` (kept by every steady build): the laid layout's anchor up `a0` (the anchor frame's up turned by the layout's turn) and plane normal `nu`; for a layout the levelling acts on, per sample of the levelling's grid the stored triangles containing it (`y3`, the orientation-turned normal), so that its mean along any view is `ViewLevel::angle(0)`'s; `turn_for(v)` = `clamp(t_R ramp(mu), +-lim)` (`mu` the laid picture's mean up on the screen of `v` against `a0`, `t_R` the anchor up whose screen direction is that mean, the mean's direction carried onto the anchor plane along `v`; 0 where the levelling skips, for exact seeds, several turns and closed spines); `lock_up(v)` = `a(t)` seen along `v`, `a(t) = cos t a0 + sin t (a0 x nu)`, `t = turn_for(v) + calib`; `calib` = at the layout's own lock view, the turn that gives the frame's own anchor up minus the predicted one. `ViewLevel::new` / `under` and `level_view` share helpers with it (`level_samples`, `window_cell`, `in_tri`, `WindowTri`, `level_rho`, `level_lim`, `level_scale`): moved code, the levelling bit for bit |
| `wte_core/src/wrap_param.rs` | `WrapParam::look` (none for a legacy build), made after the levelling (`Look::levelled`, with the levelling's view for the calibration) or after the turns (`Look::anchor`); `WrapParam::steady_look(view)` |
| `wte_core/src/doc_stamps.rs` | `Document::stamp_wrap_look(id, view)`: steady wrapped stamps only, from the cache |
| `wte_app/src/tools/transform.rs` | `lock_of`: a steady stamp whose layout the cache holds locks `on_screen(stamp_wrap_look(id, v0))`; within `LOOK_SNAP` (sine 1e-5) of the frame's own up, and without a cached layout, the frame's up as before |
| `ARCHITECTURE.md` | 1 (the outcome), 2.1, 5.12 (`steady_look`, `stamp_wrap_look`), 6.5a S4b (c) (the look), 8.6 (the lock), 9.1, 9.2 |
| `HANDOFF.md` | 5.5, the fixer's line |

Why it holds: a steady layout depends on its frame only through the anchor frame, carried along the lock's view onto the
anchor plane (fixed by the frame's up seen along the view), and, where the levelling acts, through the levelling. Under
the anchor up `a(t)` the unlevelled layout is the laid one turned by `t` (turning the anchor frame by `-t` about `nu`
turns every layout coordinate by `R(t)`, which is `turn_layout(t)`); the first frame's levelling along `v` zeroes its
mean against the frame's up seen along `v`, which the lock makes `a(t)` seen along `v`. With `t = t_R` the zeroed mean
is the laid picture's mean (exact where the levelling zeroes in full); where it would skip, `t = 0` gives the laid layout
itself; where it clamps, `t = +-lim` gives it back after the clamped turn. An exact seed is the unfolding from the anchor
frame: `t = 0` gives it back.

Measured (`fix_s4_first_frame_under_a_turned_camera_keeps_the_picture`, E0's drag lines, every fourth position, laid
under E0's camera with its ray as the view, pressed at the same point under the camera orbited by 10 / 20 / 30 / 45
degrees; the turn of the laid picture's centre / mean up on the new screen at the first frame, degrees, the largest over
the positions; the limits are the re-based maxima x 1.15 rounded up to 0.1, the frame's up must turn >= 1.5 x them where
marked):

| fixture | frame's up (S4b as checked) | re-based | limit | frame's up >= 1.5 x |
|---|---|---|---|---|
| faceted uv_sphere(8, 6) | 2.19 / 4.74, 4.34 / 6.77, 6.38 / 8.58, 9.61 / 10.02 | 0.02 / 0.02, 1.04 / 4.14, 2.05 / 5.02, 3.66 / 5.80 | 4.3 / 6.7 | centre |
| faceted icosphere | 2.39 / 2.22, 4.13 / 3.75, 5.89 / 5.13, 8.76 / 6.87 | 0.04 / 0.04, 0.05 / 0.04, 0.00 / 0.00, 3.43 / 3.23 | 4.0 / 3.8 | both |
| control uv_sphere(64, 32) | 0.31 / 0.34, 0.35 / 0.40, 0.67 / 0.50, 0.77 / 0.93 | 0.02 / 0.02, 0.07 / 0.19, 0.09 / 0.17, 0.77 / 0.93 | 0.9 / 1.1 | - |
| rough_field(24, 0.35, 7) | 4.52 / 5.40, 8.69 / 9.22, 11.89 / 16.64, 16.91 / 22.41 | 0.90 / 0.85, 1.92 / 0.96, 1.80 / 1.44, 1.50 / 1.18 | 2.3 / 1.7 | both |
| seam_cube(1.5) across an edge | 0.14 / 0.12, 0.28 / 0.21, 0.43 / 0.27, 0.63 / 0.30 | 0.00 / 0.00 at every orbit | 0.1 / 0.1 | both |
| rough field, 8 : 1 strip (clamp 3.8 degrees) | 5.59 / 5.04, 11.73 / 10.10, 15.02 / 15.33, 21.88 / 22.32 | 4.02 / 2.39, 4.87 / 3.30, 4.63 / 3.13, 2.96 / 1.53 | 5.7 / 3.8 | both |
| faceted icosphere, 8 : 1 strip | 0.81 / 0.76, 1.65 / 1.53, 2.99 / 3.57, 5.53 / 7.42 | 0.03 / 0.03, 0.06 / 0.06, 0.37 / 0.50, 3.18 / 2.60 | 3.7 / 3.0 | mean up |

What is left (`measure_fix_s4_detail` (c): per position the frame's up, the re-based lock, and the re-based lock at the
start's own origin and normal): the last two columns are equal wherever they both exist, so the remainder is not the
footprint probe under the new camera; it is second order in the frame's turn at the press (up to about 10-20 degrees):
the frame-aligned footprint, spine and relaxed rectangle turn with the frame against the surface, so the relaxed shape
differs a little (rough field position 28: centre 1.92, mean up 0.20), and on the coarse 8 x 6 ball the one relaxed
position of the line keeps 1.04-3.66 / 4.14-5.80. Grazing presses (`|v . nu| < LOCK_MIN_FACING`, the control at 45
degrees, position 4) fall back to the frame's up (0.77 / 0.93 as before). The levelling's metric (the window mean it
zeroes) is kept exactly; the tests' metric (equal weights over 0.5 hw) follows the shape.

Under the laid view (`fix_s4_the_look_is_the_frames_up_under_the_same_view`, every fourth position of all seven E0 drag
lines, the ray as both the view and the press ray): 84 of 84 presses keep the frame's up bit for bit. Before the
calibration was added the re-based lock differed there by up to 0.10 degree (faceted icosphere position 40: the levelling's
Newton zeroing stopped 0.10 degree short), 0.04 (rough field, the ramp), 0.02 (icosphere, the ramp and the screen's
non-conformity) and 1.01 on the cube corner (the fade of finding 2, then built); a press after a drag would have turned
the frame by that much. The look measures exactly as the levelling (`fix_s4_the_look_measures_like_the_levelling`: 78
levelled layouts, the look's mean against the frame's up = the levelling's own measure after its turn within 1e-12,
the same sample count and weights).

App (`a_steady_drag_after_an_orbit_keeps_the_picture`, the faceted 8 x 6 ball document of S1's test, dragged once under
camera A so that it has a view, then a one-frame drag of 2 px after an orbit of 0.6 rad yaw and 0.3 pitch, measured on
the new screen through `Document::stamp_wrap_surface` and the camera's projection): with the layout in the cache the
frame turns 9.89 degrees and the picture's centre 0.000 / mean up 4.240 (limits 0.1 / 4.9); without it (the cache dropped
by hiding and showing the model: the frame's up) the picture turns 9.892 / 16.239; under camera A again the frame keeps
its screen angle (0.0000 degree; the 2-px move itself turns the mean up by 0.366).

Unchanged, checked: the S4b drag-table tests and the S4b tests (`steady_drag_is_smooth_on_a_faceted_ball`,
`steady_drag_across_a_cube_edge_and_corner`, `steady_centre_on_a_coarse_vertex`, the carry, the levelling's continuity,
the view in the file and the reuse key; 9 tests) print every number as in build-S4b's run (`s4b_tests.txt`: the sorted
prints differ by nothing); S1's app test (`a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`, no cached layout at
the press) and S4b's app test pass; identity sweeps (this exe, `tools/wraplock/jobs_identity.txt`): legacy run
(`WTE_WRAP_LAYOUT=centre`) 25 / 25 ok, 305 / 305 files equal to the check's legacy run; steady run 25 / 25 ok, 305 / 305
files equal to the check's steady run (no scenario drags a steady stamp after an orbit; every press there is under the
laid view or has no cached layout).

### Finding 2: not fixed (the suggested guard measured and removed)

The check's guard (fade the view levelling's turn where the samples' resultant length `|sum w e^(i phi)| / sum w` is
low, 0.9 -> 0.8) was built (production, with a test knob) and measured (`run1.txt`): the smallest resultant the levelling
saw at WA23's cone tip is 0.895 (along the axis, square picture), 0.916 (0.4 x 0.2), 0.923 and 0.976 (30 degrees off);
on the drag table it is 0.887 on the cube corner, 0.992-0.999 elsewhere. With the band the tip's `level_deg` steps were
unchanged (15.00, 14.83, 23.06, 7.19 with and without), while the corner's levelled positions fell inside the band. The
"200 degrees of up" round the apex hold for unweighted directions; the facing and fall-off weights leave a resultant
like a cube corner's. The mechanism of the jumps: along the axis 32 of 48 positions are not turned (exact seeds of the
cone's developable side, or the dead band) and the relaxed ones are clamped at -+15, so `level_deg` steps between 0 and
the clamp. A rule that removed it would stop levelling where the zeroing turn exceeds the clamp, or level exact seeds
(against "exact seeds are never turned"); both change rows of the drag table (the cube corner levels by up to 13.7 and
clamps). The guard was removed again (no production change remains from it); for the main session.

### The gate perf tests (the check's third item)

Run serially on the machine while it was idle (CPU 9-13 % at the start; `perf.txt`), every placement also with a view
(the check's change): `perf_steady_overhead_within_the_cap` **passes** (the perf list and S3's domes: legacy 49,624 ms,
steady 48,250 ms in all, 0.972 x; the worst placement 0.90 ms under its limit, WA7 open_box) and
`perf_steady_parameterizations_within_200_ms` **passes** (slowest steady parameterization 109.6 ms, WA7 two_blocks with
Jump and Overlap; limit 200). The look adds one pass over the window's triangles and one look-up per sample to a steady
build (the levelling with a view does the same about 35 times); `stamp_wrap_look` at a press is one pass over about
200 samples.

### Results

- **Workspace tests** (this commit): **2,066 passed / 1 failed (WA20, `cells 0.689751281166193..1.9861376786437033`, the
  known red, the same value) / 108 ignored**: wte_app 791 / 0 / 28, wte_core 1,216 / 1 / 80, brush_tips 15, end_to_end 9,
  objects 8, project_roundtrip 27 (+ 4 tests, + 1 ignored measurement against the check).
- **Clippy** `--workspace --all-targets`: 0 warnings.
- **Release build** OK, SHA-256 `4f64210904b8ddca7b629f0eebab6bd146c577ed0e2a34d87c711f70b9cb513c`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_fix_s4.exe`.
- **Identity sweeps** (this exe): legacy 25 / 25 ok, 305 / 305 files equal to the check's legacy run; steady 25 / 25 ok,
  305 / 305 equal to the check's steady run (`compare_*_vs_check.txt`).
- **Audits**: no `Cargo.toml` / `Cargo.lock` change; every edited file LF as before; no test knob left switched on.

### Files changed by the fixer

`crates/wte_core/src/wrap_base.rs`, `crates/wte_core/src/wrap_param.rs`, `crates/wte_core/src/doc_stamps.rs`,
`crates/wte_core/src/wrap_steady_tests.rs` (three tests, one ignored measurement, `rebased_lock`),
`crates/wte_app/src/tools/transform.rs` (`lock_of`, `LOOK_SNAP`, one test), `ARCHITECTURE.md`, `HANDOFF.md`, this note.
All LF; no `Cargo.toml` / `Cargo.lock` change.
