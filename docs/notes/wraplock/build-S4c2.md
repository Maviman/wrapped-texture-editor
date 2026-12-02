# Build note: package S4c2 (the coverage guard on option (e); the main session's decision on check-S4c)

Branch `stickers` (worktree `_stk`), on 9594a3f (the fixer of the S4c check). Binding inputs: `steady_s4c2_decision.txt`
(the newest; copied into DESIGN.md section 8), `steady_s4c_decision.txt`, `steady_s3_decision.txt`, `steady_common.txt`,
DESIGN.md section 8 (S4b adopted, S5 not built), build-S4b.md's final table (`s4b_rows`), build-S4c.md, check-S4c.md
(with its "Fixer"). Builds used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`). Raw outputs:
`target\wraplock\s4c2\`. The machine was idle except where a line says "under load".

## Status: **done**

1. **The coverage guard is built** (decision item 1): where the carried layout's view levelling clamps and the shortest
   arc's build leaves the mean up along the view strictly nearer the lock's, that build replaces the carried one only
   when it also covers the picture's footprint at least as much (`arc >= carry`, exact comparison of the f32 shares;
   a tie keeps the arc's). Otherwise the carried build (S4b's) stays.
2. **Expected outcome met**: round the cube corner the carry is kept at E0's positions **19, 20 and 26** (no lost far
   point, no 7 % loss); position 21 is laid again (both builds cover the footprint fully); the noisy field's two clamped
   points and noisy400 at the app's placement keep the shortest arc's build (covered 1.00).
3. **The quarantine is gone** (decision item 4): `S4C_OPEN`, `S4C_OPEN_CEILINGS`, `take_open` and the ignored
   `s4c_open_items_for_the_main_session` are removed; every test asserts what it prints. The cube corner's far point is
   fixed by the guard (its rows assert their normal checks again). The two first-frame rows after a 45-degree orbit are
   not changed by the guard and are **recorded limits** (decision item 2): `FIX_S4_RECORDED`.
4. No limit was loosened. Two readings of the decision text are explained below (deviations 1 and 2): the guard
   measures the bucketed footprint, not the picture's own rectangle (reuse == fresh), and compares the shares as f32
   (two full covers must compare equal).

## What was built

| File | What |
|---|---|
| `wte_core/src/wrap_param.rs` | `BuildCtx::covered` (the footprint's covered share of a turn's stored triangles: the clipped areas over the bucketed footprint, clamped to 0 ..= 1, as an f32); in `wrap_param_from` the clamped branch of option (e) keeps the shortest arc's build only when `nearer && covers`; test builds: `SeedRule::EUnguarded` (option (e) as built in 224f055), `seed_turn_knob::Guard` / `record_guard` / `take_guard` (the last comparison on the thread: both residuals, both shares, guarded, kept), `testkit::footprint_covered` (the same share from a parameterization's stored f32 corners); `SteadyInfo::arc_seed`'s doc |
| `wte_core/src/wrap_steady_tests.rs` | the quarantine removed; `FIX_S4_RECORDED`; `s4c_builds` returns `S4cSet` (five builds: production, S4b's rule, (b), the shortest arc always, (e) without the guard; and the guard's record); `s4c_class` checks the guard (new class `ClampedCovered`); `s4c_corner_placements`; new `steady_s4c2_the_coverage_guard_keeps_the_build_that_covers_more`, ignored `measure_s4c2_guard_measure`; `S4bPath::OptionE` (and `OptionB` removed: no measurement used it any more); `with_s4b_rule` removed (its one caller takes `with_rule`); the measurements print S4b / (e) / (e) + guard |
| `ARCHITECTURE.md` | 1.6e (the S4c2 bullet; S4c's open items marked resolved), 2.1 (the test file's row), 5 (`SteadyInfo`), 6.5a "S4b" (a) (the guard's measure) and (c) (the first frame's known limit), 9.1 (the tests) |
| `HANDOFF.md` | 5.5 (S4c2), section 8 item 8 |
| `docs/notes/wraplock/DESIGN.md` | section 8: the decision text copied as given, and the outcome |

**The rule in `wrap_param_from`** (production; release builds have no knob): turn 0 of a single open turn with a
carried frame is finished ahead of the loop (S4c). If its view levelling clamped, turn 0 is laid again with the
shortest arc's frame (relaxed, levelled along the view; an exact arc seed by the rigid turn), then

```text
nearer = residual(arc) < residual(carry)                         (S4c, unchanged)
covers = covered(arc) >= covered(carry)                          (S4c2; f32 shares of the footprint)
keep the arc's build  iff  nearer && covers                      (else the carried build, S4b's)
```

`covered` is evaluated only when `nearer` holds in release (two passes of `clipped_area` over the stored triangles of
a clamped build; nothing for any other build). Determinism: a function of the two builds (f64 sums in stored order,
serial); `check_s4c_reuse_and_threads_laid_again` now also takes the clamped corner placements the guard keeps.

## Deviations and readings

1. **The guard measures the footprint, not the picture's own rectangle.** The decision asks for "the same `covered`
   measure the tests and sweeps use, or the build's own equivalent that is available at that point". The picture's
   half extents are available in `BuildCtx`, but `WrapStats::covered` is measured over them, and they change within a
   reach bucket (up to 1.25 x); a parameterization is reused for every size of its bucket and must equal a fresh build
   (4.4; the decision's own "reuse == fresh"). A guard over the picture's rectangle could decide differently for two
   sizes of one bucket. So the guard measures the same quantity (the clipped areas summed, clamped to 0 ..= 1) over the
   bucketed footprint (the reach with the picture's border, the rectangle `seed_is_exact` already uses).
   - Measured (`measure_s4c2_guard_measure`, its table in `guard_f32.txt`): on the cube corner and the
     noisy field the picture's `covered` gives the same choice as the footprint at every size of the bucket (x 0.85 ..
     1.05): 19 carry (1.0000 / 0.9285 at the placement's size; footprint 1.000000 / 0.921776), 20 carry (1.0000 /
     0.9267; 1.000000 / 0.920088), 21 arc (1.0000 / 1.0000; a tie), 26 carry (0.8027 / 0.7652; 0.798829 / 0.762643),
     the noisy field's (0, -4) and (4, -4) arc (1.0000 / 1.0000).
   - **Where they differ** (`mechanism_noisy400_guard.txt`): noisy400 turned by -8 and +8 degrees (turn-band placements,
     not the app's). The footprint is covered fully by both builds (1.0000 / 1.0000: the clamped sum of areas, which
     also counts folded triangles twice, fills it), so the arc is kept: 3.97 / 0.00 degrees left on the screen, the
     picture's `covered` 0.9707 / 0.9647. A guard over the picture's rectangle would have kept the carry there
     (`covered` 1.0000) and with it S4b's 33.54 / 17.92 degrees on the screen. Acceptance c. holds either way.
2. **The shares are compared as f32.** With f64 shares an "exact comparison" read rounding noise as coverage: two
   full covers sum to 1 - 1.1e-16 and 1 (cube corner position 21) or 1 and 1 + 6.7e-16 (the noisy field's (4, -4), then
   clamped). The first f64 build kept the carry at position 21 and, by the same noise, at the presses of the rough
   field's first frame after a 45-degree orbit (1.499 / 1.091 instead of 2.631 / 1.960). The share is now rounded to an
   f32, the type of `WrapStats::covered`: two full covers are equal, a tie keeps the arc as the decision says, and any
   real difference above about 6e-8 of the footprint still counts. Measured with it: 21 laid again (as the fixer of
   S4c predicted for this guard), the rough field's 45-degree row 2.631 / 1.960 (S4c's value; now a recorded limit).
3. **Position 27** (clamped, the shortest arc's build leaves more: 11.19 against 3.47 degrees) is kept by option (e)
   already; the guard's record there: footprint 0.8224 / 0.5361.

## Acceptance (steady_s4c_decision.txt a.-e., printed S4b / (e) / (e) + guard)

### a. The noisy field (`steady_view_keeps_a_picture_upright_on_a_noisy_field`, limit 2.0 degrees, covered >= 0.95)

| point | S4c2 = (e) + guard: before / turn / after | covered | (e) | S4b's rule: after | no view: after |
|---|---|---|---|---|---|
| (-4, -4) | +10.43 / +11.33 / -0.00 | 1.0000 | the same | -0.00 | -0.00 |
| (0, -4) | -11.23 / -10.96 / +0.00 (arc) | 1.0000 | the same | **+7.16** (clamped) | +0.00 |
| (4, -4) | -9.08 / -9.69 / +0.00 (arc) | 1.0000 | the same | **-4.36** (clamped) | +0.00 |
| (-4, 0) | -1.09 / -1.18 / -0.14 | 1.0000 | the same | -0.14 | +0.00 |
| (0, 0) | -1.39 / -1.17 / +0.00 | 1.0000 | the same | +0.00 | +0.00 |
| (4, 0) | +3.11 / +3.44 / +0.00 | 1.0000 | the same | +0.00 | +0.00 |
| (-4, 4) | +8.08 / +9.56 / +0.00 | 1.0000 | the same | +0.00 | +0.00 |
| (0, 4) | -3.47 / -3.05 / +0.00 | 1.0000 | the same | +0.00 | +1.15 |
| (4, 4) | -1.84 / -2.00 / +0.00 | 1.0000 | the same | +0.00 | +0.00 |

**Holds: at most 0.14 degree left, covered 1.0000 at all nine points** (the guard's record at the two clamped points:
footprint 1.000000 / 1.000000, a tie: the arc).

### b. S4b's frozen drag table (`measure_s4c_drag_table`, `measure_s4c_drag_table.txt`)

Every row of the faceted ball, the faceted icosphere, the control, the rough field and the cube edge is **equal on
S4b, (e) and S4c2** (no clamped position there): the bold limits hold with S4b's values (faceted ball mean up step /
drift 5.49 / 7.62, limits 6.4 / 8.8; icosphere centre 5.56 / 3.86 and mean up drift 6.24; control centre drift 2.66,
mean up 0.51 / 0.63; rough field centre step 4.79, mean up 1.97 / 2.71; cube edge 0.00 / 0.00 and 0.38 / 0.20). Round the
corner (old / S4b / (e) / S4c2, step / drift, degrees):

| metric | check | old | S4b | (e) | **S4c2** |
|---|---|---|---|---|---|
| centre | NoRegression | 91.18 / 49.11 | 35.73 / 20.59 | 21.83 / 20.59 | **35.73 / 20.59** |
| mean up | NoRegression | 74.89 / 46.11 | 21.05 / 26.84 | 14.35 / 22.03 | **14.35 / 24.30** |
| -0.8 hw | Recorded (no position may lack a value) | 10.89 / 10.89 | 42.44 / 26.36 | 42.44 / 26.36 (**1 missing**) | **42.44 / 26.36, none missing** |
| +0.8 hw | NoRegression | 120.00 / 60.00 | 77.56 / 60.00 | 69.69 / 60.00 | **77.56 / 60.00** |
| relaxed / laid again / levelled (max) | | 38 | 37 / 0 / 20 (14.83) | 37 / 4 / 20 (14.83) | 37 / 1 / 20 (14.83) |
| mean x (recorded) | | 76.78 / 52.15 | 7.64 / 45.07 | 12.23 / 45.07 | 7.26 / 45.07 |

The coarse vertex rows are equal on all three (icosphere 8.57 / 8.57, faceted icosphere 8.56 / 8.57, smooth 8 x 6 ball
9.20 / 8.65, faceted 8 x 6 ball 11.82 / 11.64 recorded). **Misses: S4b none, (e) the corner's "-0.8 hw: 1 positions
without a value", S4c2 none.** `steady_drag_across_a_cube_edge_and_corner` and `steady_drag_is_smooth_on_a_faceted_ball`
assert every row.

Where the rule acts (`measure_s4c_seed_classes`, 345 placements: the noisy field and every position of E0's seven
drags): CarriedExact 94, CarriedLevelled 244, ArcRelaxed 3 (noisy field (0, -4), (4, -4), corner 21), **ClampedCovered 3
(corner 19, 20, 26)**, ClampedKept 1 (corner 27), ArcExact 0; no placement fails `s4c_class` (the guard's record matches
the builds: residuals within 1e-6 radian, the footprint's shares recomputed from the stored f32 corners within 1e-5).

### The first frame after an orbit (decision item 2; `measure_s4c_first_frames.txt`)

S4c2 equals (e) on every row and orbit (the guard does not act: at those first frames both builds cover the footprint
alike). The two rows S4c quarantined are recorded limits now (value under the final rule x 1.15, rounded up to 0.1):

| row, orbit 45 | S4b | (b) | (e) | **S4c2** | row's limits | **recorded limits** |
|---|---|---|---|---|---|---|
| rough_field(24, 0.35, 7) | 1.499 / 1.182 | 1.928 / 1.022 | 2.631 / 1.960 | **2.631 / 1.960** | 2.3 / 1.7 | **3.1 / 2.3** |
| faceted icosphere, 8 : 1 strip | 3.180 / 2.602 | 3.839 / 5.017 | 3.882 / 5.166 | **3.882 / 5.166** | 3.7 / 3.0 | **4.5 / 6.0** |

Every other orbit of every row keeps its limit and passes (largest: faceted ball 3.662 / 5.797 at 45 against 4.3 /
6.7, icosphere 3.430 / 3.232 against 4.0 / 3.8, control 0.772 / 0.927 against 0.9 / 1.1, rough-field strip 4.873 / 3.301
at 20 against 5.7 / 3.8). The "frame's-up lock at least 1.5 x" checks are against the rows' own limits, unchanged.

### c. noisy400 and high_poly_sphere over the turns -8 .. 8 (`mechanism.txt`, `mechanism_noisy400_guard.txt`)

noisy400 (after the levelling along the view, degrees; covered; seams / flipped). **S4c2 equals (e) at every turn**:

| turn | -8 | -6 | -4 | -2 | 0 (app) | 2 | 4 | 6 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| S4b: after / covered | -33.54 / 1.0000 | -20.37 / 1.0000 | -23.22 / 1.0000 | -13.02 / 0.9900 | -20.69 / **0.7786** | -10.99 / **0.8118** | -11.91 / 1.0000 | -6.11 / **0.7566** | -17.92 / 1.0000 |
| (e): after / covered | -3.97 / 0.9707 | -20.37 / 1.0000 | -23.22 / 1.0000 | -1.58 / 1.0000 | +3.24 / 1.0000 | -3.90 / 0.9782 | -1.04 / 1.0000 | +1.71 / 0.8623 | -0.00 / 0.9647 |
| **S4c2: after / covered** | **-3.97 / 0.9707** | **-20.37 / 1.0000** | **-23.22 / 1.0000** | **-1.58 / 1.0000** | **+3.24 / 1.0000** | **-3.90 / 0.9782** | **-1.04 / 1.0000** | **+1.71 / 0.8623** | **-0.00 / 0.9647** |
| S4c2 built | arc | carry ((e): the arc leaves 38.44) | carry (the arc's spine closes) | arc | arc | arc | arc | arc | arc |
| guard: footprint carry / arc | 1.0000 / 1.0000 | 1.0000 / 0.9079 | - | 1.0000 / 1.0000 | 0.8367 / 1.0000 | 0.8579 / 1.0000 | 1.0000 / 1.0000 | 0.7969 / 0.9182 | 1.0000 / 1.0000 |
| S4c2: seams / flipped | 2836 / 2 | 3131 / 3 | 3417 / 2 | 3407 / 0 | 3224 / 2 | 2898 / 2 | 3399 / 2 | 2831 / 7 | 2837 / 4 |

**noisy400: covered >= 0.8623 at every turn (>= 0.849: holds).** Turns -6 / -4 leave 20.37 / 23.22 degrees: a known
limit of a +-0.5 noise field (decision item 3).

high_poly_sphere: its levelling never clamps, so **S4b = (e) = S4c2 at every turn**: seams / flipped 0 / 15, 0 / 0,
0 / 0, 250 / 36, 54 / 3, 198 / 0, 31 / 9, 23 / 0, 59 / 72 (no view: up to 126 / 62); the angle after the levelling within
0.08 degree. **A known limit of converged relaxation on spiky surfaces (decision item 3).**

### d. The 17-model sweep with Steady wrap on (`sweep17_steady`, `compare_sweep17_vs_s4c.txt`)

`sh tools/objtabs/sweep.sh target/wraplock/bin/wte_s4c2.exe target/wraplock/s4c2/sweep17_steady
tools/wraplock/jobs_sweep17.txt`, compared with `<scratchpad>\s6_sweep17.py` against the S4c fixer's steady run
(`target\wraplock\fix4c\sweep17_steady`, = (e), = check-S4c's): **34 / 34 rows (17 models x Jump off / on) with every
metric and the composite hash equal**; exit codes equal (red: nonmanifold, noisy400, tiles300, as in E0). So the table
of build-S4c.md section d. stands: noisy400 inside the legacy turn band (covered 1.000, shown 0.757, lost_cut 24.3 %);
outside it by a little, all S4b's values and **known limits (decision item 3)**: high_poly_sphere seams 54 / flipped 3 /
shown 0.9891, klein_bottle flipped 3, Lantern flipped 5, DamagedHelmet (Jump on) seams 75.

ABeautifulGame (Jump off) Final applied after **738 / 744 ms** on the idle machine (two runs, `abg_idle1`, `abg_idle2`;
param 159.7 / 162.5 ms; the 1.0 s line holds); 1,051 ms in the sweep itself **under load** (the measurements ran at the
same time).

### e. The scenarios and S3's limits

- `wrap_steady` (`target\wraplock\s4c2\wrap_steady\`): **ok**; all 14 shots pixel for pixel equal to the S4c fixer's run
  (`pixcmp.py`), `longest_frame_ms` 13.6. Looked at every shot: the arrow upright on the faceted ball at the start,
  middle and end (sheared on the next facet, "stretched up to 26 %"), Project at the end with its depth box, the cube
  edge (turned about 20 degrees, folded unbroken) and corner (the notch, "4 % of the picture is lost"), the ring round
  the rod on the tip, the side and beside (round; "Pressed over 1 small raised part"; Rotation -105.0 beside), the legacy
  torn ring with its warnings, the stroked sticker ring, "STEADY" over the dome, the reopened ring, the last view. None
  of the scenario's stamps clamps, so the guard does not act there.
- `smoke`: ok, pixel-identical to the fixer's run.
- S3's ring and antenna limits (`steady_ring_is_round_over_an_antenna`, `steady_dome_alone_ring_is_round`,
  `steady_dome_layout_equals_the_dome_alone`, `steady_hole_under_the_centre`: centre <= 0.04 hw, ...): pass unchanged
  in the workspace run.

### Decision item 3 of S4c (the cone tip; `measure_check_s4_cone_tip_drag.txt`)

S4b's rule, (e) and S4c2 equal in every number (no cone-tip position is laid again): along the axis 0.4 x 0.4 centre
10.17 / 12.09, mean up 42.52 / 45.29, `level_deg` -15.00 .. 15.00; 0.4 x 0.2 10.76 / 12.50, 35.95 / 62.04; 30 degrees
off the axis 18.17 / 38.16, 45.63 / 64.73 (`level_deg` -15.00 .. 8.06) and 31.31 / 49.45, 47.60 / 67.86. The guard does
not change the known limit.

## The identity sweep (plan S6 (b))

- **Legacy run** (`WTE_WRAP_LAYOUT=centre`, `identity_legacy`): 25 / 25 ok; **305 / 305 files equal to the S4c fixer's
  legacy run** (`compare_legacy_vs_s4c.txt`); against the E0 baseline the same 14 files differ as in every package
  (file list equal to build-S4c's, `compare_legacy_vs_e0.txt`): legacy == E0 as before.
- **Steady run** (`identity_steady`): 25 / 25 ok; **305 / 305 equal to the S4c fixer's steady run** (= check-S4c's,
  `compare_steady_vs_s4c.txt`); against E0 the same 39 files as S6 reviewed. No file differs from the reviewed steady
  reference, so no contact sheet was needed.

## Perf

`perf_` tests serially on the idle machine (the test exe of this package, `--ignored --test-threads=1`, CPU 12 % at
the start): **19 passed** (`perf.txt`), `perf_steady_overhead_within_the_cap` and
`perf_steady_parameterizations_within_200_ms` included. The guard adds two `clipped_area` passes only to a clamped build
(none of the perf placements clamps).

## Tests added or changed

| Test | What | Result |
|---|---|---|
| `steady_s4c2_the_coverage_guard_keeps_the_build_that_covers_more` (new) | corner 19, 20, 26: `ClampedCovered`, the kept build covers the picture at least as much as (e)'s, both far points on the surface; corner 21 and the noisy field's (0, -4) / (4, -4): laid again, covered 1.00 (the noisy field levelled within 0.01 degree) | passes |
| `steady_s4c_lays_a_clamped_carried_layout_again_by_the_shortest_arc` | the guard in `s4c_class`, (e) without the guard checked alongside, the guard's record against the builds; corner 19, 20, 26 added; `ClampedCovered` must occur | passes (124 placements: CarriedExact 31, CarriedLevelled 86, ArcRelaxed 3, ClampedCovered 3, ClampedKept 1) |
| `check_s4c_reuse_and_threads_laid_again` | also the clamped corner placements the guard keeps (19, 20, 21, 26, 27); reused and fresh take the same build | passes (7 placements, 24 sizes reused) |
| `steady_drag_across_a_cube_edge_and_corner` | no rows left out | passes |
| `fix_s4_first_frame_under_a_turned_camera_keeps_the_picture` | no rows left out; `FIX_S4_RECORDED` for the two 45-degree rows (a recorded limit that names no row fails) | passes |
| `steady_s4c_an_exact_shortest_arc_seed_is_levelled_rigidly`, `check_s4c_a_layout_laid_again_keeps_the_hole_offset` | five builds | pass |
| `s4c_open_items_for_the_main_session` | removed | - |
| ignored `measure_s4c2_guard_measure` (new); `measure_s4c_drag_table`, `measure_s4c_seed_classes`, `measure_s4c_first_frames`, `measure_fixer_s6_view_mechanism` (prints the guard's record), `measure_check_s4_cone_tip_drag`, `measure_fix4c_first_frame_correction` | S4b / (e) / (e) + guard | - |

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, `test_workspace.txt`): **2,072 passed / 1
  failed (WA20, `cells 0.689751281166193..1.9861376786437033`, the known value) / 119 ignored**: wte_app 791 / 0 / 28,
  wte_core lib 1,222 / 1 / 91, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27. Against the S4c fixer's
  2,071 / 1 / 119: + 1 passing (the guard's test), the ignored open-items test removed and the ignored
  `measure_s4c2_guard_measure` added. (After the run only a type alias in the guard's test changed, for clippy; that
  test passes again.)
- **Perf** (serial, idle): 19 / 19 (section Perf). ABeautifulGame Final 738 / 744 ms (idle).
- **Clippy** `--workspace --all-targets`: **0 warnings** (`clippy.txt`; the first run had one `type_complexity` warning in
  the new test, fixed with the alias `GuardCase`).
- **Release build** OK (`build_release.txt`, `build_release_final.txt`: the final source rebuilds to the same exe),
  SHA-256 `7918c6dc1d7acd2d0cef684efb46501ecfbbf7465cc5270fc3057330672f7994`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s4c2.exe`; every scenario and sweep of
  this note ran with it.
