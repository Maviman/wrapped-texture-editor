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
