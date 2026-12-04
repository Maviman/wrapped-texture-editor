# Build note: smooth over facets (steady wrap; built by the main session, 2026-12-03)

Branch `stickers` (worktree `_stk`), on 71a6711 (S4c2). No workflow: the user asked the main session to build and test
the rest directly (2026-12-03). Their words:

> the goal/objective is to create an easier process of aligning and placing stickers onto a topology that might not be
> welcoming. the jaggedness most likely comes from the way the point on the model (which aligns the sticker) interacts
> with verticies or even points on a model, which should be fixed for smoother transitions and alignments.

and "the stopping point for you is the direct output of a better wrap function". Raw outputs: `target\wraplock\smooth\`
(scenarios, sweeps), exe `target\wraplock\bin\wte_smooth.exe` (SHA-256 1E5064C3...).

## Status: **done** (no tag, no merge; the user's hand tests owed)

1. **The diagnosis holds.** On a low-poly model the front's exact seed and the relaxation hinge whole facets round the
   facet under the anchor and tear at vertices, so between two drag positions the layout changed by whole facets where
   the point under the picture crossed a facet edge or a vertex (S4c's path: a picture point jumps by 0.13-0.25 hw
   between two drag positions on the faceted balls, by 0.146 hw for a 1e-3 hw move through a vertex). No levelling
   can hide that: it turns the whole picture rigidly.
2. **Built: the picture is laid on a smooth surface fitted round it** (`crates/wte_core/src/wrap_proxy.rs`), not on the
   facets; every facet takes the picture from the surface's point along the axis. The layout is a continuous function of
   the stamp's position: it no longer depends on which facet or vertex lies under the centre.
3. **Measured (E0's drags, 48 positions; step / drift in degrees, S4c's path in brackets):**

   | fixture | windowed mean up | whole picture | far points (-0.8 / +0.8 hw) | jump / hw | relaxed |
   |---|---|---|---|---|---|
   | faceted 8 x 6 ball | 0.60 / 1.80 (5.49 / 7.62) | 1.59 / 6.55 (6.53 / 5.07) | 3.55 / 8.60, 4.64 / 8.20 (6.38 / 13.24, 20.69 / 15.62) | 0.055 (0.166) | 0 (15) |
   | smooth 8 x 6 ball | 0.47 / 1.16 (4.55 / 9.85) | 1.60 / 6.04 (9.69 / 13.17) | 5.59 / 12.26, 5.63 / 8.94 (7.80 / 16.11, 36.79 / 21.33) | 0.055 (0.245) | 0 (21) |
   | faceted icosphere | 0.45 / 1.22 (8.21 / 6.24) | 1.76 / 9.19 (4.48 / 13.87) | 9.24 / 15.65, 9.57 / 9.57 (11.26 / 17.93, 13.62 / 16.47) | 0.048 (0.128) | 0 (48) |
   | control uv_sphere(64, 32) | 0.09 / 0.35 (0.51 / 0.63) | 1.33 / 7.70 (1.39 / 7.82) | 2.67 / 1.51, 2.52 / 2.12 (2.41 / 1.46, 2.00 / 2.17) | 0.038 (0.038) | 0 (48) |
   | rough field | 0.14 / 0.26 (1.97 / 2.71) | 0.10 / 0.17 (2.03 / 2.95) | 1.54 / 1.11, 1.68 / 1.35 (13.52 / 9.87, 12.52 / 11.96) | 0.006 (0.110) | 0 (48) |
   | cube edge, cube corner, faceted cylinders 8 / 12, smooth cylinder 64 | S4c's path, bit for bit | | | | |

   The whole picture's drift on the balls is the lock's: the picture's screen shape foreshortens towards the rim
   (S4c's control drifts alike, 7.82). The centre angle on the coarse balls (15.6 / 13.4 on the faceted ball, S4c 9.6)
   is the direction of the picture's up on the one facet under the centre: it changes by the facets' screen turn
   wherever the centre crosses a facet edge, however the picture lies; it is recorded, not a limit.
4. **Through a vertex** (200 positions 1e-3 hw apart, `smooth_surface_is_continuous_through_a_vertex`): the faceted
   icosphere 0.00007 hw / 0.00 degree per step, the rough field 0.0002 / 0.00, the faceted 8 x 6 ball 0.0059 hw /
   0.24 degree (S4c 0.146 hw / 2.59). The ball's residual is the levelling's (unlevelled: 0.0034 hw / 0.01 degree): its
   samples take the up of the facet they lie on.
5. **App and scenario**: `wrap_steady` (8 x 6 ball, 24-frame zigzag): the laid picture's mean up steps 0.96 / drifts
   0.95 degree (S4c2 6.19 / 4.01, the old rule 14.94 / 14.63); the ring round the antenna is round to 1e-4 (S4c2
   0.025) with its centre on the axis; the text over the raised island spreads 0.67 degree (1.15); cube edge, cube
   corner and the legacy shots equal S4c2's to the pixel. The 17-model sweep equals S4c2's except noisy400, which the
   smooth surface lays whole (shown 1.00, lost_cut 0, no seams, ink 1.21; S4c2: shown 0.76, lost_cut 24 %, 3224 seams,
   exit 2): the job passes now. The legacy identity sweep equals S4c2's (export_checks' fading toast differs, as it did
   for S4c2 against E0).

## What was built

| File | What |
|---|---|
| `wte_core/src/wrap_proxy.rs` (new) | child module `wrap_param::proxy`: `Proxy` (`fit`, `usable`, `developable`, `bend`, `lay`, `picture_at`), `ProxyLaid`, `orientation`, `fit_in`, `normal_curvature`, `wls`; constants `PROXY_RADIUS` 1.25, `PROXY_MIN_VERTS` 10, `STEEP_DEG` 60, `STEEP_SHARE` 0.03, `MAX_SLOPE` 2.0, `DEVELOPABLE_BEND` 0.05 |
| `wte_core/src/wrap_param.rs` | the fit before the turns (`proxy_fit`, with `base::smooth_normal` as the axis, the base fit's normal with a steady anchor); `finish_turn` lays turn 0 of a single open turn on it (`Layout::laid_over`), keeps an exact seed on a developable surface, presses steep facets, skips the hole offset, levels with the wide window; `SteadyInfo::smooth_surface`; test builds: `proxy_record` |
| `wte_core/src/wrap_base.rs` | `smooth_normal`; the levelling's `wide` window (`level_rho`, `level_samples`, `ViewLevel`, `Look::levelled`); test builds: `smooth_knob` (`set_proxy_off`, `set_keep_exact_off`, `set_old_window`) |
| `wte_core/src/wrap_relax.rs` | `Layout::laid` returns the smooth surface's stored triangles (`laid_over`) |
| `wte_core/src/wrap_steady_tests.rs` | `with_surface` / `wrap_mode_loop` (both paths); `s4b_rows` re-derived with the whole picture and the jump; `FIX_S4_LIMITS` / `FIX_S4_RECORDED` re-derived; tests that are about S4c's path itself run under `off`; five new tests (below); ignored `measure_smooth_surface_drags`, `measure_proxy_first_frames`, `diag_proxy_first_frames` |
| `wte_core/tests/end_to_end.rs` | the S4c2 checker's `steady_coverage_guard_in_the_release_build` (left uncommitted by that run), committed |
| `wte_app/src/tools/transform.rs` | `picture_look` also measures the whole picture's turn; `a_steady_drag_after_an_orbit_keeps_the_picture` records it (`FIX_S4_APP_LIMITS`); the zigzag test gives the steady stamp its view first (a steady stamp without one re-bases at its first press: the frame turns, the picture does not) |
| `ARCHITECTURE.md` | 1.6e, 2.1, 5 (`SteadyInfo`), 6.5a "Smooth over facets", 9.1, 9.2 |
| `HANDOFF.md`, `dist/HOW_TO_TEST.txt` (hand test 30), `docs/notes/wraplock/DESIGN.md` section 9 | |

**The rule** (production; release builds have no knob): for a steady stamp, before the turns are laid,

```text
fit = Proxy::fit(axis = smooth normal round the anchor point | the base fit's normal with a steady anchor)
use it for turn 0  iff  single open turn (no Overlap turns, no closed spine)
                   and  steep_share <= 0.03 and slope <= 2.0
                   and  not (bend <= 0.05 and the front's seed is exact)      (developable: keep the true development)
```

How it fits and lays: ARCHITECTURE 6.5a "Smooth over facets". In short: a robust quadric height field over the anchor
part's vertices (area seen along the axis x a smooth window, three Tukey rounds, fitted twice), the stamp's frame carried
onto its tangent plane along the lock's view, the picture laid by radial arc length (lengths from the centre kept; the
centre isometric), each facet's corners at the picture point of the surface straight along the axis, steep facets
pressed, levelled along the view over the picture's length.

## Fixes made while testing

1. **The other parts' sides** (an antenna that is a separate part, Jump on: ink 0.966 in `a_drag_over_an_antenna...`):
   their facets' side was seeded from an arbitrary facet. Now from the part's facet nearest the viewer along the axis.
2. **The fit mixed parts** (`steady_a_raised_plate`, plate 2 with Jump on: laid 6.7 % hw off): the body behind a raised
   plate is not the plate's surface. The fit takes the anchor's part only.
3. **Developable surfaces** (`smooth_surface_keeps_exact_developable_seeds`: the smooth 64-sided cylinder lost its exact
   seed at four of twelve positions): the quadric's height fit over a coarse cylinder's few far vertices (its two
   rings) bent by 0.05-0.10 along the axis. `bend` now takes the smaller principal curvature from the facets' normals
   (`normal_curvature`: their slopes fitted as an affine function of their centroids), exact for planes and cylinders
   however coarse. Every developable drag now equals S4c's bit for bit (cans and bottles keep the true development).
4. **The fit's window jumped** by a quarter where the tenth nearest vertex crossed its rim (it grew only while fewer
   than ten vertices were inside). It is now always at least 1.25 x the distance of the tenth nearest vertex
   (continuous). No measured row changed (the coarse fixtures were already grown; the fine ones never were).
5. **Tests that compared builds bit for bit** with legacy or with S4c's path were split: under `off` (S4c's path) they
   assert what they asserted; under production they assert the smooth surface's properties (`smooth_surface`, no hole
   offset, the picture within 0.05 hw of the legacy one on the raised plate, levelling acting or not). Thread-local
   knobs do not reach rayon's threads: the closures run on the pool are wrapped too.

## New tests

`smooth_surface_is_continuous_through_a_vertex` (`CONTINUITY_LIMITS`: measured x 1.15 rounded up; at most a fifth of
S4c's jump and whole-picture step), `smooth_surface_keeps_exact_developable_seeds` (S4c's numbers within 10 % + 0.05
degree, S4c's exact seed kept bit for bit), `smooth_surface_falls_back_at_sharp_features` (cube edge and corner: S4c's
build bit for bit; the faceted ball and the rough field: the smooth surface at every position; a picture wrapped far
round the smooth ball: S4c's path, a small one on it: the smooth surface), `smooth_surface_ignores_the_winding` (every
or every third triangle reversed, Jump off and on: the same picture points within 1e-3 hw; measured 5e-7),
`legacy_builds_never_use_the_smooth_surface`.

## Limits re-derived (the S4b rule: measured x 1.15 rounded up to 0.1; no regression against S4c's path otherwise)

- `s4b_rows`: two columns added (whole picture, jump); every row and number in the source with the measured values.
- `FIX_S4_LIMITS` (first frame after an orbit of 10 / 20 / 30 degrees, re-based lock): 0.1 / 0.1 on the balls, the
  icosphere, the control and the cube edge; 0.3 / 0.4 on the rough field, 0.9 / 0.7 for its 8 : 1 strip, 0.1 / 0.1 for
  the icosphere's strip. Measured within 0.06 degree on the balls (S4c's path 0.02-5.0). With the whole picture
  (`measure_proxy_first_frames`): within 0.65 degree at every row up to 30 degrees (the frame's-up lock 0.2-37).
- `FIX_S4_RECORDED` (45 degrees): five rows recorded (faceted ball 11.8 / 1.6: one press seen nearly edge-on;
  icosphere 2.4 / 1.6; control 1.6 / 1.8; the strips 1.5 / 0.9 and 3.7 / 3.2).
- `FIX_S4_APP_LIMITS` (app, orbit 0.6 rad and 0.3 up on the faceted 8 x 6 ball): centre 3.2, mean up 0.1, whole picture
  9.3 recorded. Measured: re-based 2.766 / 0.045 / 8.026, the frame's up 0.268 / 4.721 / 0.073.

## Known limits (open)

1. **The first frame after a large orbit.** At this app test's view the picture is strongly foreshortened (its right
   and up 127 degrees apart on the screen). The re-based lock keeps the picture's up on the screen (as the levelling
   measures it) but the turn in the surface is then loose: the right edge turns 14 degrees, the whole picture 8. The
   S4c2 decision (no trial build at the press) stands. A fix would solve the press's turn by laying the first frame
   once more (one extra parameterization at the press), or level by the whole picture's turn instead of its up.
2. **The levelling's samples take their facet's up**: on the coarsest ball a sample crossing a facet edge turns the
   picture by about 0.2 degree (under half a pixel on a 200-pixel sticker). Sampling the smooth surface's up instead
   would remove it.
3. **Where S4c's path stays**: box edges and corners (folded or cut as before), a picture wrapped far round (slope > 2:
   the 17-model sweep's large step-10 pictures), several turns, closed spines, Overlap. A coarse model's drag that
   passes from the smooth surface to S4c's path (a picture growing onto a sharp edge) switches layout at that frame.
4. **Lengths**: radial lengths from the centre are exact; across, a doubly curved surface stretches the picture as
   any flattening must (the panel's stretch line no longer shows on the balls: the radial layout stays under its
   threshold).

## Checks run

- `cargo test --workspace --no-fail-fast`: 2,078 passed / 1 failed (WA20, red before this work) / 124 ignored.
- `cargo clippy --workspace --all-targets`: 0 warnings (five fixed in `wrap_proxy.rs`, one in the S4c2 checker's
  end-to-end test).
- `cargo build --release -p wte_app`: OK, SHA-256 1E5064C36CE39EBCFA5AFF51E1E771DB65527A46B1CDBC68C317C8490EFB0A93.
- Release perf (`perf_steady`, `--ignored --test-threads=1`, idle): the perf list and the domes 35,598 ms steady
  against 37,344 ms legacy (0.953 x; S4c 0.973 x), every placement inside its limit (the closest 0.90 ms inside, WA7
  open_box); the slowest steady parameterization 100 ms (limit 200). ABeautifulGame's wrap_surface step: 21-28 ms per
  parameterization, as S4c2.
- Scenarios with the final exe: `smoke` ok (its shot equals S4c2's), `wrap_steady` ok (longest UI frame of the drag
  13.1 ms; S4c2's exe 12.7-47.3 ms on the same machine; one cold start after a build took 174 ms); its shots equal the
  earlier run's.
- Sweeps (with the exe before the last comment and clippy edits, which change no behaviour): 17 models
  (`target\wraplock\smooth\sweep17_steady`), identity legacy / steady (`identity_legacy`, `identity_steady`).

## Hand test 27 fix (2026-12-03, after the user's first hand tests)

The user's screenshots of hand test 27 (`target\wraplockin\t27_dome_antenna_joined.obj`, `sticker_target.png`, "Size
15 %"): on the joined antenna the rings ran up the rod's side as bands and tore when dragged; the panel showed the
legacy wrap's lines ("19 % of the laid picture fell where the surface overlaps another part", "Only 83 % of the
picture lies on the surface"). The separate antenna looked right.

Cause: "Size 15 %" is a half size of about 0.19 on this dome (the larger side over the model's diagonal, 2.58); every
test placed the ring at half 0.35. The base fit's RMS gate (`BASE_MAX_RMS` 0.15 r_f) is computed over the whole fit
set, and the rod's flat top faces the axis, so it is in that set; its share and its residual over `r_f` grow as the
picture shrinks. `measure_rings_by_size` (before the fix): RMS 0.08 at half 0.35 (case C, round), 0.19 at 0.25, 0.31
at 0.2, 0.49 at 0.175 and 0.15: refused, case A (the legacy collect and layout: up the rod, torn, flipped triangles),
on both rods, every aim, Jump on or off.

Fix (`wrap_base.rs`, `analyse`, `pressed_rms`): a fit refused on its RMS alone is taken when the RMS without the raised
parts the build presses (the accepted welded islands and the separate small parts of `projected_parts`) is within the
gate. The quadric itself was already right (Tukey's rounds leave the rod's top out: inliers 0.93-0.97). A box's edge
or corner has no such part, so it is refused as before (`smooth_surface_falls_back_at_sharp_features` still bit for
bit).

After the fix (`measure_rings_by_size`): half 0.15 to 0.35, both rods, tip / side / beside, from above and from 45
degrees, Jump off / on: case C (welded, separate with Jump) or D / B (separate without Jump), the rod pressed as one
island, rings at 0.8 hw round to 1e-4 and centred to 1e-4 hw, no seam, no flipped triangle. At 0.5 hw a ring round a
centre beside the rod runs over the pressed rod at the smaller sizes (the rod shows the picture's points under it).

Left (known limit, as build-S3.md's h 1.0 rod): a rod taller than the base fit's capsule reaches from where the
picture's centre lies (`BASE_HALF_LEN` 2 x the reach): at half 0.1 (about Size 8 %) round this 0.3 rod with the cursor
on its top there is no base below it: case A.

Tests: `steady_ring_is_round_at_smaller_sizes` (half 0.25 / 0.19 / 0.15, both rods, Jump off / on, the S3 aims; no case
A and `steady_ring_is_round_over_an_antenna`'s limits), the app's `a_small_picture_over_an_antenna_presses_it` (the
drags onto the rod's tip and side at half 0.19: base usable, one island, no seam, centre at the foot), ignored
`measure_rings_by_size`. Workspace 2,080 / 1 (WA20) / 125 ignored; clippy 0.

Hand test 27 retried by the user with 8e055bd (`target\wraplockin\wte_smooth.exe`): "works now" (2026-12-03).
