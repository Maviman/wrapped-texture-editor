# Check note: E0 - measure first (STEADY_WRAP_PLAN 5 E0)

Independent, adversarial checker, 2026-11-30, branch `stickers` at f7f3df8 (the E0 commit on b3c8172). Verdict:
**pass after fixes**. E0 changes no behaviour, every E0 item of the plan is there, and the numbers I re-derived or
re-ran match e0.md exactly. No code change was needed. The fixes are two notes added to e0.md's S1 limits (findings
1 and 2). The S3 spike verdict was not re-decided: the main session handles it (its numbers do reproduce, see below).

Machine state: disk G: was still saturated by the user's own jobs (idle 0-22 %, queue 3-4) while C: was idle. So, like
E0, I built and tested with `CARGO_TARGET_DIR` = the scratchpad's `tgt` folder on C: (E0's own target folder, so the
builds were incremental). The release exe there has the same SHA-256 as `target\wraplock\bin\wte_e0.exe` and
`target\release\wrapped_texture_editor.exe` in the worktree (`29609c1e...`), so no copy was needed.

## No behaviour change

| Claim | How checked | Result |
|---|---|---|
| Only the plan's files (plus the declared deviations) | `git diff --stat b3c8172 f7f3df8`: `lib.rs`, `samples.rs`, `wrap_param.rs`, `wrap_steady_tests.rs`, `tests/project_roundtrip.rs`, `tools/objtabs/sweep.sh`, `tools/wraplock/*.txt`, `docs/notes/wraplock/*` (the eight notes, `judges.json`, `e0.md`, `build-E0.md`); `b3c8172` = `ef3fab4` + the plan only | ok (the round-trip test file and `sweep.sh` are build deviations 2 and 3, both justified) |
| The hook is test-only and inert | Read: `patch_hook` module, its call after the collect and the anchor override are each `#[cfg(test)]`; `lib.rs` registers the test module under `#[cfg(test)]`; with no hook `run` returns `None` before it counts a run, so the patch, `anchor_l` and the anchor point pass through unchanged. `the_spike_hook_is_inert_by_default` (a no-op hook and an identity `move_vertex` hook leave the fingerprint the same) passes | ok |
| The wrap is unchanged | full workspace run below: every WA / w1 / w2 / determinism fingerprint test is green; WA20 fails with **the same value** as on Nov 23 and Nov 25 (`cells 0.689751281166193..1.9861376786437033`); `git diff ef3fab4 f7f3df8 -- wrap_tests.rs wrap_stable_tests.rs` is empty; no `wte_app` file, `Cargo.toml` or `Cargo.lock` changed | ok |
| `lathe()` refactor bit for bit | the old `lathe_piece` body and the new `lathe` body are the same text apart from `seg.max(3)` (48 stays 48), the materials vector built first (same value) and an early return for fewer than two profile points (never taken); `lathe_piece_is_unchanged` (hash of positions, normals, UVs, material and triangle order) passes | ok |
| `samples.rs` line endings kept | CRLF on every line before (2,102 / 2,102) and after (2,294 / 2,294); the other edited files are LF with no CR; new files LF (`git ls-files --eol`) | ok |
| `sweep.sh` backward compatible | ran the old (`b3c8172`) and the new runner with a stub exe (a shell script that echoes its arguments and environment) on a four-field job list (no tag, tag, size, a comment, a missing model): same command lines, same `summary.txt`. A five-field list: `WTE_STAMP_MODE` / `WTE_FRAME_LOG` reach only their own job, and nothing leaks into the next job or the caller | ok |
| Baseline reproducible | reran the four new identity jobs (`stamp_wrap`, `text_wrap`, `workflow_path_wrap`, `fuzz_path_wrap`) with `wte_e0.exe` (off-screen, `--screenshot` / `--scenario` only) into `target\wraplock\check_e0\identity_wrap\`; `tools/sticker/compare_baseline.py` against those four jobs of `target\wraplock\baseline\identity\`: **88 / 88 files the same, PASS**. The new jobs are deterministic run to run, so later identity runs can use them | ok |

## E0 items of the plan

All present: `faceted`, `lathe` (with the before-refactor hash test), `Antenna` + `dome_antenna` / `dome_antenna_with`
(cap to 60 degrees, 48 segments, profile steps 0.0388, rod `r` 0.04, `h` 0.3, side rings every 0.05, open rim, hole
`r + 0.01`, rod bottom 0.005 below the dome, one UV island per part, no normals, material "Dome"), `arrow_picture`,
`ring_picture`, the `bumpy_sphere(1, 0, 0)` check (valid: 80 triangles on the unit sphere, one closed part). The harness
(`Cam`, `drag_line`, `screen_angle`, `surface_angle(_doc)`, `angle_run`, `ring_stats(_doc)`, `dome_layout_diff`,
`steady_fingerprint`; signatures take a cast closure or a parameterization where the plan wrote a document, and the
document and parameterization versions agree: `measure_e0_rings` prints 1.2018 / 1.2018). Baseline rows 1-6, the spike,
`wte_e0.exe`, the identity (25 / 25 ok) and sweep17 baselines (17 models), the v3 re-save manifest constant, e0.md with
tables, hardware, limits, verdict, C6 and the probe floor. The four passing tests and the ten ignored measurements.

## Numbers re-derived independently

1. **Row 1 (J1 / J2), my own code** (Python and numpy: the `uv_sphere` vertices rebuilt from `samples.rs`, my own
   ray-triangle hits along -Z on the 48-point line, the `from_surface` frame, a Rodrigues shortest arc for `moved_to`,
   and the screen angle of the up axis): faceted 8 x 6 **10.82 / 10.82**, smooth 8 x 6 **0.72 / 8.94**, control
   `uv_sphere(64, 32)` **0.98 / 8.36**: the same as e0.md to two decimals.
2. **Row 3 (a loop of 5 `moved_to` drags)**, same code on `uv_sphere(64, 32)`: **0.29280 rad** (20-degree pentagon)
   and **1.20450 rad** (40 degrees), the same as e0.md to five decimals. They also equal the spherical excess of the
   geodesic pentagon (0.29280 / 1.20450): the old rule's leftover is the holonomy, as it should be, so S1's "old >= 2e-2"
   is safe by theory and not only by measurement.
3. **Row 5 (ring roundness)**: a temporary dump test (not committed) wrote the legacy layer's triangles (3D corners and
   layout corners) for five cases. My own point location (barycentric in the layout, no `surface_of`) gives **None at
   the pole 0.307 / 0.324 (mean 0.1831 / 0.2944)**, **None beside 0.040 / 0.037**, **Welded tip 1.859 / 1.673 (None
   38 / 32)**, identical to e0.md. Where the legacy layout overlaps itself (Welded beside: 20 samples with two 3D
   candidates; Separate Jump on beside: 3), the harness takes the place owner, as `stamp_wrap_surface` does, while my
   first-hit rule does not. With the rod's candidate taken, Separate Jump on beside is 0.827 / 0.902 against the
   harness's 0.820 / 0.902. The harness measures what it claims: where the picture really shows. A ring sample on the
   rod counts in the roundness, and that is the fault being measured.

## Measurements re-run (plan: three, compared within 2 %)

`measure_e0_drag_angles`, `_composition`, `_coarse_vertex`, `_probe`, `_base_fit`, `_rings`, `_legacy_beside`,
`_spike` and `_spike_tessellation`: every printed number equals e0.md (0 % difference; the code is deterministic).
That includes the spike's 0.2914 / 0.3130 pressed ring, 4.903 / 5.926 hw layout difference and 0.392 rod ink at
h/r 25, the probe's 8.44-degree tip and 3.24-degree side, and the C6 table. The times (row 6) were not re-measured: they
depend on the machine's load, and the gate re-takes them on an idle machine.

## Fixtures

Own soundness check (Python, positions welded by their exact printed bits): every `dome_antenna_with` variant at
(r, h) = (0.04, 0.3), (0.01, 1.0) (the plan's break attempt), (0.001, 0.001) (both clamps) and (0.5, 0.05) (the r clamp).
Parts / boundary loops: None 1 / 1, Welded 1 / 1, Separate 2 / 1, SeparateInHole 2 / 2. No non-manifold edge, no edge
used twice in one direction, every boundary vertex of degree 2, Euler characteristic 1 / 1 / 3 / 2 (a disc; a disc; a disc and a
closed rod; an annulus and a closed rod). UVs in two disjoint boxes (0.014-0.686 and 0.726-0.994) for the separate
parts. `normalize` drops no triangle in any variant. Smallest triangle areas: 9.8e-5 at the plan's size, 6.5e-6 at
(0.01, 1.0), 6.5e-8 at r = 0.001, still kept. `faceted` on a degenerate triangle keeps its normals (the builder's test
covers `[p, p, p]`; an exactly collinear one has a zero cross product and takes the same branch). Both pictures (arrow up,
ring 0.6-0.8 with a top tick) are as specified.

## Limits against rule 4.1

Every frozen limit was compared with the plan's proposal and the old-path numbers.

- S1 `steady_probe_drops_an_antenna_hit` 3 -> 4.5 degrees: exactly +50 % (rule 2), old 90 >= 2 x 4.5. Allowed; the
  main session has since adopted 4.5.
- S1 compose: old >= 2e-2 rad (stricter than 2L = 2e-5), measured 0.2928. S1 averages facets: factor 0.5 kept.
- S2 separate antenna: old dome coverage 0.000 <= 0.05. S2 round ring: see finding 4.
- S3 ring: old >= 2 x (dome-only + 0.02) = 0.654 / 0.689, legacy 0.83-1.86 on every tip and side row. Layout difference:
  proposal kept, old 1.826 >> 0.06. Antenna ink: see finding 3.
- S4: limits as proposed; old centre steps 10.82 (ball) >= 4, 8.56 (rough) >= 6, 91.18 (corner) >= 4. The old-path
  threshold "2L" instead of the proposal's ">= 8" is what the plan's own text asks ("(>= 2 L after E0)").
- No limit for a new path was raised beyond +50 %, and no old-path assertion was made softer than rule 1, except as
  noted in findings 1, 3 and 4.

## Findings

1. **Minor, fixed in e0.md (decision open).** `steady_probe_on_a_smooth_ball_is_the_hit` was frozen as "bit-equal at
   64 points **seen head-on**", and its note said "plan". The plan names no view. A bit-equality limit is fixed by the
   plan and only the main session changes it (4.1 rule 4). The narrowing hides a real property of the plan's probe: at
   oblique smooth points the dead band is not taken (35 / 48 on the control line, the normal up to 1.22 degrees off
   `hit.normal`), so "a smooth surface behaves bit for bit as today" (3.2 step 6) holds only for head-on views. e0.md
   now marks the row "narrowed by E0, to be confirmed by the main session". Either the main session accepts head-on, or
   S1 makes the dead band hold obliquely (for example, a dead band scaled by the view's tilt, or rings laid in the
   tangent plane).
2. **Minor, noted in e0.md.** The S1 app test's old path ("`moved_to` turns >= 0.2 degree") is met on E0's Cube-edge
   line only by 0.44 degrees (2.2x). S1 drives its own path "across an edge of the Cube sample". If its old turn is
   under 0.2 there, rule 4.1.3 applies: make the path harder (for example, the arrow turned 30 degrees, as in the S6
   scenario). The limit must not move.
3. **Minor, for the main session (S3 is on hold).** `steady_the_antenna_shows_the_middle_of_the_picture`: E0 added
   "rod ink share < 0.98" to the old-path side. At h/r 25 the legacy share is 0.966: a shortfall of 0.034 against the
   allowed 0.02, only 1.7x rather than rule 1's 2x if the rule is read on the shortfall. The plan's own old-path claim,
   `lost_cut > 0` (0.0140 at h/r 25), carries the failure. At h/r 7.5 the share is 0.596, which is clear.
4. **Minor, accepted.** `steady_ring_is_round_separate_jump_off`'s old side was rewritten from "None >= 60 of 64" to
   "None + on the rod = 64 of 64". The legacy samples that are not None lie on the rod. The new form asserts exactly the
   plan's words "no ring on the dome at all", and with zero dome samples it is not softer. It is recorded in e0.md.
5. **Minor, builder caveat (outside the plan's fixtures).** `dome_antenna_with(Separate, r, h)` with `h` below the
   cap's rise inside the rod (`1 - sqrt(1 - r^2)`) lets the dome's pole poke through the rod's top: two intersecting
   parts. An example is r 0.5, h 0.05 (rise 0.134). At the plan's r = 0.04 the rise is 0.0008, under the clamp's
   0.001, so E0 is unaffected. S2 / S3 should keep `h` above the rise if they widen the rod (S3's 19 % / 21 % island
   needs r of about 0.18, rise 0.016).
6. **Not a bug: the link test.** `link::tests::an_own_write_is_used_up_when_seen_so_the_same_bytes_from_the_editor_are_reported`
   passed in my full run and **6 of 6** times alone, with G: still saturated. It fails only under heavier disk load (the
   250 ms window in which WTE's own write must settle). I made no change, as the brief says: it never failed
   repeatedly on an idle disk.

## Re-run results

- `cargo-gnu.cmd test --workspace --no-fail-fast` (f7f3df8): **1,970 passed / 1 failed (WA20) / 81 ignored**
  (wte_app 779 / 0 / 27, wte_core lib 1,133 / 1 / 54, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 26).
  That is the baseline 1,965 / 1 / 71 plus E0's 5 passing and 10 ignored tests. The build note's 1,969 / 2 counted the
  link flake.
- `cargo-gnu.cmd clippy --workspace --all-targets`: **0 warnings**.
- `cargo-gnu.cmd build --release -p wte_app`: OK. The exe SHA-256 is `29609c1ee9f5ab04ab91768bcefa0bbb93fa438c16d78c7dca81f43a3d979247`,
  the same as `wte_e0.exe`.
- After my edits (two notes only), nothing that is compiled changed.

Outputs: `target\wraplock\check_e0\` (the identity rerun and the base subset it was compared with). The scratch dumps
and scripts (`j1.py`, `rings.py`, `domes.py`, the stub runner check) stay in the session scratchpad.
