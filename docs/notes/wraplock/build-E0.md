# Build note: package E0 (STEADY_WRAP_PLAN 5 E0, measure first)

Branch `stickers` (worktree `_stk`), on b3c8172. No behaviour change: the only non-test code added is in `samples.rs`
(new builders and `lathe` factored out of `lathe_piece`, which is bit for bit the same). The measured numbers, the spike
and the frozen limits are in **`e0.md`** (this note repeats the tables the brief asks for).

## Status

**E0 done; S3 blocked.** The spike's go / no-go says **no-go for S3 as planned** (e0.md section 4): S3 is not started
before the main session answers. S1, S2 and S4 are not blocked by it.

## What was built

| File | What |
|---|---|
| `crates/wte_core/src/samples.rs` (CRLF kept) | `lathe(profile, seg, material_name)` (factored out of `lathe_piece`, which now calls it); `faceted(&RawMesh)`; `enum Antenna { None, Welded, Separate, SeparateInHole }`; `dome_antenna(kind)` = `dome_antenna_with(kind, 0.04, 0.3)`; `arrow_picture(size)`, `ring_picture(size)` |
| `crates/wte_core/src/wrap_param.rs` | `#[cfg(test)] pub(crate) mod patch_hook` (thread-local hook, `PatchEdit` with read access to the patch and `move_vertex`, which refreshes `geo`, `min_edge`, `max_edge` as `Patch::from_graph` computes them) and its one call in `wrap_param_from` after the collect, plus the anchor point override, both under `#[cfg(test)]`. Not compiled outside tests; with no hook installed nothing runs (`the_spike_hook_is_inert_by_default`) |
| `crates/wte_core/src/wrap_steady_tests.rs` (new, LF) + `lib.rs` line | the builders' tests, the harness for S1-S4, the measurement prototypes of the probe and the base fit, the `measure_e0_*` rows and the spike |
| `crates/wte_core/tests/project_roundtrip.rs` | new test `e0_the_v3_fixture_resaves_to_the_recorded_manifest`, constant `E0_V3_RESAVE_MANIFEST = 0x57e2_a934_6e79_1a49` (FNV of `manifest.json` of the v3 fixture loaded and saved by the E0 code; two saves equal) for S1's `steady_old_files_open_off` |
| `tools/wraplock/jobs_identity.txt`, `tools/wraplock/jobs_sweep17.txt` (new, LF) | the identity list (sticker identity lines + `stamp`, `text`, `workflow_path`, `fuzz_path` with `WTE_STAMP_MODE=wrap`) and the 17-model wrap sweep (this machine's paths) |
| `tools/objtabs/sweep.sh` | optional fifth job field `env` (space-separated `KEY=VALUE` for that job only); four-field lines run as before |
| `docs/notes/wraplock/` | the eight design notes committed as they were (LF), `e0.md`, this note |

Harness (`wrap_steady_tests.rs`, `pub(crate)`): `Cam` (orthographic: `looking`, `ray_through`), `cast`, `drag_line`,
`screen_angle`, `surface_angle` / `surface_angle_doc`, `AngleRun` / `run_of`, `DragAngles` / `angle_run` (drag rule and
layout rule as closures; `old_rule` = `moved_to`), `Ring` / `ring_stats` / `ring_stats_doc`, `on_rod`, `dome_coverage`,
`dome_layout_diff`, `steady_fingerprint` (today `sphere_check::print_of`; S1-S3 add `SteadyInfo` and `pressed`),
`drag_cases`, `old_drag`, `coarse_vertex_rows`, `ring_placement` / `Aim`, `ring_src`, `rough_field` (copy),
`subdivide`, `probe_proto` (+ the plan's probe constants), `base_fit_proto` (+ the base constants), `press_rod_hook`.

## Tests

- New passing (5): `wrap_steady_tests::lathe_piece_is_unchanged`, `faceted_normals_are_face_normals`,
  `dome_antenna_variants_are_sound`, `the_spike_hook_is_inert_by_default`; `project_roundtrip::e0_the_v3_fixture_resaves_to_the_recorded_manifest`.
- New ignored (10, all in `wrap_steady_tests`): `measure_e0_drag_angles`, `measure_e0_composition`,
  `measure_e0_coarse_vertex`, `measure_e0_rings`, `measure_e0_legacy_beside`, `measure_e0_times`, `measure_e0_probe`,
  `measure_e0_base_fit`, `measure_e0_spike`, `measure_e0_spike_tessellation`.
- Workspace run: see "Results" below. Clippy `--workspace --all-targets`: 0 warnings. Release build: OK.

## Results

- `cargo-gnu.cmd test --workspace --no-fail-fast`: **1,969 passed / 2 failed / 81 ignored** (wte_app bin 778 / 1 / 27,
  wte_core lib 1,133 / 1 / 54, the integration suites 15 + 9 + 8 + 26 passed). Against the baseline 1,965 / 1 / 71:
  +5 passing and +10 ignored are this package's tests (1,970 / 81 expected). The failures: **WA20** (the known red) and
  **`link::tests::an_own_write_is_used_up_when_seen_so_the_same_bytes_from_the_editor_are_reported`** (wte_app; no app
  file changed in this package). That test watches a file in `target\wte-test-tmp` on disk G: with a 250 ms settle
  window; G: was at 100 % busy (queue 2.5-5.7, the user's own jobs) the whole session. Run alone three times it failed,
  passed, failed: a timing flake under the disk load, to be rerun on an idle disk (the sticker gate had it green).
- `cargo-gnu.cmd clippy --workspace --all-targets`: 0 warnings.
- `cargo-gnu.cmd build --release -p wte_app`: OK (8 min 25 s), exe SHA-256 below.
- Existing perf tests (serial, loaded machine): `perf_wa7_parameterizations_within_200_ms` slowest 108.0 ms,
  `perf_check_a_own_meshes_within_200_ms` slowest 119.2 ms (limit 200).
- `git diff ef3fab4 -- crates/wte_core/src/wrap_tests.rs crates/wte_core/src/wrap_stable_tests.rs`: empty.

## Baseline numbers (old path; details and the probe / base fit tables in e0.md)

| Row | Fixture | Number |
|---|---|---|
| 1 J1 / J2 (frame step / drift) | faceted uv_sphere(8, 6) | 10.82 / 10.82 deg |
| | smooth uv_sphere(8, 6) | 0.72 / 8.94 |
| | faceted icosphere | 11.50 / 23.16 |
| | control uv_sphere(64, 32) | 0.98 / 8.36 |
| | rough_field(24, 0.35, 7) | 0.44 / 0.85 |
| | Cube edge / corner | 0.44 / 0.44; 60.00 / 49.11 |
| 2 J3 (centre step / drift) | faceted 8 x 6, smooth 8 x 6, icosphere, control, rough, edge, corner | 10.82 / 10.82, 18.67 / 16.79, 11.50 / 23.16, 3.82 / 7.39, 8.56 / 7.68, 0.44 / 0.44, 91.18 / 49.11 |
| 2 J5 (-0.8 hw; +0.8 hw step / drift) | same order | 21.38 / 13.91; 31.93 / 21.38 - 8.69 / 11.11; 15.92 / 11.23 - 13.19 / 15.66; 22.58 / 29.39 - 4.82 / 9.19; 2.61 / 8.48 - 24.55 / 19.87; 13.61 / 12.88 - 0.44 - 10.89 / 10.89; 120.00 / 60.00 |
| 3 loop of 5 drags | control, faceted 8 x 6, icosphere (20 / 40 deg loops) | 0.2928 / 1.2045 rad; 0.3968 / 0.8007; 0.2652 / 1.6697 |
| 4 coarse vertex (left vs right rows) | icosphere smooth / faceted; 8 x 6 smooth / faceted | 8.55 / 8.56; 9.18 / 9.23 deg (control 0.45-0.90) |
| 5 rings (roundness 0.5 / 0.8) | dome alone at the pole; beside | 0.307 / 0.324; 0.040 / 0.037 |
| | Welded tip / side / beside (Jump off = on) | 1.859 / 1.673; 1.069 / 1.369; 1.263 / 1.202 |
| | Separate Jump off tip / side | no ring on the dome (None 48 / 56 and 36 / 64, the rest on the rod); dome coverage 0.000 |
| | Separate Jump on tip / side / beside | 1.042 / 1.461; 1.640 / 0.828; 0.820 / 0.902 |
| | dome layout diff vs dome-only p95 (hw) | Welded tip 1.826, side 3.550, beside 1.241 |
| | legacy beside, rod ink share / lost_cut | h/r 7.5: 0.596 / 0; h/r 25: 0.966 / 0.0140 |
| 6 times (best of 5, ms, loaded machine) | balls 19-31, field 20-27, cube 21-31, dome None 86-120, Welded 178-242, Separate 74-305 | WA7 slowest 108.0, check_a slowest 119.2 |
| | 19 probe rays | 5.4 us (Sphere sample), 10.2 us (high_poly_sphere, 998,000 triangles) |
| C6 base fit | fine cube edge / corner; Cube sample; thin rod | true (rms 0.068 r_f) / false (0.162); no fit (case A); false |
| probe floor | rod centre residual vs dome samples vs facets | 0.14-0.87 m vs <= 0.003 m vs <= 0.415 m (MAD term protects the facets: 0 centres dropped) |

## Frozen thresholds (e0.md section 5)

Changed from the plan's proposals (everything else is the proposal):
- S1 `steady_probe_drops_an_antenna_hit`: normal within **4.5** degrees (proposal 3, +50 %, rule 4.1.2; old 90 >= 9).
  The prototype gives 3.24 on the side and 8.44 on the tip from 45 degrees: the tip still misses.
- S1 `steady_moved_locked_drags_compose`: fixture fixed as the pentagon of 20 degrees on `uv_sphere(64, 32)` (old
  0.2928 rad >= 2e-2).
- S1 `steady_probe_averages_facets`: factor 0.5 kept (fixture `faceted(uv_sphere(8, 6))`, measured 0.339).
- S2 `steady_ring_is_round_separate_jump_off` old side: "no ring sample on the dome (None + on the rod = 64 / 64)"
  instead of "None >= 60" (the samples that are not None lie on the rod; same claim).
- S3 `steady_ring_is_round_over_an_antenna` old side: roundness >= 2 x (dome-only + 0.02) on tip and side, or no ring on
  the dome (2L = 0.654 / 0.689; legacy 0.83-1.86).
- S3 `steady_the_antenna_shows_the_middle_of_the_picture` old side: centre 0.15 hw beside the rod; rod ink < 0.98 (0.596
  / 0.966) and lost_cut > 0 at h/r 25 (0.0140; h/r 7.5 gives 0, so the lost_cut form needs the taller rod, rule 4.1.3).
- S3 `steady_dome_layout_equals_the_dome_alone`: proposal kept (0.01 / 0.03 hw); the spike misses it even with the
  relaxation converged (0.013 / 0.062): main session.
- S4: proposals kept; old path >= 2L holds (centre steps 10.82 ball, 8.56 rough, 91.18 corner).

## S3 spike verdict

**No-go as planned** (e0.md section 4). Pressing the welded rod through `Patch.pos` needed no change to any `Patch`
invariant, folded nothing, never fired the S4 cone rule, and with the relaxation converged gives the dome alone's ring
(0.025 against 0.026, mean within 0.1 %) on 48, 64 and 96 segments. But with today's relaxation (stopped at 12 ARAP
iterations) the pressed ring matches "dome-only + 0.02" only on the plan's 48-segment dome, where the dome alone is just
as sheared (0.31 / 0.32); on 64 / 96 segments it is 0.17-0.33 against 0.03-0.19. A tall rod (h/r 25) collapses into
sub-texel triangles that the plan's anchor rule picks (roundness 0.47, layout turned 4.9 hw); the owner exemption is
needed there (rod ink 0.39 -> 1.00); the layout-diff limit is missed even converged.

## Baselines for later packages

- E0 exe: `target\wraplock\bin\wte_e0.exe`, SHA-256 `29609c1ee9f5ab04ab91768bcefa0bbb93fa438c16d78c7dca81f43a3d979247`
  (built in a target folder on C:, see deviations; also copied to `target\release\wrapped_texture_editor.exe`).
- `target\wraplock\baseline\identity\`: 25 / 25 jobs ok (`summary.txt`); the four `WTE_STAMP_MODE=wrap` jobs log
  "Wrap (WTE_STAMP_MODE=wrap)".
- `target\wraplock\baseline\sweep17\`: exit codes as the stable gate (red: nonmanifold dup 3.414 %, noisy400,
  tiles300 Jump on ink 1.3286); ABeautifulGame Jump on ink 0.9055, dup 1.886 %, scatter 1.151 %, seams 2,147, rejected
  50.33 % - the stable gate's numbers. many_islands and high_poly_sphere failed run 1 on the timing assert "(6b) the
  drag's wrapped Previews ran as jobs and landed" (1 started, 0 landed; the machine was loaded; round 9 saw the same on
  high_poly_sphere) and passed on a rerun; run 1 is kept as `*_run1_6bfail`. Times in these logs are not idle-machine
  times (ABeautifulGame Jump on param 6,234 ms against 3,363 ms at the stable gate).

## Deviations (with reasons)

1. **Builds and tests used `CARGO_TARGET_DIR` on C:** (my scratch folder). Disk G: was at 100 % (the user's own jobs)
   and a build in the worktree's `target` made no progress for 20 minutes. Results are the same code; the exe's hash
   differs from a build in `target\` (embedded paths). Later packages may use either.
2. **`tools/objtabs/sweep.sh` gained an optional `env` field** (the plan's identity list needs `WTE_STAMP_MODE=wrap` per
   job and names this runner; four-field lines behave as before). Not in the plan's file list.
3. **`tests/project_roundtrip.rs`** holds the v3 re-save hash (the plan asks for "a new passing test" without naming
   the file; S1's `steady_old_files_open_off` lives there).
4. **The hook also overrides the anchor** (`Some((triangle, point))`): the spike needs plan 3.4 step 3's anchor on the
   moved positions; without it the spine would start on the real rod. Still one `#[cfg(test)]` block at the collect plus
   one `#[cfg(test)]` line after the anchor.
5. **The probe and the base fit are prototypes in the test file**, written from plan 3.2 / 3.3 (E0 needs their numbers;
   S1 / S2 build the core versions). Prototype choices: Tukey weights recomputed from the base weights each round; the
   weighted median uses the base weights; no welded-graph collapse test.
6. **`rough_field` is copied** into the new test file (private to `wrap_stable_tests`, which may not be edited).
7. **Extra measurements**: `measure_e0_legacy_beside` (S3's old-path row), `measure_e0_spike_tessellation` and the
   converged-relaxation runs (test knobs `WTE_TEST_ARAP_ITERS=300 WTE_TEST_CG_BUDGET=1000000`, not a code change) - the
   evidence behind the no-go.
8. **Dome fixture details** the plan leaves open: the dome's rings are the polar angles `60 k / 27` degrees (steps
   0.0388) shared by every variant (so dome vertices beyond the rod are the same bits); a ring closer than a quarter step
   to the rod's or the hole's radius is dropped (no sliver ring); the separate rod's bottom is 0.005 below the dome at the
   rod's radius; the hole's radius is `r + 0.01` (0.05 for the default rod); islands: the dome in `u` 0..0.7, the rod in
   0.72..1 when it is a separate part. Part / loop counts asserted: None 1 / 1, Welded 1 / 1, Separate 2 / 1,
   SeparateInHole 2 / 2 (the plan's "1 / 2 / 1 / 2" read as parts in the order Welded, Separate, None, SeparateInHole).
9. **`docs/notes/wraplock/judges.json` was committed with LF** (it was written with CRLF; plan 0.3 rule 10: new files
   are LF). The other seven notes were LF already and are committed unchanged.

## Open issues

- The S3 decision (e0.md section 4): converge the relaxation for steady builds (about 2x relax time on a dome) or keep
  the pressed fan out of the seed / anchor; tall-rod anchor; the layout-diff limit.
- The legacy layout is sheared at a lathe pole (dome alone 0.31 roundness, unstable under a 0.01 move): a legacy defect
  the steady work inherits wherever the picture's centre sits on a high-valence pole.
- S1 probe: from straight above the tip it falls back (singular paraboloid when only the outer ring is left); from 45
  degrees the tip's normal is 8.4 degrees off; the dead band is not taken at oblique smooth points.
- S2: the base fit's centroid test needs triangles smaller than `r_f` (the Cube sample, the 8 x 6 ball and one-row
  cylinders never get a fit: case A); the rough-field `sigma_h` item needs a much wider picture.
- The 17-model sweep and every time here were taken on a loaded machine; the gate's timing table must use idle runs of
  `wte_e0.exe`.
