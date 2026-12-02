# Build note: package S4b (main-session addition to STEADY_WRAP_PLAN: the lock's view stored with a steady stamp)

Branch `stickers` (worktree `_stk`), on 5551e34 (S4, status blocked). Binding inputs: the main session's S4b brief
(design points 1-3, the spike and its go condition), `steady_common.txt`, the S3 decisions file, `build-S4.md`
("Why the levelling does not reach them"), `build-S3.md`, `check-S3.md`, the plan's S1 / S4 / S5 sections and `e0.md`
section 5. Builds and tests used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`); the machine was loaded by
the user's own jobs (a first test build took 10.5 minutes). No timing was measured in this package. Raw outputs:
`target\wraplock\s4b\` (`measure_s4b.txt`: both measurements, the per-position detail included).

## Status

**Blocked: the spike does not meet its go condition, so S4b is not implemented** (no `Projector` field, no manifest
key, no app change, no ARCHITECTURE 5.12 / 6.5a / 7 contract change). The spike's prototypes stay in the tree as
**test-only** code (every S4b item is `#[cfg(test)]`; the non-test path of `wrap_param_from` is S4's, the frame's `up`
now read once at the top instead of in the levelling block), so the numbers below can be re-run:
`cargo test -p wte_core --lib measure_s4b_ -- --ignored --nocapture --test-threads=1`.

In one sentence: the carry (design point 2) does exactly what it promises (the centre's screen angle equals the lock on
every exact seed: the cube edge 2.14 -> 0.00), but the limits ask for the centre **and** the windowed mean to be steady
on facets, and on a faceted or coarse surface the difference between the two is a property of the laid picture's
shape, which no rigid turn (levelling, design point 3, or any other rule) changes; the measured difference alone puts
the faceted ball, the icosphere, the rough field and even the smooth control over their limits.

## What the spike built (test builds only)

