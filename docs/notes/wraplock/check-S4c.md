# Check note: package S4c (independent, adversarial check)

Branch `stickers` (worktree `_stk`), checked at 224f055 (S4c, status partial). Binding inputs: `steady_s4c_decision.txt`
(the newest; copied into DESIGN.md section 8 by the builder, checked word for word), `steady_s3_decision.txt`,
`steady_common.txt`, DESIGN.md section 8, build-S4b.md's final table, build-S4c.md. Builds used `CARGO_TARGET_DIR` on C:
(`<scratchpad>\cargo-target\s1`). Raw outputs: `target\wraplock\chk4c\`.

## Verdict: **fail** (the package's build is sound; the decision's acceptance is not fully met)

Every number of build-S4c.md was measured again and is equal; no defect was found in the production code. Four test
gaps / weaknesses were found and fixed (tests and a test-build invariant; no production behaviour changed). What keeps
the verdict at fail is what the builder reported as "partial": acceptance items of the decision that option (e) does
not reach and that no checker fix can reach without a design choice (below, "Open for the main session"). The decision
pre-decided this outcome ("if neither holds everything, choose the one that holds b. and a., report partial"); the
builder followed it, so the main session decides.

## Item by item against the decision

| Item | Result | Measured by the check |
|---|---|---|
| Fallback rule: (b) broke a bold limit, so (e) | followed | `measure_s4c_drag_table`: (b) 7.39 > 6.4 (faceted ball mean up step), 2.52 > 2.3 (rough field), equal to the note |
| (e): carry first; lay again only when the view levelling clamps; keep the smaller residual, tie = carry | as decided | code read (`wrap_param_from`, `BuildCtx`, `level_view`); `steady_s4c_lays_a_clamped_carried_layout_again_by_the_shortest_arc` 121 placements (31 / 86 / 3 / 1 by class); mutations M1, M2 red |
| Exact carried seeds never turned | holds | cube edge centre step / drift 0.00 / 0.00; `s4c_class` checks `level_deg == 0` on every exact carried seed |
| An exact arc seed: levelled by the same rigid turn | holds | `steady_s4c_an_exact_shortest_arc_seed_is_levelled_rigidly` (-9.06 / -9.04 deg, corners rigid); mutation M3 red |
| Deterministic, serial == parallel, reuse == fresh | holds | **new** `check_s4c_reuse_and_threads_laid_again`: the six laid-again placements, 1 / 8 threads, twice in a row, 20 reused sizes = fresh (bake, stats, `SteadyInfo` with `arc_seed`); the old reuse test met no laid-again placement |
| Stored view, manifest keys, reuse key unchanged | holds | diff read: no key, format or manifest change; `SteadyInfo` gains two fields (not saved) |
| Legacy / Project / old files bit-identical | holds | identity sweep: legacy 305 / 305 = builder = check-S6, vs E0 the same 14 files; steady 305 / 305, vs E0 the same 39; `project_ball_end` equal; `wrap_tests.rs`, `wrap_stable_tests.rs` untouched |
| The Look with arc-laid layouts | holds under the laid view, **not** after a 45-degree orbit (open item 2) | `fix_s4_the_look_is_the_frames_up_under_the_same_view` (tolerance 0; corner position 20 is laid again and sampled; mutation M4 red); first frames table equal to the note |
| `a_steady_drag_after_an_orbit_keeps_the_picture` | holds | wte_app 791 / 0 / 28 |
| Knob test-only and inert | holds (nit) | `seed_turn_knob` is `#[cfg(test)]`; `SeedRule::{S4b, B}` and the (b) branch stay compiled in release but unreachable (`rule` is the constant `E`) |
| a. noisy field | holds | at most 0.14 deg left, covered 1.0000 at all nine points |
| b. drag table | holds | every row equal to the note (old / S4b / (b) / S4c), S4C (e) misses only the corner's "-0.8 hw: 1 positions without a value" (a recorded row) |
| c. noisy400 / high_poly_sphere | noisy400 holds, high_poly_sphere **does not** | `measure_fixer_s6_view_mechanism`: noisy400 covered >= 0.8623 at every turn; after -3.97 / -20.37 / -23.22 / -1.58 / +3.24 / -3.90 / -1.04 / +1.71 / -0.00; high_poly_sphere seams / flipped 0/15, 0/0, 0/0, 250/36, 54/3, 198/0, 31/9, 23/0, 59/72 (> 126 / 62; S4b's values, never clamps) |
| d. 17-model sweep | **does not** fully hold | all 34 model x Jump rows equal to the builder's run, metrics and composite hash; exit codes = E0's; noisy400 covered 1.000, shown 0.757, lost_cut 24.27 % (red as in E0 / S4b, other reason); out-of-band values as the note lists |
| e. `wrap_steady` | holds | ok, 9.7 s, all 14 shots pixel-identical to the builder's final run, every shot looked at (below); smoke ok |
| Perf caps | hold | serial on the idle machine, 19 / 19: overhead 0.973 x (worst -0.90 ms under), slowest 100.6 ms; ABeautifulGame Final (Jump off) 742 ms alone (1,210 ms while another measurement ran) |
| Cone tip (decision 3) | unchanged | `measure_check_s4_cone_tip_drag`: every number equal to S4b's rule (level_deg steps 15.00 / 14.83 / 23.06 / 7.19) |

## Findings

1. **Major, open for the main session (not fixed): acceptance not fully met by option (e).** Measured again, equal to
   the note: (i) the fixer of S4's first frame after a 45-degree orbit turns the picture 2.631 / 1.960 (rough field,
   limits 2.3 / 1.7) and 3.882 / 5.166 (faceted icosphere 8 : 1 strip, limits 3.7 / 3.0), where the first frame's
   carried layout clamps and the arc build is kept (the look predicts the carried clamp; the arc build levels fully to
   the re-based frame's up, which lies the clamp's excess away from the laid picture). The decision asks the fix_s4 tests
   to "stay green with their limits or better": they are green only because `S4C_OPEN` leaves these rows out. (ii) Round
   the cube corner position 21 is laid again (8.88 against 16.75 deg left) and loses the picture's -0.8 hw point. (iii)
   c.: high_poly_sphere outside the no-view range. (iv) d.: high_poly_sphere flips 3 / shown 0.9891, klein_bottle flips 3,
   Lantern flips 5, DamagedHelmet Jump-on seams 75 slightly outside the legacy band (all S4b's values, unchanged by S4c).
   A fix needs a design choice (predicting the switch at the press was tried twice by the builder and made other rows
   worse; an iterative first-frame correction or (b) are the alternatives); the check does not choose.
2. **Minor, fixed: the open rows had no bound.** `take_open` dropped any miss whose text starts with an `S4C_OPEN`
   prefix, so the rough-field or strip row at 45 degrees could have grown to any turn with the workspace green. Now
   `S4C_OPEN_CEILINGS` bounds them at the measured turn rounded up to 0.1 degree (2.7 / 2.0 and 3.9 / 5.2); beyond it the
   row fails again (the limits in `FIX_S4_LIMITS` and the red `s4c_open_items_for_the_main_session` unchanged). Checked:
   a ceiling lowered to 2.6 turns `fix_s4_first_frame_under_a_turned_camera_keeps_the_picture` red ("beyond its
   S4C_OPEN ceiling").
3. **Minor, fixed (test gap): reuse and threads of a layout laid again were never tested.**
   `check_s4c_reuse_and_threads_with_the_view` meets no clamped placement (the rough field's levelled positions are all
   kept carried). New `check_s4c_reuse_and_threads_laid_again`: passes (6 placements, 20 reused sizes).
4. **Minor, fixed (test gap): the hole offset in the shortest arc's frame was untested.** Mutation M5 (the arc build
   given the carried frame's offset) left all S4c tests green. New `check_s4c_a_layout_laid_again_keeps_the_hole_offset`
   (hole dome, case D, the carried frame turned by hand 30 degrees so that S4c lays it again): the build laid again equals
   the arc-from-the-start build at every corner (0.0 off); under M5 it is 3.2e-2 off and red.
5. **Minor, fixed (test gap): the residual was unchecked.** Mutation M6 (`after` = the mean angle before the turn) left
   every test green. Test builds now assert in `finish_turn` that the levelling's residual equals the mean angle measured
   again on the turned layout. The first run with 1e-6 radian tripped on a perf placement (0.003564 against 0.003408),
   see finding 6; the tolerance is 1e-3 radian (M6 differs by at least the turn, the levelling acts from 0.25 degree).
6. **Nit, recorded: the residual is `ViewLevel::angle(theta)` on the samples before the turn**, not a measurement of the
   turned layout; a sample lying on a triangle's edge can fall in the neighbour after the turn (1.6e-4 radian seen,
   up to about 0.15 degree possible with one sample of the 8-per-radius grid). Only a near-tie between the carried and
   the arc build could flip; the invariant of finding 5 uses 1e-3 radian and the whole suite passes it.
7. **Nit, recorded: cost of a layout laid again.** `measure_check_s4c_cost` (serial, idle, best of 3, test profile): the
   six laid-again placements 1.02-1.57 x S4b's rule (noisy field 90.0 / 62.0 and 71.8 / 45.7 ms), the clamped-and-kept
   corner position 1.04 x, the other 338 placements 1.001 x. No perf test places a clamped stamp (the caps measure none);
   the S3 cap (2.5 x) is not reached. The UI thread is not affected (parameterizations run on the worker; only the
   synchronous self-test mode builds on the UI thread).
8. **Recorded:** noisy400 at turns -6 / -4 still leaves the picture turned 20.4 / 23.2 degrees (the arc is worse there,
   or its spine closes); at the app's placement the arc build levels with the ramp and leaves +3.24 degrees.

## Mutations (production code broken on purpose, then restored)

One test build with a temporary switch (`WTE_MUT`, removed), nine tests run per mutation:

| Mutation | Red tests |
|---|---|
| M1: never lay again | `steady_view_keeps_a_picture_upright_on_a_noisy_field`, `steady_s4c_lays_...`, `check_s4c_reuse_and_threads_laid_again` |
| M2: keep the worse build | the three above and `steady_drag_across_a_cube_edge_and_corner` |
| M3: an exact arc seed not levelled | `steady_s4c_an_exact_shortest_arc_seed_is_levelled_rigidly` |
| M4: the look's calibration ignores the arc | `fix_s4_the_look_is_the_frames_up_under_the_same_view` |
| M5: the arc build gets the carried frame's hole offset | none, before this check; now `check_s4c_a_layout_laid_again_keeps_the_hole_offset` |
| M6: the residual is the mean angle before the turn | none, before this check; now every levelling along a view (the invariant) |
| ceiling 2.7 -> 2.6 | `fix_s4_first_frame_under_a_turned_camera_keeps_the_picture` |

## The wrap_steady shots (looked at, `target\wraplock\chk4c\wrap_steady\`)

Each equals the builder's final run pixel for pixel and shows what its `expect` says: the arrow upright on the faceted
ball at the start, the middle and the end (seen at a slant, sheared on the next facet); in Project mode at the end with
the depth box (tilted, as Project lays it); on the cube turned about 20 degrees and folded unbroken over the edge; round
the corner a clean notch, "4 % of the picture is lost"; the ring round the rod even and round on the tip, the side
(centred on the rod's foot) and beside (rod off centre, Rotation -105.0, D9); the legacy ring torn with its warnings;
the stroked sticker ring; "STEADY" upright in one line over the rod; the reopened ring. None of the scenario's stamps
clamps, so the shots do not show a layout laid again (the core tests do).

## Runs

- Workspace tests at 224f055: 2,069 passed / 1 failed (WA20, `cells 0.689751281166193..1.9861376786437033`) / 117
  ignored, as the note. After the check's changes (`test_workspace_final.txt`): **2,071 passed / 1 failed (WA20, the
  same value) / 118 ignored** (wte_app 791 / 0 / 28, wte_core lib 1,221 / 1 / 90: + the two new tests, + the ignored
  cost measurement); clippy `--workspace --all-targets` 0 warnings (`clippy_final.txt`).
- Clippy: the check's first run had one warning, in the check's own new code (a collapsible `if`), fixed; none
  elsewhere.
- Release build: OK; `target\release\wrapped_texture_editor.exe` replaced by the check's build of the final source
  (SHA-256 d1e35689..., the same size as the builder's 84ea48eb...; only panic line numbers moved by the test-only lines in
  `wrap_param.rs`). The sweeps and the first `wrap_steady` run used the check's first release build (the same production
  code, one line earlier); with the final exe `wrap_steady` and smoke are ok again, all 14 shots equal to the builder's.