- **Audits**: no `Cargo.toml` / `Cargo.lock` change; the format, the manifest keys and the reuse key unchanged (no new
  `SteadyInfo` field either); `wrap_tests.rs` / `wrap_stable_tests.rs` untouched; the Project path untouched; release
  builds carry no knob (`SeedRule`, `Guard` and the record are `#[cfg(test)]`); every edited file LF; the new note LF.

## Known limits (for the gate and the user; decision items 2 and 3)

1. The first frame of a drag after a 45-degree orbit turns the picture 2.63 / 1.96 degrees (rough field) and 3.88 /
   5.17 (the 8 : 1 strip on the faceted icosphere), centre / mean up, where its carried layout clamps and the shortest
   arc's build is kept (recorded limits 3.1 / 2.3 and 4.5 / 6.0). A trial build at the press would bring them within
   the rows' limits (check-S4c "Fixer" item 3) and is not built.
2. high_poly_sphere: seams / flips up to 250 / 72 over the turns -8 .. 8 (the app's placement 54 / 3) with the view,
   no view up to 126 / 62: converged relaxation on spikes (the user chose full smoothing).
3. The 17-model sweep's small misses of the legacy turn band: high_poly_sphere flipped 3 / shown 0.9891, klein_bottle
   flipped 3, Lantern flipped 5, DamagedHelmet (Jump on) seams 75 (all S4b's values).
4. noisy400 at turns -6 / -4: 20.4 / 23.2 degrees left on the screen (a +-0.5 noise field).
5. The cone tip's levelling jumps (check-S4 finding 2), unchanged.

## Open for the main session

- Deviation 1's consequence on noisy400 at turns -8 / +8: the footprint guard keeps the shortest arc's build where the
  picture's own `covered` is a little lower for it (0.9707 / 0.9647 against 1.0000) and the screen turn much smaller
  (3.97 / 0.00 against 33.54 / 17.92). A guard over the picture's rectangle cannot keep reuse == fresh.