| File | What |
|---|---|
| `wte_core/src/wrap_base.rs` | `oblique_axes` (design point 2: the frame's up carried onto the anchor plane along `v`, `u_a = u - v (u . n_a) / (v . n_a)`, the right when the up points along the view, `None` under `LOCK_MIN_FACING`), `view_screen`, `ViewTri`, `ViewLevel` (design point 3: a fixed grid of picture points, `LEVEL_GRID` 8 per window radius, window `LEVEL_WINDOW x` the smaller bucketed reach, picture-area weights x S4's fall-off x facing the view; the picture's up at each point through the layout's own picture -> surface map, seen in the plane perpendicular to `v`), `level_view` (S4's skip, ramp and clamp; the zeroing turn found by a Newton iteration because the screen is not conformal to the layout), `s4b_knob` (the view, which parts run, two spike variants) |
| `wte_core/src/wrap_param.rs` | `s4b_axes` and three `#[cfg(test)]` overrides in `wrap_param_from`: the anchor frame in both places it is made (the steady anchor's shift, the spine), the levelling's measure and turn |
| `wte_core/src/wrap_steady_tests.rs` | the harness: `mean_angles` (the new metric), `Unfold` (an exact facet unfolding: straight walks, the carried directions turned about each crossed edge), `carried_axes`, `floor_at`, `coarse_vertex_floor`, `s4b_drag_run` / `s4b_drag` (paths `Old`, `S4`, `Carry`, `S4b`, `Centre`, `All`), `coarse_vertex_rows_s4b`; ignored `measure_s4b_spike`, `measure_s4b_detail` |

The view `v` of each drag position is the position's ray direction (the drag's "release" at every position, as the app
would store it per Preview frame). Paths: **Old** = `moved_to` + legacy layout; **S4** = the steady path as committed
(probe, lock, steady layout, S4 levelling about `out`); **Carry** = S4 with design point 2 only; **S4b** = design
points 2 and 3; variants: **Centre** = S4b with a levelling window of 0.1 x the smaller reach (aims the levelling at the
centre), **All** = S4b levelling exact seeds too.

### Metrics

- frame, centre, -0.8 hw, +0.8 hw: as E0 / S4 (the frame's up on the screen; the laid picture's up at those points,
  from the surface point of the picture point to that of the point 0.05 hh higher). Step max / drift max over the 48
  positions, degrees.
- **mean up / mean x** (new): the circular mean over a grid of picture points (spacing 0.05 hw, 317 points) within
  0.5 hw of the centre, equal picture-area weights, of the laid picture's up direction (to the point 0.05 hh higher) and
  of its x direction (to the point 0.05 hw to the right) on the screen.
- **floor (exact unfolding)**: at each position the steady frame carried onto the facet under its origin along `v`
  (so its centre angle is exactly the lock's), the picture unfolded exactly over the facets by straight walks from the
  centre (the geodesic polar map: along -+right to -+0.8 hw; to every point of the mean grid), the carried up / right
  seen on the screen. It is what a flat picture with a perfect centre angle shows; it is not a bound for relaxed
  layouts (the smooth control's relaxed layout is smoother than it), but every exact seed of the steady path *is* such
  an unfolding (the spine-strip unfolding instead of the polar one: equal at the centre and along the spine, a few
  tenths of a degree apart in the mean, e.g. -21.56 against -20.75 at the ball's position 0).
- **D = centre - mean up** per position. A rigid turn of the layout moves the centre's and the window's angle on the
  screen by about the same amount (equal up to the screen's foreshortening), so **no levelling rule changes D**:
  max(centre step, mean step) >= (largest step of D) / 2 and max(centre drift, mean drift) >= (range of D) / 2 for any
  turn per position.

## Spike table (all rows, all metrics; step / drift in degrees over 48 positions)

| fixture | path | frame | centre | -0.8 hw | +0.8 hw | mean up | mean x | relaxed | levelled (max deg) |
|---|---|---|---|---|---|---|---|---|---|
| faceted uv_sphere(8, 6) | Old | 10.82 / 10.82 | 10.82 / 10.82 | 21.38 / 13.91 | 31.93 / 21.38 | 12.98 / 15.45 | 15.13 / 14.96 | 9 | 0 (0.00) |
| faceted uv_sphere(8, 6) | S4 | 0.00 / 0.00 | 15.60 / 13.44 | 6.38 / 17.17 | 22.01 / 19.30 | 5.77 / 5.50 | 9.02 / 18.62 | 15 | 0 (0.00) |
| faceted uv_sphere(8, 6) | S4 + carry only | 0.00 / 0.00 | 4.53 / 4.53 | 9.50 / 13.24 | 24.17 / 15.62 | 12.65 / 12.78 | 19.16 / 19.18 | 15 | 0 (0.00) |
| faceted uv_sphere(8, 6) | **S4b** | 0.00 / 0.00 | 9.64 / 9.64 | 6.38 / 13.24 | 20.69 / 15.62 | 5.49 / 7.62 | 9.29 / 9.31 | 15 | 6 (8.74) |
| faceted uv_sphere(8, 6) | floor (exact unfolding) | - | 0.00 / 0.00 | 9.50 / 13.24 | 20.87 / 10.98 | 6.19 / 9.54 | 7.22 / 13.14 | - | - |
| faceted uv_sphere(8, 6) | S4b, window 0.1 (variant) | 0.00 / 0.00 | 8.48 / 8.48 | 6.65 / 13.24 | 21.11 / 15.62 | 9.56 / 10.06 | 10.64 / 10.66 | 15 | 2 (7.64) |
| smooth uv_sphere(8, 6) | Old | 0.72 / 8.94 | 18.67 / 16.79 | 8.69 / 11.11 | 15.92 / 11.23 | 4.77 / 7.87 | 6.64 / 11.04 | 12 | 0 (0.00) |
| smooth uv_sphere(8, 6) | S4 | 0.00 / 0.00 | 18.24 / 16.69 | 8.80 / 20.39 | 20.55 / 19.79 | 4.83 / 8.57 | 8.15 / 20.42 | 18 | 0 (0.00) |
| smooth uv_sphere(8, 6) | S4 + carry only | 0.00 / 0.00 | 4.18 / 4.17 | 9.43 / 16.11 | 34.93 / 21.33 | 11.51 / 14.27 | 18.98 / 29.33 | 21 | 0 (0.00) |
| smooth uv_sphere(8, 6) | **S4b** | 0.00 / 0.00 | 12.85 / 8.89 | 7.80 / 16.11 | 36.79 / 21.33 | 4.55 / 9.85 | 15.34 / 21.59 | 21 | 7 (8.56) |
| smooth uv_sphere(8, 6) | floor (exact unfolding) | - | 0.00 / 0.00 | 8.87 / 16.11 | 34.93 / 21.33 | 5.75 / 8.23 | 6.49 / 10.54 | - | - |
| smooth uv_sphere(8, 6) | S4b, window 0.1 (variant) | 0.00 / 0.00 | 8.75 / 8.76 | 7.80 / 16.11 | 34.93 / 21.33 | 6.17 / 9.85 | 11.38 / 21.73 | 21 | 2 (8.42) |
| faceted icosphere | Old | 11.50 / 23.16 | 11.50 / 23.16 | 13.19 / 15.66 | 22.58 / 29.39 | 12.48 / 17.84 | 11.48 / 15.57 | 48 | 0 (0.00) |
| faceted icosphere | S4 | 0.00 / 0.00 | 8.41 / 8.10 | 5.79 / 18.83 | 22.53 / 12.50 | 7.20 / 5.31 | 6.50 / 29.61 | 48 | 0 (0.00) |
| faceted icosphere | S4 + carry only | 0.00 / 0.00 | 5.17 / 5.17 | 10.40 / 16.78 | 18.89 / 16.86 | 6.80 / 7.07 | 10.15 / 27.13 | 48 | 0 (0.00) |
| faceted icosphere | **S4b** | 0.00 / 0.00 | 5.56 / 3.86 | 11.26 / 17.93 | 13.62 / 16.47 | 8.21 / 6.24 | 4.31 / 27.67 | 48 | 28 (4.18) |
| faceted icosphere | floor (exact unfolding) | - | 0.00 / 0.00 | 10.40 / 16.78 | 18.89 / 16.86 | 6.79 / 5.25 | 10.70 / 29.74 | - | - |
| faceted icosphere | S4b, window 0.1 (variant) | 0.00 / 0.00 | 3.73 / 3.73 | 10.40 / 16.78 | 16.51 / 16.86 | 6.80 / 6.60 | 9.56 / 27.13 | 48 | 7 (4.03) |
| control uv_sphere(64, 32) | Old | 0.98 / 8.36 | 3.82 / 7.39 | 4.82 / 9.19 | 2.61 / 8.48 | 5.01 / 10.41 | 1.77 / 9.02 | 48 | 0 (0.00) |
| control uv_sphere(64, 32) | S4 | 0.00 / 0.00 | 2.94 / 2.55 | 2.41 / 1.52 | 2.05 / 2.62 | 0.44 / 0.72 | 3.02 / 17.44 | 48 | 0 (0.00) |
| control uv_sphere(64, 32) | S4 + carry only | 0.00 / 0.00 | 2.85 / 2.51 | 2.28 / 1.67 | 1.92 / 2.60 | 0.44 / 0.92 | 3.23 / 17.49 | 48 | 30 (2.11) |
| control uv_sphere(64, 32) | **S4b** | 0.00 / 0.00 | 3.09 / 2.66 | 2.41 / 1.46 | 2.00 / 2.17 | 0.51 / 0.63 | 2.87 / 16.98 | 48 | 31 (1.93) |
| control uv_sphere(64, 32) | floor (exact unfolding) | - | 0.00 / 0.00 | 4.13 / 2.73 | 3.73 / 3.78 | 3.08 / 2.41 | 6.33 / 15.79 | - | - |
| control uv_sphere(64, 32) | S4b, window 0.1 (variant) | 0.00 / 0.00 | 0.87 / 0.87 | 4.13 / 2.73 | 2.90 / 3.78 | 2.50 / 1.84 | 5.92 / 15.53 | 48 | 7 (1.01) |
| rough_field(24, 0.35, 7) | Old | 0.44 / 0.85 | 8.56 / 7.68 | 24.55 / 19.87 | 13.61 / 12.88 | 9.36 / 6.24 | 4.50 / 6.72 | 48 | 0 (0.00) |
| rough_field(24, 0.35, 7) | S4 | 0.00 / 0.00 | 8.02 / 8.27 | 23.59 / 21.07 | 13.94 / 12.99 | 8.54 / 5.93 | 3.98 / 4.26 | 48 | 5 (3.58) |
| rough_field(24, 0.35, 7) | S4 + carry only | 0.00 / 0.00 | 6.76 / 6.49 | 17.98 / 16.30 | 15.63 / 11.42 | 7.34 / 6.62 | 8.19 / 11.54 | 48 | 8 (6.14) |
| rough_field(24, 0.35, 7) | **S4b** | 0.00 / 0.00 | 4.79 / 4.95 | 13.52 / 9.87 | 12.52 / 11.96 | 1.97 / 2.71 | 5.38 / 7.36 | 48 | 37 (4.46) |
| rough_field(24, 0.35, 7) | floor (exact unfolding) | - | 0.00 / 0.00 | 17.98 / 24.32 | 11.58 / 22.25 | 11.63 / 9.73 | 12.37 / 13.99 | - | - |
| rough_field(24, 0.35, 7) | S4b, window 0.1 (variant) | 0.00 / 0.00 | 2.99 / 3.15 | 15.21 / 11.41 | 13.04 / 11.89 | 4.11 / 4.65 | 7.02 / 9.84 | 48 | 11 (2.72) |
| seam_cube(1.5) across an edge | Old | 0.44 / 0.44 | 0.44 / 0.44 | 0.44 / 0.44 | 0.44 / 0.44 | 0.04 / 0.44 | 2.60 / 25.66 | 25 | 0 (0.00) |
| seam_cube(1.5) across an edge | S4 | 0.00 / 0.00 | 2.14 / 2.14 | 2.14 / 2.16 | 2.37 / 1.95 | 2.18 / 2.07 | 5.56 / 25.01 | 25 | 0 (0.00) |
| seam_cube(1.5) across an edge | S4 + carry only | 0.00 / 0.00 | 0.00 / 0.00 | 0.39 / 0.39 | 0.44 / 0.44 | 0.38 / 0.20 | 2.60 / 25.01 | 25 | 0 (0.00) |
| seam_cube(1.5) across an edge | **S4b** | 0.00 / 0.00 | 0.00 / 0.00 | 0.39 / 0.39 | 0.44 / 0.44 | 0.38 / 0.20 | 2.60 / 25.01 | 25 | 0 (0.00) |
| seam_cube(1.5) across an edge | floor (exact unfolding) | - | 0.00 / 0.00 | 0.39 / 0.39 | 0.44 / 0.44 | 0.38 / 0.20 | 2.64 / 25.01 | - | - |
| seam_cube(1.5) round a corner | Old | 60.00 / 49.11 | 91.18 / 49.11 | 10.89 / 10.89 | 120.00 / 60.00 | 74.89 / 46.11 | 76.78 / 52.15 | 38 | 0 (0.00) |
| seam_cube(1.5) round a corner | S4 | 0.00 / 0.00 | 44.81 / 24.33 | 37.78 / 24.94 (3 missing) | 82.22 / 60.00 | 38.68 / 33.50 | 37.89 / 45.34 | 37 | 0 (0.00) |
| seam_cube(1.5) round a corner | S4 + carry only | 0.00 / 0.00 | 34.84 / 34.84 | 22.69 / 17.48 | 97.31 / 60.00 | 36.81 / 39.61 | 39.05 / 45.34 | 37 | 0 (0.00) |
| seam_cube(1.5) round a corner | **S4b** | 0.00 / 0.00 | 35.73 / 20.59 | 42.44 / 26.36 | 77.56 / 60.00 | 21.05 / 26.84 | 7.64 / 45.07 | 37 | 20 (14.83) |
| seam_cube(1.5) round a corner | floor (exact unfolding) | - | 0.00 / 0.00 | 22.69 / 17.48 | 97.31 / 60.00 | 44.36 / 26.05 | 44.72 / 45.36 | - | - |
| seam_cube(1.5) round a corner | S4b, window 0.1 (variant) | 0.00 / 0.00 | 20.44 / 19.84 | 36.88 / 20.80 | 83.12 / 60.00 | 21.71 / 36.15 | 22.58 / 45.34 | 37 | 6 (14.83) |

The variant **All** (S4b with exact seeds levelled too) equals S4b in every row and every digit: on an exact seed the
levelling window (half the smaller reach, 0.1 on the ball) lies on the anchor facet, where the carry makes the angle
exact, so the measured mean stays under `LEVEL_MIN_DEG` and nothing is turned.

### D = centre - mean up (the part no levelling changes)

| fixture | S4b: largest step / range | floor: largest step / range | so for any turn rule on these layouts: max(centre, mean) step / drift at least |
|---|---|---|---|
| faceted uv_sphere(8, 6) | 15.12 / 15.12 | 6.19 / 11.17 | 7.6 / 7.6 (exact unfolding: 3.1 / 5.6); limits 2 / 3 |
| smooth uv_sphere(8, 6) | 14.22 / 16.42 | 5.75 / 9.92 | 7.1 / 8.2 (2.9 / 5.0) |
| faceted icosphere | 6.80 / 12.50 | 6.79 / 9.00 | 3.4 / 6.3 (3.4 / 4.5); limits 2 / 3 |
| control uv_sphere(64, 32) | 2.96 / 2.96 | 3.08 / 3.08 | 1.5 / 1.5 (1.5 / 1.5); limits 1 / 1 |
| rough_field(24, 0.35, 7) | 6.66 / 9.05 | 11.63 / 13.46 | 3.3 / 4.5 (5.8 / 6.7); limits 3 / 4 |
| seam_cube(1.5) across an edge | 0.38 / 0.38 | 0.38 / 0.38 | 0.2 / 0.2; limit 2 (centre) |
| seam_cube(1.5) round a corner | 34.84 / 56.12 | 44.36 / 49.08 | 17.4 / 28.1 |

### Coarse vertex rows (rows left of the centre against right of it: centre row / half way up; degrees)

| fixture | old | S4 | S4 + carry only | **S4b** | floor (exact unfolding) |
|---|---|---|---|---|---|
| icosphere (smooth) | 8.55 / 8.55 | 8.55 / 8.55 | 8.56 / 8.56 | 8.57 / 8.57 (level -2.08) | 8.57 / 8.57 |
| faceted icosphere | 8.56 / 8.57 | 8.56 / 8.57 | 8.56 / 8.57 | 8.56 / 8.57 (level 0.00) | 8.57 / 8.57 |
| uv_sphere(8, 6) (smooth) | 9.18 / 8.66 | 9.19 / 8.65 | 9.17 / 8.67 | 9.20 / 8.65 (level 2.92) | 11.82 / 11.64 |
| faceted uv_sphere(8, 6) | 9.23 / 8.62 | 11.80 / 11.66 | 11.82 / 11.64 | 11.82 / 11.64 (level 0.00) | 11.82 / 11.64 |
| control uv_sphere(64, 32) | 0.56 / 0.89 | 0.56 / 0.65 | 0.56 / 0.65 | 0.56 / 0.65 (level 0.00) | 0.52 / 1.10 |

## The go condition against S4b

| Condition (brief) | S4b | Met |
|---|---|---|
| faceted ball: centre <= 2 / 3, mean <= 2 / 3 | centre 9.64 / 9.64, mean up 5.49 / 7.62 (mean x 9.29 / 9.31) | no |
| faceted icosphere: centre <= 2 / 3, mean <= 2 / 3 | centre 5.56 / 3.86, mean up 8.21 / 6.24 (mean x 4.31 / 27.67) | no |
| rough field: 3 / 4 | centre 4.79 / 4.95, mean up 1.97 / 2.71 (mean x 5.38 / 7.36) | centre no, mean up yes |
| smooth control: 1 / 1 | centre 3.09 / 2.66, mean up 0.51 / 0.63 (mean x 2.87 / 16.98) | centre no, mean up yes |
| Cube edge centre <= 2 | 0.00 / 0.00 | yes |
| old path >= 2 x the limit on the faceted ball's centre and mean | centre 10.82 >= 4; mean up 12.98 / 15.45 >= 4 / 6 | yes |

**The spike fails** (faceted ball and icosphere on both metrics; rough field and control on the centre). Per the brief:
status blocked, not implemented, S5 not built.

## Why (for the main session)

1. **The carry works as designed.** On every exact seed the laid picture's up at the centre shows exactly the lock's
   angle (the faceted ball's 33 exact positions all at the lock's -15.71 degrees; the cube edge's centre 2.14 -> 0.00,
   its means 2.18 / 2.07 -> 0.38 / 0.20). Alone it brings the centre's step down on every fixture (ball 15.60 -> 4.53,
   smooth 8 x 6 18.24 -> 4.18, icosphere 8.41 -> 5.17, rough 8.02 -> 6.76, corner 44.81 -> 34.84). What is left of the
   centre's step on the carry-only path comes from relaxed positions: the converged relaxation turns the layout near the
   centre by up to 4.5 degrees on the ball (position 22: -11.18 against -15.71) and the switch between an exact seed and a
   relaxed layout from one position to the next changes the layout's shape.
2. **The levelling does what it is told, and that hurts the centre.** It zeroes the windowed mean angle of relaxed
   layouts (rough field mean up 7.34 -> 1.97, control 0.44 -> 0.51, i.e. kept), but where the window's mean and the
   centre's angle differ it turns the centre away from the lock: on the ball position 47 is turned -8.74 degrees (centre
   -15.71 -> -25.35, the 9.64 step), position 22 -6.02. Aimed at the centre (window 0.1) it fixes the control's (0.87 /
   0.87) and the rough field's (2.99 / 3.15) centre and loses their means (2.50 / 1.84, 4.11 / 4.65).
3. **The trade-off is geometric (D).** A flat picture on facets shows a different up direction on the screen on each
   facet (each facet is seen at another tilt; the picture's up is carried across an edge by the turn about that edge, not
   by the view). So the centre's angle and the window's mean angle differ by D, which depends on where the picture lies
   on the facets and jumps when the facets under it change; a rigid turn moves both by about the same amount. The D
   table gives, from S4b's own layouts, the least max(centre, mean) that **any** levelling rule can reach: 7.6 / 7.6 on
   the ball, 3.4 / 6.3 on the icosphere, 3.3 / 4.5 on the rough field, 1.5 / 1.5 on the smooth control: every one over
   its limit. With exact unfoldings (the floor's layouts) the bound is 3.1 / 5.6 on the ball, 3.4 / 4.5 on the
   icosphere, 5.8 / 6.7 on the rough field, 1.5 / 1.5 on the control: also over. Only a layout of another shape (not a
   rigid turn) could change D, and a layout that keeps the up's screen angle at every point is a projection, not a wrap.
4. **What "an exact seed is never turned" means on the faceted balls.** 33 of the 8 x 6 ball's 48 positions are exact
   seeds. Their centre is the lock exactly (the carry), and their window's mean is the exact unfolding's: -21.56 at
   position 0, -14.88 at 15, -24.57 at 46 (`measure_s4b_detail`), a drift of 9.7 degrees among exact positions alone,
   which no levelling touches. The mean's drift limit (3) therefore cannot be met on the ball while exact seeds are kept;
   turning them instead (the variant All, with the window made to see past the anchor facet) would move their centres
   off the lock by the same D. (The smooth 8 x 6 ball has 27 exact positions on its line, not broken down here; the
   faceted icosphere has none: all 48 relaxed.)
5. **The smooth control's centre** steps about 3 degrees on every path that lays the picture flat (S4 2.94, carry 2.85,
   S4b 3.09, the floor's D 3.08): the centre metric reads one triangle's map (0.05 hh), and on a 64 x 32 ball seen up to
   48 degrees obliquely the up shown on neighbouring facets differs by about that much. The mean over the window is
   steady (0.51 / 0.63). The 1-degree centre limit is below what a piecewise-flat layout shows at a single point.
6. **mean x.** The brief names the mean of the picture's x axis; the lock keeps the picture's **up** on the screen (S1),
   and the x axis of a frame whose up is locked shows sheared by the surface's tilt: for a facet `z = -ax - by` seen
   along -z the locked frame's right shows at `atan(-ab / (1 + b^2))` from the screen's x axis (worked by hand for the
   smooth ball's line: -19.5 degrees at the start, 0 in the middle, -21.5 at the end). On the smooth control the mean x
   drifts 16.98 on S4b, 17.44 on S4, 15.79 on the floor, while the mean up drifts 0.63: that drift is the lock's own
   shear, not the layout's. The go decision therefore uses the mean of the **up** (as the centre and far-point metrics,
   which are all up); mean x is reported in every row (it fails too wherever the mean up does).
7. **Far points and the coarse vertex are geometric** (the floor): with a perfect centre angle the exact unfolding's
   far points step 9.50 / 20.87 on the faceted ball, 10.40 / 18.89 on the icosphere, 17.98 / 11.58 on the rough field,
   4.13 / 3.73 even on the control, 22.69 / 97.31 round the cube corner: a flat picture bends on the screen wherever it
   crosses a facet edge (the facets face the camera differently). A coarse vertex's angle defect is split between the
   two halves of the spine: the floor's rows differ 8.57 (icosphere), 11.82 / 11.64 (8 x 6 ball); S4b equals the floor
   on the faceted ones (8.56, 11.82) and is under it on the smooth 8 x 6 ball (9.20, relaxed).

### The far-point and coarse-vertex rows against the brief's no-regression check (new <= old path + 10 %)

Would have been recorded numbers, not limits, had S4b been built. S4b against the old path, step / drift:

| Row | old | S4b | old + 10 % | holds |
|---|---|---|---|---|
| faceted ball -0.8 / +0.8 hw | 21.38 / 13.91, 31.93 / 21.38 | 6.38 / 13.24, 20.69 / 15.62 | 23.52 / 15.30, 35.12 / 23.52 | yes |
| faceted icosphere -0.8 hw | 13.19 / 15.66 | 11.26 / **17.93** | 14.51 / 17.23 | no (drift) |
| faceted icosphere +0.8 hw | 22.58 / 29.39 | 13.62 / 16.47 | 24.84 / 32.33 | yes |
| rough field -0.8 / +0.8 hw | 24.55 / 19.87, 13.61 / 12.88 | 13.52 / 9.87, 12.52 / 11.96 | | yes |
| control -0.8 / +0.8 hw | 4.82 / 9.19, 2.61 / 8.48 | 2.41 / 1.46, 2.00 / 2.17 | | yes |
| cube edge -0.8 / +0.8 hw | 0.44 / 0.44 | 0.39 / 0.39, 0.44 / 0.44 | | yes |
| cube corner -0.8 hw | 10.89 / 10.89 | **42.44 / 26.36** | 11.98 / 11.98 | no (S4: 37.78 / 24.94; the floor 22.69 / 17.48) |
| cube corner +0.8 hw | 120.00 / 60.00 | 77.56 / 60.00 | | yes |
| coarse vertex, faceted 8 x 6 ball | 9.23 / 8.62 | **11.82 / 11.64** | 10.15 / 9.48 | no (S4: 11.80; the floor 11.82: the probe's frame on a tilted facet) |
| coarse vertex, the other three | 8.55-9.18 | 8.56-9.20 | | yes |

(The smooth 8 x 6 ball, not one of the brief's rows: +0.8 hw 36.79 / 21.33 against old 15.92 / 11.23; the carry-only
path's 34.93 equals the floor's: there the carry makes the position an exact unfolding.)

## Options for the main session (not decided here)

- **(a) The carry alone** (design point 2 without the levelling change): a pure gain at the centre on exact seeds (the
  cube edge 2.14 -> 0, the faceted ball 15.6 -> 4.5) for a stored view per stamp; the means get worse on the coarse
  balls (ball 5.77 -> 12.65), because S4's levelling hardly acts there. It needs its own limits.
- **(b) Choose one metric per surface kind**: the levelling aimed at the mean (S4b) meets the rough field's and the
  control's mean limits; aimed at the centre (window 0.1) it meets their centre limits; neither meets the faceted balls'
  limits on either metric (point 4).
- **(c) Limits from the floor**: the faceted ball's and icosphere's centre / mean and the far points kept as recorded
  numbers with a no-regression rule (as the brief planned for the far points and the coarse vertex), and the user told
  that on low-poly models a flat sticker must look different on each facet.

## Deviations and readings

1. **mean up for the go decision**, mean x reported (Why, point 6).
2. **The levelling's weight** per sample: picture area x S4's fall-off `(1 - (d / rho)^2)^2` (S4's continuity rule
   kept) x the triangle's facing of the view (S4's facing rule turned to `-v`); a sample off the laid surface or on a
   pressed or back-facing triangle is left out.
3. **The zeroing turn** is found by a Newton iteration (at most 16 steps, slope kept within 0.2 .. 5): the screen is
   not conformal to the layout, so the up's screen angle is not linear in the turn; the record measured after the turn
   is zero within the iteration's tolerance. S4's skip at `LEVEL_MIN_DEG`, its ramp and its clamp are applied to it.
4. **The window** is the design's "0.5 of the smaller half size" read as S4's `LEVEL_WINDOW x` the smaller bucketed
   reach (0.1 on the ball, against the metric's 0.5 hw = 0.2); the variant with 0.1 x shows the other end.
5. **v per drag position** = that position's ray direction (orthographic test cameras: the camera's forward). The
   brief's "None => v = out" did not have to be decided (not implemented); the spike's `S4` path is the committed S4.
6. **The floor's unfolding** is the geodesic polar map from the facet under the centre (straight walks), the exact
   seeds' is the spine-strip unfolding; they agree at the centre and on the spine and differ by tenths of a degree in the
   mean (point "Metrics").

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`): **2,045 passed / 1 failed (WA20) / 105
  ignored**: wte_app 788 / 0 / 28, wte_core lib 1,198 / 1 / 77, brush_tips 15, end_to_end 9, objects 8,
  project_roundtrip 27. WA20 fails with the same value (`cells 0.689751281166193..1.9861376786437033`). Against S4's
  2,045 / 1 / 103: the two new ignored measurements. (Run before the last edit, which rewrote four test-only conditions
  for clippy without changing their meaning: `!(a >= b)` -> `a.is_nan() || a < b`, a type alias.)
- **Clippy** `--workspace --all-targets`: **0 warnings** (after that edit; the first run flagged those four).
- **Release build** OK; SHA-256 `d0dd12d73cd7f02468302ad71ff40c6ec50be6234bdf986cd6c36d3f38205826` (differs from S4's
  `a0da5e70...`: the frame's `up` is read once at the top of `wrap_param_from`), copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s4b.exe`.
- **wrap_surface scenario** (`target\wraplock\s4b\scen\`, `scen_legacy\`): steady run ok; legacy run
  (`WTE_WRAP_LAYOUT=centre`) failed once on the load-dependent assert (6b) "the drag started 1 Preview jobs, 0 landed",
  exactly S4's flaky case (kept as `target\wraplock\s4b\wrap_surface_legacy_flaky\`), and passed on the rerun. Both
  runs' shots are **bit-identical to S4's** (`target\wraplock\s4\identity_steady\wrap_surface`,
  `identity_legacy_ws_rerun\wrap_surface`: all six PNGs), the saved `.wtep` differs only in `saved_unix`. Looked at
  `shot.png` (the cells picture wrapped on the sphere's right side, "WRAP AROUND" below it) and `shot_text.png` (the text
  arched along the sphere, "Steady wrap" ticked on it): they show what they claim. Production behaviour unchanged, as
  intended for a blocked package.
- **Audits**: `git diff 5551e34 -- wrap_tests.rs wrap_stable_tests.rs Cargo.toml Cargo.lock crates/wte_app` empty; the
  S2 / S3 / S4 tests unchanged; every edited file LF (`git ls-files --eol`, no CR byte); this note LF.

## Open issues

1. The decision above (a / b / c, or something else) is the main session's and the user's; S5 (B4) addresses none of
   points 3-5 (it is a different relaxation, still a flat picture on facets).
2. The S4 limit tests stay ignored with their frozen limits (`steady_drag_is_smooth_on_a_faceted_ball`,
   `steady_drag_across_a_cube_edge_and_corner`, `steady_centre_on_a_coarse_vertex`).
3. The switch between an exact seed and a relaxed layout from one drag position to the next changes the layout's shape
   (on the ball: D jumps 15.1 degrees between positions 46 and 47); a rule that keeps a drag on one kind of layout would
   remove that jump but not the facets' own D.