- Measurements: `drag_table.txt`, `first_frames.txt`, `cone_tip.txt`, `mechanism.txt`, `perf2.txt`, `cost.txt`,
  `compare_*` (identity and 17-model sweeps against the builder, check-S6 and E0), `abg_idle\`.

## Open for the main session

Finding 1 (i)-(iv). The quarantine of (i) and (ii) in `S4C_OPEN` is kept as the builder made it (now bounded by
ceilings); the main session may prefer the two tests red instead.

## Fixer (2026-12-02)

Fixer of the S4c check, on 39dbb59. Binding inputs as above (`steady_s4c_decision.txt` the newest). Builds used
`CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`); the machine was idle (CPU about 6 % at the start). Raw
outputs: `target\wraplock\fix4c\`.

### Verdict: **fail** (unchanged; the open items need the main session's choice)

Every item the check left open was looked at again. None of them can be fixed inside the decision. The rule is (e) as
written ("keep the build whose residual ... is smaller, tie: the carry"), no limit may be loosened, and the stored
view, the manifest and the reuse key stay as they are. So the fixer did three things. It fixed the one nit the decision
does cover (the release-build trace). It measured the options the main session will choose between, completing the
"both tables" the decision's fallback asks for. And it corrected one fact in the check's finding 1 (ii).

### Fixed

1. **Finding 7 (nit), fixed: no release-build trace of the measuring rules.** `SeedRule` is now `#[cfg(test)]`, and
   so are option (b)'s branch and the S4b-rule switch in `wrap_param_from`. A release build lays turn 0 ahead for every
   carried frame and lays it again only where the view levelling clamps (option (e)), without naming a rule. Test
   builds run the same code as before, now under `cfg(test)`: the S4c tests, the drag table and the first-frame tests
   are unchanged and green. Release behaviour was checked against the check's runs:
   - `wrap_steady`: ok; all 14 shots are pixel-identical, and every `"data"` value is equal except
     `longest_frame_ms` / `frames`.
   - `smoke`: ok, pixel-identical.
   - Identity sweeps: **305 / 305 files equal** in the steady run and in the legacy run (`compare_baseline.py` PASS,
     25 / 25 ok each).
   - 17-model sweep: **34 / 34 rows with equal metrics and composite hashes**, and the same exit codes.

   The exe is 1,536 bytes smaller (the dead branches are gone). One release-only remnant stays: `Look::levelled`'s
   `out` argument, which release does not use (`let _ = out`). It is kept because test builds set `arc_out` from it
   before the calibration, and moving that would change option (b)'s measured look. It is a value, not a knob.
   ARCHITECTURE 6.5a (S4c paragraph) records this.

