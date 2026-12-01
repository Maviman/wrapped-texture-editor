# Build note: package S3 (STEADY_WRAP_PLAN 5 S3: islands pressed onto the base)

Branch `stickers` (worktree `_stk`), on ef2d378 (S2, checked). Binding inputs: the plan's S3 section, `e0.md` section 5,
and the main session's decisions of 2026-11-30 / 2026-12-01 (the user chose **full smoothing**; the anchor off the
island; the owner-test exemption; the hole case; the same-mesh dome-alone reference), now recorded in `DESIGN.md`
section 8 and in the plan's S3 section. Builds and tests used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`,
the S1 / S2 cache; disk G: is loaded by the user's own jobs); the release exe was copied to
`target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s3.exe`.

## Status

**Done.** Everything S3 lists is built with its tests; every limit of the decisions file and of the plan's S3 table is
met, each "old path must fail" row is shown, `steady_hole_under_the_centre` passes un-ignored with the main session's
limits. Four deviations from the plan's algorithm text were needed to meet the limits (Deviations 1-4); they keep the
user's decisions. Two limits of S2's base fit that S3 cannot lift are listed under Open issues.

## What was built

| File | What |
|---|---|
| `wte_core/src/wrap_base.rs` | S3: `EMBED_TOL`, `EMBED_SWEEPS`; `ProjPart`, `projected_parts` (3.5 item 8, Jump small gaps only); `Pressing`, `press`, `embed` (3.5 items 4-5: a welded island re-embedded through `Patch.pos`, uniform harmonic weights, fold test); `project_part` (3.5 item 8: the least-squares affine map from fit-frame (x, y) to the laid base); `nearest_anchor` takes the pressed triangles to skip; `part_vertices` (the walk of `part_inside_capsule` with its vertices); `Analysis::projected`, `Analysis::refused` (a refused component that is a projected part is not refused); `Features::refused_comps` (replaces the count); the base fit's Tukey rounds start from the weighted median height (Deviation 3) |
| `wte_core/src/wrap_param.rs` | case C built: the seeded collect, `press`, the anchor off the pressed triangles with the hole-style offset (cases C and D share one `attempt`), case C with nothing pressed falls back to B; the hole offset keeps the key's reach and stop (Deviation 4); `Patch::refresh_around`; `WrapLayer::pressed` (empty when none); projected parts blocked as jump targets (`Jumper::blocking`) and entered from the start in every layout; after the relaxation the projected parts' triangles (`project_part`) before the hole offset; pressed triangles' stretch NaN and never `flipped`; `SteadyInfo::islands` / `island_tris`; `Layout::converge` / `fill_axis`; `steady_case_of`: a projected part makes case C; test-only `converge_knob`, `testkit::pressed` |
| `wte_core/src/wrap_relax.rs` | `STEADY_ARAP_ITERS` 45, `STEADY_ARAP_CG` 20, `STEADY_ARAP_STOP` 5e-4, `STEADY_CG_BUDGET` 900, `STEADY_ANDERSON_M` 5; `relax_component_from(.., converge)`: a steady build runs `arap_steady` (Anderson-accelerated ARAP, Deviation 1), the legacy loop is unchanged; `arap_local`; S5: with `fill_axis` the hole loop that turns round the stamp's axis is filled whatever its length |
| `wte_core/src/wrap_bake.rs` | `WrapJob::pressed`; a pressed triangle's fragment skips the place owner test (one branch, taken only when `pressed` is not empty) |
| `wte_core/src/samples.rs` | `dome_antenna_seg` (the dome fixture with 64 / 96 segments; `dome_antenna_with` = 48 bit for bit; CRLF kept) |
| `wte_core/src/wrap_steady_tests.rs` | the S3 tests and harness (below); S2's tests that compared a relaxed case A / B build with the plain legacy layout now compare with the legacy collect and anchor relaxed the same way (`converged_legacy`); `steady_fingerprint` hashes `pressed`; the S2 checker's independent fit starts as the real one; `perf_steady_overhead_within_10_percent` -> `perf_steady_overhead_within_the_cap` |
| `ARCHITECTURE.md` | 1.6e (islands pressed, full smoothing, what stays legacy), 2.1 (`wrap_base.rs`, the test file), 5.12 (`SteadyInfo`, the S3 constants), 6.5a "Steady wrap" (S3: the fit's start, projected parts, case C, the hole offset, the projection, the relaxation, the hole fill, the bake), 9.1 (the S3 tests) |
| `HANDOFF.md` | 5.5 the S3 line; section 8 item 8 |
| `docs/notes/wraplock/DESIGN.md` | section 8: the S3 decisions |
| `docs/plans/STEADY_WRAP_PLAN.md` | S3 section: the main session's answer |

No app code changed: the panel line "Pressed over N small raised part(s)" (`pressed_text`, S1) now shows whenever
`SteadyInfo::islands > 0`.

## The relaxation: full smoothing and its cost

The user's decision: every steady build on a curved surface relaxes to convergence; legacy keeps its 12 iterations bit
for bit; exact seeds still early-out; about 2 x the wrap time accepted; the worst case capped at 2.5 x.

How it went (`measure_s3_dome_alone`, `measure_s3_rings`, test profile, the 48-segment dome's pole, legacy 0.31):

| Steady ARAP | dome ring 0.8 (48 / 64 rotated / 96) | CG | dome total / relax ms (legacy 80 / 40) |
|---|---|---|---|
| plain, 60 CG a step, stop 5e-4 over one step, cap 200 (E0's "converged") | 0.024 / 0.022 / 0.024 | 3,684 | 233 / 192 (2.9 x / 4.8 x) |
| plain, 20 CG a step, 60 steps | 0.031 / 0.029 / 0.029 | 1,200 | 120 / 78 |
| plain, 20 CG a step, 90 steps (the hole's tip: centre 0.080 hw, roundness +0.19: the one-step stop fired in a zig-zag) | 0.027 | 1,360 | 130 / 88 |
| Anderson (m 5), 20 CG a step, two-step stop, 90 steps, 1,800 CG | 0.026 / 0.026 / 0.027 | 440 / 400 / 400 | 77 / 33 (0.92 x / 0.82 x) |
| **Anderson (m 5), 20 CG a step, two-step stop, 45 steps, 900 CG** (built: the 90-step cap let the hardest placement, ABeautifulGame's step-10 pawn, reach 2.51 x; the domes converge in about 22 steps, every limit unchanged) | **0.026 / 0.026 / 0.027** | **440 / 400 / 400** | **76 / 33 (0.94 x / 0.82 x)** |

Timing table with the built constants (`measure_s3_times`: best of three interleaved per placement, test profile; the
machine was in use by the user's own jobs, so every time is an upper bound):

| Set | placements | legacy ms | steady ms | ratio | worst total ratio | worst relax-phase ratio |
|---|---|---|---|---|---|---|
| dome alone (None), pole | 2 | 163.2 | 151.5 | 0.93 | 0.94 | 0.82 |
| dome Welded (tip, side probe, beside x Jump) | 6 | 1,088.5 | 549.3 | 0.51 | 0.53 | 0.36 |
| dome Separate | 6 | 671.2 | 503.6 | 0.75 | 1.03 | 1.71 (legacy lays the rod only: 16.4 ms) |
| WA7's 19 meshes x 16 | 304 | 7,753.6 (sum) | 7,759.6 | 1.001 | 1.05 | 1.12 (coin) |
| check:A's 9 meshes x 64 | 576 | 16,132.5 (sum) | 16,193.4 | 1.004 | **1.35** (torus) | **2.09** (torus: 20.5 -> 42.9 ms, CG 448 -> 803) |
| all | 894 | 25,809.0 | 25,157.4 | **0.975** | 1.35 | 2.09 |

ABeautifulGame like for like (`measure_s3_rebuild`: the legacy run's step-10 placement, a picture over a pawn whose
spine passes itself, 353 seams, rebuilt with the flag off and on, best of three, test profile): Jump off legacy 674.2
ms (CG 1,800) against steady 1,357.9 ms (CG 2,700, case A, relaxed) = **2.01 x**; Jump on 4,358.1 against 4,615.4 ms
= 1.06 x. (With the 90-step cap Jump off was 2.51 x: over the cap, hence 45 steps.)

- **The cap (2.5 x)**: met on both readings of "legacy relax time" (the parameterization's time: worst 2.01 x on the
  ABeautifulGame pawn, 1.35 x over the perf list; the relax phase alone: worst 2.09 x). `STEADY_CG_BUDGET` = 1.25 x
  the legacy 12 x 60 CG steps per component and solve.
- `perf_steady_overhead_within_the_cap` (serial, best of five): **passed**, steady 24,781.3 against legacy 25,414.8 ms
  over the perf list and the dome fixtures (0.975 x), every placement inside its limit (the closest 1.04 ms inside).
- `perf_steady_parameterizations_within_200_ms`: **passed**, slowest 100.5 ms (WA7's doubled cube).
- **Drag preview cadence** (`measure_s3_drag_cadence`: a fresh parameterization plus the Preview bake per drag
  position, 24 positions, best of three; median / max ms): plain dome legacy 93.9 / 98.7, steady 87.7 / 92.5 (0.93 x);
  welded dome 160.6 / 203.2 against 107.2 / 156.2 (0.67 x); Sphere sample 72.4 / 75.1 against 67.2 / 71.4 (0.93 x).
  The preview does not update less often.
- **ABeautifulGame Final**: see "Scenarios" below.

## Measured numbers against the limits

Test profile; the tests' own prints (`target`-independent; the full output of the final run is in the scratchpad as
`s3_final_tests.txt`).

| Test | Limit (decision / plan) | Measured |
|---|---|---|
| `steady_ring_is_round_over_an_antenna` (88 rows) | roundness <= converged same-mesh dome alone + 0.02 at 0.5 and 0.8; mean within 2 %; no sample off the dome or on the rod; seams 0; 48 / 64 / 96 segments, both frames, h / r 7.5 and 25 | worst **+0.0066** (48 segments, r 0.012, welded, tip, frame +45); mean within 0.4 %; none 0, rod 0, seams 0 in all 88; welded and separate-with-Jump rows all case C with 1 island |
| ... old path (E0 row 5, the old placements, legacy layout) | roundness >= 2 x (dome alone + 0.02) or no ring sample on the dome | welded tip 1.859 / 1.673, side 1.069 / 1.369; separate Jump on tip 1.042 / 1.461, side 1.640 / 0.828 (limits 0.086-0.093); separate Jump off: 64 of 64 off the dome at both radii |
| `steady_dome_alone_ring_is_round` (new, decision) | <= 0.05 on 48 / 64 / 96 segments, both frames; old path fails on 48 | steady 0.0215-0.0267 in all 12; legacy 48 segments 0.307 / 0.325 and 0.313 / 0.330 (>= 0.10); legacy 64 rotated 0.18, 96 0.03 (printed) |
| `steady_dome_layout_equals_the_dome_alone` | p95 <= 0.05 hw, max <= 0.10 hw against the converged dome alone; old >= 2 x (p95 >= 0.10) | worst p95 0.0276, worst max 0.0809 (48, welded tip); separate with Jump on 0.0000-0.0127; old path p95 1.744 (welded) / 1.680 (separate, Jump on) |
| `steady_centre_moves_do_not_reshape` | 9 cursors through the probe: ring centre within 0.02 hw of the probe's origin; ring angle within 2 degrees | centre at most 0.0037 hw; angle spread 0.556 degrees |
| `steady_the_antenna_shows_the_middle_of_the_picture` | welded and separate + Jump on, h / r 7.5 and 25: >= 0.98 of the rod's texels under the picture inked, their picture points within 1.5 r, none dropped by the owner test; old path fails | 1.0000 inked in all four (219,560-255,643 texels), farthest point 0.0400 (r 0.04) / 0.0121 (r 0.012), owner test off: the same texels; old (beside 0.15 hw): h / r 7.5 ink 0.596, h / r 25 ink 0.965 and lost_cut 0.0019 |
| `steady_hole_under_the_centre` (un-ignored) | centre <= 0.04 hw at 0.5 and 0.8; roundness <= converged dome alone + 0.05; `anchor_shift` within 10 % of the hole; old (offset off) >= 0.08 hw | tip 0.0166 / 0.0241 hw, roundness 0.0502 / 0.0413 against 0.0228 / 0.0234 (+0.027 / +0.018); tip through the probe 0.0174 / 0.0249, +0.029 / +0.020; side 0.0023 / 0.0025, +0.009 / +0.002; `anchor_shift` 0.0499 (hole 0.05) and 0.0152 / 0.0156 (= 0.05 - O*'s offset); offset off 0.118 / 0.117 hw |
| `steady_cone_tip_and_cube_corner_keep_legacy_layout` | islands 0; the legacy collect and anchor; WA23's limits with the flag on | both case A, islands 0, bit-equal to `converged_legacy`, no `pressed` flags; WA23: cone covered 0.673 (>= 0.425), smear 0, S4 cut 1; corner covered 1.000, smear 0, cut 2 |
| `steady_riveted_plate` | ink 0.95-1.10; rows within 2 degrees; seams 0 | ink 1.016, rows 0.000 degrees off +X, seams 0, 25 rivets pressed |
| `steady_ledge_wall_and_big_cone_are_not_islands` | islands 0; refused >= 1 where flagged | step: case A (no usable fit), islands 0; wall at the picture's edge: case B, 42 flagged, refused 1; cone at 40 %: case B, 1,216 flagged, refused 1 |
| `steady_a_folding_rim_is_refused` | no pressed triangle stored folded, or refused and legacy | star 0.3 / 0.08 and 0.3 / 0.03: pressed, 704 and 624 pressed triangles all one way, 0 the other |
| `steady_sunken_island` | as the ring test | bottom: 0.0268 / 0.0270 against the plain dome's 0.0241 / 0.0257, mean within 0.02 %; beside: 0.0229 / 0.0233 against 0.0227 / 0.0235; seams 0, 1 island |
| `steady_island_size_limit` | 19 % pressed, 21 % refused, no flicker over 48 centres in one bucket | 19 %: pressed at 48 of 48; 21 %: at 0 of 48 (with S2's fit start: no plateau above 8.5 % was ever found, Deviation 3) |
| `steady_text_and_sticker_stamps_over_an_antenna` | text baseline spread <= 2 degrees; sticker with a 12-px stroke: ring limits; reach from the bake placement | text (half 1.0 x 0.3): spread 1.083 degrees, 1 island (legacy: 48.4 degrees); sticker: bake half 0.388 (stored 0.35), 1 island, rings 0.0276 / 0.0276 against the dome alone's 0.0235 / 0.0238, mean within 0.2 % |
| `steady_overlap_and_closed_spines_with_an_island` | no panic; coverage within 2 % of the flag off; island pressed | Ends meet: covered 0.9087 (flag off 0.9282); Overlap: 1.0000 (0.9770), 3 turns; rivet pressed, no hole offset on a closed spine |
| `steady_reuse_equals_fresh_with_an_island` | 5 sizes in one bucket: bakes, stats, `SteadyInfo` equal a fresh build's | 8 placements x 5 sizes reused and equal |
| `steady_serial_equals_parallel_with_an_island` | 1 and 8 threads, Preview and Full | equal fingerprints (with `pressed`) and bakes on 12 fixtures |
| `steady_never_sees_a_hidden_island` | the hidden rod (Jump on): case B, no feature, the legacy collect and anchor, no rod triangle stored | case B, `SteadyInfo { base_ok: true, .. }`, bit-equal to `converged_legacy`, no rod triangle, no `pressed` |
| `perf_steady_*` | 4.2 as changed by the decision | passed (above) |

`steady_equals_legacy_without_a_feature`: the plane, the flat grid, WA1's cylinder (both) and WA5's cube edge are
exact seeds, bit-equal to the plain legacy layout with the flag on; every fixture equals `converged_legacy`; the ball
`uv_sphere(64, 32)` and the fine cube face differ from the plain legacy layout only by the converged relaxation.

## Deviations (with reasons)

1. **The converged relaxation is Anderson-accelerated** (Peng et al. 2018) with 20 CG steps per global solve and a
   two-step stop. Plain ARAP "to convergence" (E0's knobs) cost 2.9 x on the dome alone (4.8 x in the relax phase),
   over the cap; 20 CG steps a step halved that, but a one-step relative stop then fired inside a zig-zag of the
   inexact solve and left the hole's tip torn (centre 0.080 hw). Accelerated, the dome alone converges in 440 CG steps
   (0.92 x legacy's time). The decision's "relative-change tolerance with an iteration / CG cap" is kept: the energy's
   fall over the last two steps under 2 x 5e-4, at most 45 steps and 900 CG steps per component and solve.
2. **Uniform (Tutte) embedding weights** instead of the plan's mean-value weights of the real 3D triangles (3.5 item
   5). The mean-value map is conformal: a tube of height h and radius r goes into an annulus of radius ratio about
   e^(-h / r) (E0 finding 2). At h / r 25, 96 segments and a frame turned 45 degrees two neighbours of that fan got
   spine feet far apart, S1 cut there and S5 cut from it to the rim (17 seams, ring +0.10). Uniform weights are
   positive too (no overshoot, no fold for a convex rim); every ring row passes with them.
3. **The base fit's Tukey rounds start from the weighted median height** (a level plane) instead of the least-squares
   fit of the whole fit set (plan 3.3 step 2, S2's code). An island covering about 10 % or more of the footprint (16 %
   of the fit's disc) pulled the least-squares start half way up, the robust scale took the island in and three rounds
   never let it go: a plateau at 8.5 % was found, at 10.3 % and above never (sigma_h 0.03, nothing height-flagged, the
   plateau's top taken as the base). D6's 20 % rule was out of reach. With the median start the plateau is pressed up
   to 19 % and refused at 20.4 %. S2's tests all pass; the S2 checker's independent fit starts the same way;
   `steady_a_raised_plate_keeps_its_picture`'s internal seed assertion now accepts the body behind as the base when the
   plate runs out of the capsule (case B and the legacy layout bit for bit, as asserted there, are unchanged).
4. **The hole offset keeps the reuse key's reach, stop and candidate radius** (one collect). S2 grew them to the next
   bucket and collected again (plan 3.4 step 4); with the converged relaxation the larger relaxed region made the dome
   round a pressed rod differ from the dome alone (ring +0.024, the dome layout's max 0.12 hw at the region's edge, 2.2 hw
   out). The front lays everything within the stop (1.7 x the across reach) of the spine and its ends, which holds the
   shifted picture (the offset is at most the island's or the hole's radius); the relaxation's picture rectangle still
   grows by `|a|`.
5. **The hole fill applies to every steady build with a steady anchor** (cases C and D), not only D: the rod in a hole
   with Jump on is case C (a projected part) with the same hole. A build without a loop round the axis is unaffected.
6. **Projected parts** (3.5 item 8, read as the main session's "the part's triangles inside the capsule's feature
   set"): only with Jump small gaps on (with it off the separate rod stays case D, as S2's tests and D7 have it); the
   part must lie inside the capsule (every vertex, case D's rule of check-S2); only its feature-set triangles are stored
   (a closed rod's bottom inside the dome is not). It is blocked as a jump target in the `Jumper` (spine and front) and
   entered from the start in every layout.
7. **Test fixtures and readings.** h / r 25 is r 0.012, h 0.3 (a rod of r 0.04 and h 1.0 is taller than the base fit's
   capsule, `L` = 2 x the larger reach = 0.84: not an island, case A / B, Open issue 1); the text line is half 1.0 x
   0.3 (Open issue 2); "coverage within 2 % of the flag off" for the closed spines is read as no loss beyond 2 % (the
   converged relaxation lays more: 1.000 against 0.977 with Overlap); the "ring angle" of the centre-move test is the
   chords from the centre, in its tangent plane, against the frame's right axis (a great circle off the pole seen along
   +Y is an ellipse); the dimple's reference is the plain dome (its box, so its reach bucket index, is the same; the
   reach values differ by the diagonal's 6e-5); the size test's area is the rim polygon's.
8. **S2's tests changed by the decision** (no WA / w1 / w2 test touched): `steady_is_part_of_the_reuse_key`,
   `steady_base_fit_refusals`, `steady_equals_legacy_without_a_feature`, `steady_plain_hole_is_legacy`,
   `steady_never_sees_a_hidden_object`, `steady_old_side_normal_falls_back`, `steady_case_decision_survives_odd_inputs`
   compare a steady case A / B build with the legacy collect and anchor relaxed the same way (`converged_legacy`: the
   test-only `converge_knob`), and with the plain legacy layout where the seed is exact.
   `perf_steady_overhead_within_10_percent` is `perf_steady_overhead_within_the_cap` (the decision's limits; exact seeds
   keep 1.10 x + 2 ms).
9. `samples.rs` (outside S3's file list) gains `dome_antenna_seg`; `dome_antenna_with` is the 48-segment call, the same
   mesh.

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, final code): **2,027 passed / 1 failed (WA20)
  / 95 ignored**: wte_app 788 / 0 / 28, wte_core lib 1,180 / 1 / 67, brush_tips 15, end_to_end 9, objects 8,
  project_roundtrip 27. WA20 fails with the same value (`cells 0.689751281166193..1.9861376786437033`). Against S2's
  checked 2,010 / 1 / 89: **17 more passing** (16 new: `steady_ring_is_round_over_an_antenna`,
  `steady_dome_alone_ring_is_round`, `steady_dome_layout_equals_the_dome_alone`, `steady_centre_moves_do_not_reshape`,
  `steady_the_antenna_shows_the_middle_of_the_picture`, `steady_cone_tip_and_cube_corner_keep_legacy_layout`,
  `steady_riveted_plate`, `steady_ledge_wall_and_big_cone_are_not_islands`, `steady_a_folding_rim_is_refused`,
  `steady_sunken_island`, `steady_island_size_limit`, `steady_text_and_sticker_stamps_over_an_antenna`,
  `steady_overlap_and_closed_spines_with_an_island`, `steady_reuse_equals_fresh_with_an_island`,
  `steady_serial_equals_parallel_with_an_island`, `steady_never_sees_a_hidden_island`; and
  `steady_hole_under_the_centre` un-ignored) and **6 more ignored** (`measure_s3_rings`, `measure_s3_times`,
  `measure_s3_dome_alone`, `measure_s3_case`, `measure_s3_plateau`, `measure_s3_drag_cadence`, `measure_s3_rebuild`,
  minus the hole test). The brief's link test passed. The 15 S3 tests' printed numbers are the same with the 90-step
  and the 45-step cap (the fixtures converge well inside 45 steps).
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK; SHA-256 `b081c2ca700b4d6c1a9c3245cf37f8b12d941d96553f502fade92717695fccc9`, copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s3.exe`.
- **Audits**: `git diff ef2d378 -- wrap_tests.rs wrap_stable_tests.rs` empty; no `Cargo.toml` / `Cargo.lock` change;
  `stamp_bake.rs` (`moved_to`) and the app untouched; every edited file keeps its line endings (`samples.rs` CRLF, the
  rest LF); the new note is LF.

## Scenarios

S3 names no new scenario (the plan's `wrap_steady` is S6's). Outputs under `target\wraplock\s3\`.

- **Identity sweep, legacy run** (`WTE_WRAP_LAYOUT=centre sh tools/objtabs/sweep.sh ... tools/wraplock/jobs_identity.txt`,
  `compare_legacy.txt`): **25 / 25 ok**; against the E0 baseline 291 files the same and **the same 14** differ as in
  S1's and S2's runs (the wrapped body drags of `wrap_surface`, `stamp_wrap`, `workflow_path_wrap`; the fading toasts
  of `export_checks` and `export_flow`); against S2's legacy run **305 / 305 the same** (`compare_legacy_vs_s2.txt`):
  the legacy path is untouched.
- **Identity sweep, steady run** (no variable): **25 / 25 ok**; against the S2 checker's steady run 287 the same, 18
  differ (`compare_steady_vs_s2.txt`), all outputs of steady stamps whose layout is relaxed and now converged:
  `stamp_wrap/shot.png` (the logo on the Sphere), `text_wrap/shot.png`, `wrap_surface` (shot, before_save, text, the
  .wtep), `workflow_path_wrap` (shot, .wtep, the Chessboard and Pawn exports) and `fuzz_path_wrap` (.wtep, the
  BoxTextured zip). The scenarios' steady builds are 41 x case A and 19 x case B (no island in any scenario). Looked at:
  `stamp_wrap/shot.png` (the round logo wrapped cleanly on the sphere, "Steady wrap" ticked), `wrap_surface/shot_text.png`
  ("WRAP AROUND" arched on the sphere, smooth), `workflow_path_wrap/shot.png` (the chess set with its stamps and texts as
  before): they show what they claim. Their review on contact sheets and the new references are S6 (b) step 3.
- **ABeautifulGame `wrap_surface` step (10)** (release exe, two runs each, alternating, `WTE_FRAME_LOG=1`; the machine
  loaded by the user's jobs): steady Jump off param 194.4 / 159.9 ms, **Final applied after 890 / 762 ms** (the 1.0 s
  line holds); Jump on 3,568 / 2,988 ms, applied 4,107 / 3,517 ms. Legacy (`WTE_WRAP_LAYOUT=centre`): Jump off 610 / 585
  ms, applied 1,332 / 1,256 ms; Jump on 3,789 / 3,889 ms, applied 4,663 / 4,581 ms. The two runs place different stamps
  (S1's probe frame: steady lands flat on the board, case A, an exact seed; legacy on a pawn), so the like-for-like
  number is `measure_s3_rebuild` above: the legacy pawn placement costs 2.01 x with Steady wrap on (Open issue 5).

## Open issues

1. **A rod taller than about 2.4 x the picture's half size is not pressed.** The base fit's capsule is `L` = 2 x the
   larger reach long; a rod beyond it runs out of the feature set and is refused (r 0.04, h 1.0 under a 0.35 picture:
   case A / B, the legacy layout over the rod). D6 limits the area, not the height; the main session may want a longer
   capsule for islands.
2. **A thin text line over a tall rod keeps the legacy layout.** The base fit's RMS test (plan 3.3 step 5) counts every
   fit triangle, the rod's top included; under a line of half height 0.15 the capsule's radius is 0.17 and the 0.3-tall
   rod's top gives rms 0.46 r_f (limit 0.15): case A. A line of half height about 0.26 or more is pressed. Measuring the
   RMS over the inliers only would lift this; it is S2's rule, so it is left for the main session.
3. The owner-test exemption (3.5 item 7) is built and used, but on S3's fixtures the owner test drops no rod fragment
   either way (the antenna test checks "none dropped" with it); E0's h / r 25 rod (h 1.0, not an island now) was the
   case it mattered for.
4. The 17-model sweep with the steady default is S6's / the gate's (plan 5 S6 (c)); with Deviation 3 more real models
   may now find islands under the picture than in S2's run.
5. **ABeautifulGame's legacy step-10 placement with Steady wrap on** (a picture over a pawn whose spine passes itself:
   353 seams, several components and fallback solves) costs 2.01 x the legacy parameterization (test profile 674 ->
   1,358 ms). The stable gate measured that placement at 512 ms on an idle machine, so with Steady wrap on it would sit
   near the 1.0 s line. The scenario's own steady placement (on the board) is far inside it. The gate's timing table
   should record both.
6. Mutation runs of the S3 tests are the checker's; the "old path must fail" row of every test with one is shown, and
   `converge_knob` / `hole_offset_knob` / `WTE_TEST_STEADY_*` give the knobs for them.
