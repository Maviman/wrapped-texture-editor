# Check note: package S2 (STEADY_WRAP_PLAN 5 S2: base fit, growth seed, anchor, hole offset, near-square axis)

Checker of d4076f4 (builder's note `build-S2.md`, status partial), branch `stickers`, worktree `_stk`. Limits: `e0.md`
section 5 (frozen) and the main session's decisions of 2026-12-01 (the hole case goes to S3 with the converged
relaxation; `steady_hole_under_the_centre` stays ignored and is not an S2 finding). Builds and tests used
`CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`, the builder's cache; disk G: is loaded by the user's own
jobs); the release exe was copied to `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s2check.exe`.

An earlier S2 checker was interrupted; its uncommitted work (about 275 lines of tests in `wrap_steady_tests.rs`) was
read, kept where right and corrected where wrong (finding 3).

## Verdict: **pass after fixes**

Two major findings are fixed with tests: a steady picture centred on a separate panel, decal plate or tile went onto
another part (case D taken for parts that are no small raised part), and a long picture's capsule query was up to 4.4
times the legacy collect (the plan's checker limit is 2). Everything else of S2 matches the plan item by item, every
frozen S2 limit holds with the builder's numbers, and the tests catch the feature broken on purpose. Open for S3: the
separate antenna with Jump small gaps on (finding 4). Outside S2, for the main session: two sweep models' step (10)
goes red in the steady run because of S1's placement probe (finding 6).

## Plan S2 item by item

| Plan item | Where | Result |
|---|---|---|
| 3.3 base fit: capsule (`r_f`, `L` from the bucketed reach), fit / feature sets, weighted quadric, three Tukey rounds, refit in the frame of the fitted normal, `nbar`, O*, `sigma_h`, `base_ok` rules | `wrap_base.rs::base_fit` | ok; re-derived by an independent implementation (brute-force capsule, QR solves, own Tukey rounds) that matches to 1e-15 on three random quadric fields (`steady_base_fit_matches_an_independent_solve`, new). `sigma_h` is 1.4826 x the weighted median of the inliers' `|r|` (a MAD about zero, not about the median; finding 5) |
| 3.5 items 1-4: height and slope flags, seed, base, components, welded island test (rim loop, disc, not running out, area) | `wrap_base.rs::features`, `island_ok` | ok; the seed rule changed by finding 1 |
| 3.4 cases A, B, D; C detected and laid as B | `wrap_param.rs::steady_case_of` | ok; case D narrowed by finding 1 |
| 3.4 step 1 `collect_grown(.., seed)`; `None` = the old path | `wrap_param.rs` | ok; the `None` arm is the old text inside a `match` (builder's deviation 12); WA / w1 / w2 green, WA28 (graph = sphere path) green |
| 3.4 step 3 steady anchor; step 4 hole offset (grown reach / stop / radius, second collect, corners and seam ends moved, one open turn only) | `wrap_param.rs`, `wrap_base.rs::nearest_anchor` | ok; the offset's sign and size were tested only by the ignored hole test: now by `steady_hole_offset_moves_the_picture_centre_onto_the_axis` (new, Jump off) |
| 3.7 near-square spine axis (steady only) | `reach_of` | ok |
| `SteadyInfo` filled (`base_ok`, `steady_anchor`, `refused`, `anchor_shift`; `islands` 0 until S3) | `wrap_param.rs` | ok |
| Hard rules 0.3 | - | 1: no Project path touched. 2/3: legacy builds bit-identical (`analysis` is `None` without the flag; `grow` 0; `key_stop` = `stop`); `git diff 50754a0 -- wrap_tests.rs wrap_stable_tests.rs` empty; WA20 the one red with the same value. 4: format 4. 7: every size from the bucketed reach (mutation M2 below). 8: the capsule is a BVH query, the walks stay inside it, the seeded collect refuses a hidden seed, the new part walk skips hidden triangles. 9: f64, serial, ascending ids, `BTreeMap` / `BTreeSet`. 10: no `Cargo.toml` / `Cargo.lock` change; every touched file LF as before. 12: clippy 0 |
| S2 tests (13 named) | `wrap_steady_tests.rs` | all present; green except `steady_hole_under_the_centre` (ignored by the main session's decision) |

## Frozen S2 limits, re-measured (my runs, test profile)

All the builder's numbers came out the same: plane `nbar` 1.0e-16 off, `sigma_h` at its floor; `uv_sphere(128, 64)`
`nbar` 0.0125 / 0.0034 / 0.0114 degrees, O* 2.9e-4 / 3.6e-4 / 3.1e-4; rough field `sigma_h` 0.1080 against 0.1199
(0.901); refusals (rod, plate corner 0.279, sheet rim 0.096: case A, legacy layout); 8 featureless fixtures x Jump off /
on bit-equal to the flag off, WA1 with the flag on 429,308 / 429,308 and 428,824 / 428,824 within 2 / 255; separate
rod, Jump off: dome coverage 1.0000 (dome alone 1.0000), old path 0.0000; rings tip 0.0982 / 0.1062 (dome alone the
same), side 0.2107 / 0.2310 (0.2108 / 0.2311), probe 0.2106 / 0.2299, no None, no rod sample, seams 0, old path 64 of 64
off the dome; near-square axis x, x, x, y (legacy x, y, y, y), ring moved 0.00000 hw (legacy 0.118), cylinder 176,204 /
176,204; reuse 5 sizes x 4 placements bit-equal; serial = parallel on 18 fixtures; hidden rod = legacy; old side
normal case A (rms 0.3813 r_f).

## Findings

### 1. Major, fixed: a picture centred on a separate panel, decal plate or tile went onto another part

Case D ("the legacy anchor Lg on another welded part than the base's seed") was taken for parts that are no small
raised part, and the picture was laid from the other part:
- **Parallel layers.** A decal plate or panel modelled as its own part a little in front of a body (4 x 4 picture
  sizes, 0.7 - 7 % of the half size in front): both layers lie in the capsule and are inliers of the fit between them.
  The seed was the triangle whose centroid lies nearest the axis, on either layer. When it was on the hidden body, Lg
  (on the plate) was off the base on another part: case D laid the whole picture on the body behind the plate. With
  Jump small gaps off none of it reached the plate (picture points on the plate 0 / 256, legacy 256 / 256), for 4 to 8
  of 16 centres per plate. While dragging over such a plate the sticker would vanish and come back.
- **A one-quad decal plate** (two large triangles, the most common decal): its centroids lie outside the capsule, the
  fit sees only the body, and every centre was case D.
- **Separate tiles** (the sweep's `tiles300`, 90,000 quads with gaps): with the builder's exe the step (10) stamp was
  case D with a "hole offset" of 0.148 through a gap: Jump on covered 0.852 against the legacy 0.937 (my run of the
  previous checker's outputs, `target\wraplock\check-s2\sweep17_steady`).

The plan's decision D6 says a raised part is small ("up to a fifth of the picture's area"); case D had no size rule.
Two changes (`wrap_base.rs`, `wrap_param.rs`; plan deviation, the user's decisions kept):
- **Seed:** Lg is the seed when it is itself an unflagged inlier of the fit (the centre lies on the base); else the
  plan's rule. The base is then the layer the user aimed at (S3 presses the islands of that base).
- **Case D needs a small part:** Lg's welded part must lie inside the capsule (every vertex within `r_f` of the axis and
  `L` along it; `part_inside_capsule`, a walk over the welded graph that stops at the first vertex outside and skips
  hidden triangles). A part that runs out of the capsule is case B (legacy).

The separate antenna (tip, side, in a hole) keeps case D: its top is an outlier and flagged, its side is not in the fit
set, the rod lies inside the capsule. Tests (new): `steady_a_raised_plate_keeps_its_picture` (4 gaps / tessellations
plus a 2 x 2 and a one-quad plate, 8 centres, Jump off and on: case B, the legacy layout bit for bit, every picture point
on the plate, the seed on the plate's triangle, the plate not taken for a small part) and
`steady_separate_tiles_keep_the_legacy_layout` (24 x 24 separate tiles, 8 centres on tiles and in gaps, Jump off and
on: case B, the legacy layout). Each rule is mutation-checked: without the seed rule the plate test fails on the seed
and the tiles test with case D (centre (0.095, 0.03), Jump off); without the part rule the plate test fails with case D
on the one-quad plate. After the fix `tiles300`'s step (10) is case B and equal to the legacy run.

### 2. Major, fixed: a long picture's capsule query was 4.4 x the legacy collect

Plan S2's checker list: "the query radius is compared with the legacy collect radius (the count must not exceed 2 x)".
The capsule is gathered with spheres of radius 1.5 r_f, 2 r_f apart, but a capsule longer than 64 r_f (a picture about
29 times longer than wide: a long text line) took one sphere of radius `sqrt(r_f^2 + L^2)` round all of it, about twice
the legacy radius, in both passes. Measured on a dense plane (180,000 triangles): a 40 : 1 line across the plane
returned 340,568 triangles against the legacy collect's 76,946 candidates (4.43 x). Fix (`wrap_base.rs::capsule`): a
long capsule takes 65 spheres, `2 s` apart with `s = L / 64`, radius `1.5 sqrt((r_f^2 + s^2) / 2)` (>= 1.06
sqrt(r_f^2 + s^2), so no centroid of the capsule is missed); the short branch is unchanged, and the filtered set is the
same in every case. Test `steady_capsule_query_stays_within_twice_the_legacy_collect` (new; a test-only hit counter in
`capsule`): square, 8 : 1 and two 40 : 1 pictures, the axis across the plane and lying in it, Jump off and on: worst
0.64 x after the fix (the 40 : 1 line across the plane: 234 hits), and the gathered capsule equals the brute-force one.
A mutation that makes the long spheres too small (0.7 s) turns it red.

### 3. Minor, fixed: the interrupted checker's tests

- `steady_base_fit_matches_an_independent_solve` compared only the final solve (on the rows and weights the fit itself
  reported) and asserted `nbar` within 0.05 degree, which quadric 2 misses (0.074): a quadric graph seen from its
  tangent frame has cubic terms the fitted quadric cannot follow, so that is the model, not the code (the fit equals the
  independent solve to 1e-15). Now the whole fit is re-derived independently (`own_base_fit`), and `nbar` is held to
  the plan's sphere limit, 0.1 degree. A mutation with two Tukey rounds instead of three turns it red.
- `steady_hole_offset_moves_the_picture_centre_onto_the_axis` asserted the offset with Jump small gaps on too. There
  the spine jumps onto the separate rod and closes round it (`met_itself`), so plan 3.4 step 4 drops the offset (finding
  4). Now Jump off (side, as placed and through the probe: A's picture position equals `A - O*` within 1e-5 of 0.015).
- `steady_case_decision_survives_odd_inputs` required an absolute dome coverage of 0.95; with doubled faces the legacy
  layout itself covers only 0.870 / 0.986 of the dome (tip / side; the case decision is right). Now against the same
  mesh's dome alone (rod hidden), and the 1e-7 lift is asserted to change the origin's bits.

### 4. Minor, open for S3: a separate antenna with Jump small gaps on

With Jump on a separate antenna is still case D in S2 (3.5 item 8, the projected island, is S3's), and the spine jumps
onto the rod:
- `SeparateInHole`, centre on the side: `met_itself` true, so the hole offset is dropped and the picture's centre stays
  on the rim, 0.0152 (0.043 hw) off the axis.
- `Separate`: ring roundness tip 0.523 / 0.448, side 1.455 / 1.152 (rod samples 11 / 3), against the dome alone's 0.098
  / 0.106 and 0.211 / 0.231; legacy 1.042 / 1.461 and 1.592 / 0.831.

S3's rule (the part is never a jump target) should fix this; S3's ring test includes Jump on.

### 5. Minor, no change

- `sigma_h` is 1.4826 x the weighted median of the inliers' `|r|` (about zero), not of `|r - median r|`; for a fitted
  surface the median residual is close to zero, and the value only sets the height flag's threshold.
- With a hole offset and a spine that then closes (or several turns), the relaxation's picture rectangle stays grown by
  `|a|` although the offset is not applied: a slightly larger rectangle, no wrong placement.
- `steady_case_of` compares parts inside the legacy patch, not whole welded parts; with finding 1's part rule a seed
  on Lg's own part that the legacy patch did not reach is case B as well.

### 6. Outside S2, for the main session: two sweep models' step (10) is red in the steady run

The 17-model sweep with the steady default: `wrap_surface` on Lantern and many_islands fails step (10)'s assert,
while the legacy run passes (Lantern lost_cut 15.75 % against 12.11 %, limit 15 %; many_islands covered 0.0159 against
0.0186 needed, legacy 0.0177 against 0.0143). The steady stamp has the same origin but another rotation (S1's probe
normal at placement). Rebuilt from the logged placement bits with the flag on and off, both layouts are equal (case A)
(`measure_check_s2_sweep17`, below), so S2's layout is not the cause. The previous checker's run with the builder's exe
shows the same two reds. S6 (c) and the gate judge the steady sweep; I did not change it.

## Tests that would pass with the feature broken: mutation runs

Each mutation built in behind a test-only switch, the 31 steady tests run per mutation, the code restored (the switches
removed: `git diff` of the restored files is the fixes only):

| Mutation | Tests that went red |
|---|---|
| M1: the hole offset's sign flipped | `steady_hole_offset_moves_the_picture_centre_onto_the_axis` (before: none outside the ignored hole test) |
| M2: the analysis on the unbucketed picture size (rule 7) | `steady_reuse_equals_fresh_within_the_bucket` |
| M3: case D never taken | 6 tests (`steady_separate_antenna_still_paints_the_dome`, `steady_ring_is_round_separate_jump_off`, `steady_never_sees_a_hidden_object`, `steady_reuse_equals_fresh_within_the_bucket`, `steady_hole_offset_...`, `steady_case_decision_...`) |
| M4: two Tukey rounds instead of three | `steady_base_fit_matches_an_independent_solve` |
| M5: the grown stop stored in the reuse key | `steady_reuse_equals_fresh_within_the_bucket` |
| M6: the near-square rule ignored | `steady_near_square_keeps_the_spine_axis` |
| M7: the long capsule's spheres too small | `steady_capsule_query_stays_within_twice_the_legacy_collect` |
| M8: the capsule gathers every triangle, hidden ones too | `steady_never_sees_a_hidden_object` |
| finding 1, seed rule off | `steady_a_raised_plate_keeps_its_picture`, `steady_separate_tiles_keep_the_legacy_layout` |
| finding 1, part rule off | `steady_a_raised_plate_keeps_its_picture` (one-quad plate: case D) |

## The plan's checker list

| Try | Result |
|---|---|
| Normal equations derived independently, three random quadrics | `steady_base_fit_matches_an_independent_solve`: capsule, frame (<= 4.8e-16), quadric (<= 1.4e-15 relative), O*, `sigma_h`, RMS, shares equal; `nbar` 0.0035 / 0.0385 / 0.0738 degrees off the true normal |
| A picture exactly on a bucket boundary; an origin 1e-7 above; two materials; duplicated faces; NO_UV triangles in the capsule | `steady_case_decision_survives_odd_inputs`: case D kept on the separate rod (coverage 1.0000, doubled faces 0.8701 / 0.9863 = the same mesh's dome alone); the flat grid and the Sphere at the bucket edge and one float step either side: case B, bit-equal to the flag off |
| The query compared with the legacy collect (2 x) | finding 2: 4.43 x before, 0.64 x worst after |
| WA28 (sphere path against graph path) | green in every workspace run (`sphere_check::compare` skips steady builds, builder's deviation 13) |
| Case B on the 17-model sweep wherever no island exists, metrics equal to the flag off | the sweep's own steady and legacy runs place different stamps (finding 6), so `measure_check_s2_sweep17` (new, ignored) rebuilds all 34 step (10) placements of the steady run from their bits with the flag on and off: 24 case A, 10 case B, no island, no case D, every layout equal to the flag off. The steady sweep's logs hold 24 case A and 44 case B lines (every stamp of the scenario), no C or D |

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, final code): **2,010 passed / 1 failed (WA20)
  / 89 ignored**: wte_app 788 / 0 / 28, wte_core lib 1,163 / 1 / 61, brush_tips 15, end_to_end 9, objects 8,
  project_roundtrip 27. WA20 fails with the same value (`cells 0.689751281166193..1.9861376786437033`). Against the
  builder's 2,004 / 1 / 88: new passing `steady_base_fit_matches_an_independent_solve`,
  `steady_hole_offset_moves_the_picture_centre_onto_the_axis`, `steady_case_decision_survives_odd_inputs`,
  `steady_capsule_query_stays_within_twice_the_legacy_collect`, `steady_a_raised_plate_keeps_its_picture`,
  `steady_separate_tiles_keep_the_legacy_layout`; new ignored `measure_check_s2_sweep17`. The brief's link test passed
  in every run.
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK; exe SHA-256 `2597895b5f46bc39a10681863aa69453305563edd0f69c55bb346d4350d61b75` (a rebuild of
  the same sources after a file's time changed: differs from the sweeps' exe `b8fb8f9f...` only in the PE header's link
  time stamp, 2 bytes); smoke scenario ok.
- **Perf** (`perf_steady_`, serial, test profile, the user's jobs on the machine): steady 22,886.1 ms against legacy
  22,852.0 ms over the perf list (1.001 x), closest placement check:A's torus 10.61 against 9.61 ms (limit 12.57);
  slowest steady parameterization 86.3 ms (limit 200).
- **Identity sweep** (`tools/wraplock/jobs_identity.txt`, `target\wraplock\check-s2\run2\`):
  - legacy run (`WTE_WRAP_LAYOUT=centre`): 25 / 25 ok; against the E0 baseline the same 14 files differ as in S1's and
    the builder's runs (the wrapped body drags of `wrap_surface`, `stamp_wrap`, `workflow_path_wrap`; the fading toasts
    of `export_checks` and `export_flow`), 291 the same; against the builder's legacy run 305 / 305 the same.
  - steady run: 25 / 25 ok, 305 / 305 the same as the builder's steady run; the scenarios' steady builds are 41 x case A
    and 18 x case B.
- **17-model sweep** (`tools/wraplock/jobs_sweep17.txt`): steady 12 / 17 ok, legacy 14 / 17 ok. Red in both:
  nonmanifold, noisy400, tiles300 (red in the E0 baseline too); red in the steady run only: Lantern, many_islands
  (finding 6). Steady against legacy metrics: equal on WaterBottle, flat_annulus, nonmanifold, parts200, tiles300 and
  trim_strip; the others differ through S1's placement (finding 6).
- **Screenshots looked at**: `wrap_surface` on DamagedHelmet (steady sweep): the cells picture wrapped on the visor,
  "Steady wrap" ticked under "On the model"; `stamp_wrap` (steady identity run): the logo wrapped on the sphere, Steady
  wrap ticked. They show what they claim.
- **Audits**: `git diff 50754a0 -- wrap_tests.rs wrap_stable_tests.rs` empty; no `Cargo.toml` / `Cargo.lock` change;
  `FORMAT_VERSION` 4; every touched file LF (`git ls-files --eol`), as before.

## What this check changed

| File | Change |
|---|---|
| `wte_core/src/wrap_base.rs` | finding 1 (Lg seed, `part_inside_capsule`, `Analysis::lg_part_inside`), finding 2 (the long capsule), a test-only hit counter (`capsule_hits`) |
| `wte_core/src/wrap_param.rs` | the analysis runs after the legacy collect and gets Lg; `steady_case_of`: case B when Lg's part runs out of the capsule |
| `wte_core/src/wrap_steady_tests.rs` | the interrupted checker's three tests corrected (finding 3), four new tests, the ignored `measure_check_s2_sweep17`; `measure_s2` calls `features` with `None` |
| `ARCHITECTURE.md` | 2.1 (`part_inside_capsule`), 6.5a "Steady wrap" (the long capsule, the seed, case D), 9.1 (the new tests) |
| `HANDOFF.md` | 5.5 S2 line, section 8 item 8 |