### Measurements for the main session (no production change)

2. **Option (b) through the app, acceptance d. and e. (the "both tables" of the fallback).** Build-S4c measured (b) on
   a., b., c. and the first frames, but not on the app sweep. A release exe with the rule switched to (b) was built
   for this (`target\wraplock\bin\wte_s4c_optb.exe`, SHA-256 4995a71f...). The switch was never committed: the
   source was restored by `git checkout` before any other edit. Results, with check-S6's turn band as the noise:

   | model | metric | legacy band (-6 .. 6) | S4c = (e) (app) | (b) (app) | (b) inside? |
   |---|---|---|---|---|---|
   | Lantern | exit / lost_cut | (E0: 0 / 12.11 %) | 0 / 9.67 % | **2 (red): lost_cut 22.92 % > 15 %** | **no, a new red model** |
   | | seams / flipped / shown / covered | 22-30 / 0-3 / 0.687-0.741 / 0.770-0.967 | 27 / 5 / 0.6868 / 0.8418 | 23 / 0 / 0.7132 / 0.8819 | yes |
   | high_poly_sphere | seams / flipped | 0-29 / 0-1 | 54 / 3 | 4 / 2 | seams yes, flipped **no** (1 over) |
   | | shown / covered / lost_cut | 0.990-1.000 / 0.993-1.000 / 0-0.62 % | 0.9891 / 0.9913 / 0.22 % | 0.9877 / 0.9894 / 0.11 % | shown **no**, covered **no**, lost_cut yes |
   | klein_bottle | flipped | 0-2 | 3 | 0 | yes |
   | DamagedHelmet (Jump on) | seams / lost_cut / shown | 34-69 / 0.8-2.6 % / 0.871-0.985 | 75 / 2.02 % / 0.9736 | 72 / 2.91 % / 0.9665 | seams **no**, lost_cut **no** |
   | noisy400 | all | | (e)'s | equal to (e), same hash | as (e) |

   Avocado, WaterBottle and mobius differ from (e) only slightly (ink about 1 %, or only the hash). Every other model
   is equal to (e). Comparison files: `compare_sweep17_optb_vs_e.txt` and `compare_sweep17_optb_vs_e0.txt`.

   `wrap_steady` under (b): ok. The ball's start and middle, the cube edge and the legacy ring are pixel-equal to (e).
   At the ball's end the shortest-arc seed comes out exact ("Wrapped over 16 triangles", no stretch line), where (e)
   relaxes it ("stretched up to 26 %"); the arrow is upright in both. The rings (tip, side, beside, sticker) and the
   text differ by a few thousand pixels, and the rings are round in both (ring side compared side by side).

   **So (b) also fails d., and by more than (e): Lantern turns red.** (b) also misses b. (two bold limits) and four
   first-frame rows. (b) is not an alternative to (e), and the builder's choice of (e) stands.

3. **Finding 1 (i): what an iterative first-frame correction would reach.** A new ignored measurement,
   `measure_fix4c_first_frame_correction` (`first_frame_correction.txt`), takes every row of `FIX_S4_LIMITS` and every
   orbit, at every fourth press. It starts from the re-based lock as built (S4c). It then corrects the lock by a trial
   build: the first frame is laid, the picture's mean up turn on the new screen is measured as the test measures it,
   the lock is turned back by that amount on the screen, and the first frame is laid again (once, then twice). The
   table gives the largest turn over the four orbits, centre / mean up, in degrees:

   | fixture | limits | S4c re-based | corrected once | corrected twice |
   |---|---|---|---|---|
   | faceted uv_sphere(8, 6) | 4.3 / 6.7 | 3.66 / 5.80 | 3.38 / 2.49 | 4.07 / 3.12 |
   | faceted icosphere | 4.0 / 3.8 | 3.43 / 3.23 | 3.09 / 2.91 | 3.11 / 2.93 |
   | control uv_sphere(64, 32) | 0.9 / 1.1 | 0.77 / 0.93 | 0.27 / 0.43 | 0.20 / 0.24 |
   | rough_field(24, 0.35, 7) | 2.3 / 1.7 | **2.63 / 1.96** | 2.16 / 1.16 | 2.20 / 1.14 |
   | seam_cube(1.5) across an edge | 0.1 / 0.1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
   | rough field, 8 : 1 strip | 5.7 / 3.8 | 4.87 / 3.30 | 3.95 / 3.01 | 4.53 / 2.99 |
   | faceted icosphere, 8 : 1 strip | 3.7 / 3.0 | **3.88 / 5.17** | 2.78 / 2.05 | 2.47 / 1.74 |

   - **One correction brings every row, at every orbit, within `FIX_S4_LIMITS`.**
   - A second correction gains little. It is worse at a few presses, because it oscillates where a seed switches
     between exact and relaxed, or between the carried and the arc build.
   - The centre can grow a little, because the correction aims at the mean up. For example, the rough field at 20
     degrees goes from 1.92 to 2.16, against a limit of 2.3.

   The cost is one more parameterization at a press, and only after an orbit. Under the laid view the look is exact
   (`fix_s4_the_look_is_the_frames_up_under_the_same_view`, tolerance 0), so nothing needs correcting there. **Not
   built.** It changes the press, since the first frame waits for a trial build or is replaced after one. That is a
   design choice for the main session, and the perf caps do not measure a press.

4. **Finding 1 (ii) corrected: the cube-corner layout that loses its -0.8 hw point is position 26, not 21.** This was
   measured with the same placements as the drag table (`first_frame_correction.txt`, the second table):

   | corner position | S4c build | -0.8 / +0.8 hw | covered / lost_cut | the carry (S4b's rule) | -0.8 / +0.8 hw | covered / lost_cut |
   |---|---|---|---|---|---|---|
   | 19 | arc, level +5.61 | -28.06 / 31.94 | 0.9285 / 7.23 % | clamped -14.83 | -27.92 / 32.08 | 1.0000 / 0 |
   | 20 | arc, level +2.09 | -30.09 / 29.90 | 0.9267 / 7.41 % | clamped -14.83 | -27.92 / 32.08 | 1.0000 / 0 |
   | 21 | arc, clamped -14.83 | -32.26 / 27.74 | 1.0000 / 0 | clamped -14.83 | -27.92 / 32.08 | 1.0000 / 0 |
   | 26 | arc, level +12.42 | **none** / 6.67 | 0.7652 / 1.15 % | clamped +14.83 | -3.03 / -63.03 | 0.8027 / 1.34 % |
   | 27 | the carry, clamped +14.83 (kept) | -3.03 / -63.03 | 0.8284 / 1.20 % | the same | | |

   Round the corner, three of the four layouts laid again cover less of the picture than the carry they replace:
   positions 19 and 20 lose about 7 %, and position 26 loses its -0.8 hw point. The levelling's window (0.5 x the
   smaller reach) does not see this, so the residual rule cannot either.

   A guard such as "keep the arc build only where it covers at least as much as the carry" would keep the carry at
   19, 20 and 26 and lay 21 again. At noisy400's app placement the arc build covers 1.000 against the carry's 0.778,
   so noisy400 would still be laid again. The noisy field's nine points were not measured under such a guard. The
   guard changes the decided rule, so it is not built.

5. **(iii) and (iv), acceptance c. and d.: unchanged, S4b's values.** (b) holds c. for high_poly_sphere (build-S4c),
   but it fails d. (item 2) and b. The decision's fallback ("choose the one that holds b. and a.") therefore picks
   (e). The unresolved item about noisy400 at turns -6 and -4 (20.4 / 23.2 degrees left) is a value c. asks to report,
   not a miss.

### Open for the main session (the same items, now with numbers for the choices)

- **(i)** The first frame after a 45-degree orbit turns the picture 2.63 / 1.96 on the rough field and 3.88 / 5.17 on
  the icosphere strip (quarantined in `S4C_OPEN`, with ceilings). Two ways out:
  - one trial build at the press (item 3), which is a design change;
  - accepting the two rows as known limits.
- **(ii)** Cube corner position 26 loses its -0.8 hw point (a recorded row, quarantined). A coverage guard on the arc
  build would avoid it (item 4), but that changes the decided rule.
- **(iii)** c.: high_poly_sphere seams / flips up to 250 / 72 over the turns -8 .. 8.
- **(iv)** d.: high_poly_sphere flips 3 / shown 0.9891, klein_bottle flips 3, Lantern flips 5, DamagedHelmet Jump-on
  seams 75. All of these are S4b's values. (b), the only measured alternative, makes d. worse (Lantern red).

### Runs

- **Workspace tests**, final source (`test_workspace_final.txt`): **2,071 passed / 1 failed (WA20,
  `cells 0.689751281166193..1.9861376786437033`, the known value) / 119 ignored**. That is wte_app 791 / 0 / 28 and
  wte_core lib 1,221 / 1 / 91; the one more ignored test is the new measurement. Brush tips 15, end_to_end 9,
  objects 8 and project_roundtrip 27 all pass.
- **Clippy** `--workspace --all-targets`: **0 warnings** (`clippy.txt`).
- **Release build**: OK (`build_release.txt`), SHA-256 `146c69d882c9506e991fdf68d679680ae19426871899ff470efc3e2bad3f422a`,
  copied to `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_fix4c.exe`. The scenarios and
  sweeps run with it are listed in item 1 (`verify.log`, `compare_*`).
- **Audits**: no `Cargo.toml` / `Cargo.lock` change; the format, the manifest keys and the reuse key are unchanged;
  `wrap_tests.rs` and `wrap_stable_tests.rs` are untouched; every edited file keeps LF.
