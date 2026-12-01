# Design: projection-first wrap ("Follow the footprint") and a screen-locked drag

Read-only work on `G:\software_projects\texture_wrapper_ap_stk`; nothing was built or run. I checked `stamp.rs:20-68`, `stamp_bake.rs:150-211` and `wrap_param.rs:2335-2400, 400-428, 3739-3758` against the reader reports and they match. Every threshold and cost below is a proposal, not a measurement.

## 1. Idea

A wrapped picture gets a **base frame** fitted to the whole area it covers, instead of to the triangle under its centre. Four parts follow from that:

- **F1 base frame + drag lock.** A robust fit of the footprint gives one normal and one base surface. The drag keeps the picture's on-screen angle.
- **F2 feature re-embedding.** Small raised islands (the antenna) are laid as if pressed flat onto the base surface, so the existing wrap sees "the dome without the antenna".
- **F3 projection gauge.** The spine direction is corrected so the seed's average orientation matches the projected layout.
- **F4 projection seed.** On rough, non-developable footprints the relaxation starts from the projected layout, and the centre line is no longer pinned.

Ask B is solved by F1+F2. Ask A is solved by F1+F3; F4 removes the remaining wobble on coarse meshes.

## 2. Data

- **`WrapOptions.base: WrapBase { Centre, Footprint }`** (`stamp.rs:62`), default `Centre`.
  - It is `Eq`, so it joins `p.wrap != self.options` in `serves_with` with no extra code.
  - Manifest key `wrap_base: "footprint"`, written only when set (WA13 pattern). `required_reader` returns 4 when set.
- **No stored angle or heading.** The quaternion stays the only orientation data, so there is no other format change.
- **`BaseFrame { o_star, n, right, up, quad: [f64; 3], sigma_h, ok }`** is computed inside the wrap and kept on `WrapParam` for the gizmo and stats. It is not saved.
- **New stats:** `base_ok`, `features` (island count), `gauge_deg`, `seed_kind` (spine or projected).

## 3. Algorithms

### F1a. Drag lock (app, `tools/transform.rs::dragged`, Wrap-mode stamps only)

`moved_to` stays untouched, so Project drags and `rotated_and_moved_to` are unchanged. A new `Projector::moved_locked(position, n, view_forward)` does:

- `u0` = the drag-start frame's up, `f` = camera forward.
- `up = normalize(u0 − f·(u0·n)/(f·n))`, `right = up × n`. This is the tangent direction that looks like `u0` on screen.
- Guard: if `|f·n| < 0.05`, use `u0` projected along `n`; if that is also degenerate, keep the previous frame.

Properties:
- It depends only on the drag start, the camera and `n`, so there are no facet-to-facet jumps (J1) and no drift (J2).
- Two drags under the same camera compose exactly, so nothing accumulates.
- It is singular only where the surface is seen edge-on. A world-up reference would be singular on the dome top (J7), which is the user's case.

Which `n` is used:
- `Centre`: `hit.normal`, as today.
- `Footprint`: `N_tool`, from 19 view rays (the cursor target plus rings of 6 and 12 at 0.45 and 0.85 of the picture's on-screen half size).
  - Drop a sample whose normal is more than max(2 × median, 15°) from the mean, or whose depth is more than 3 MAD off; re-average the rest.
  - Fewer than 7 kept samples falls back to `hit.normal`.
  - If the centre hit is an outlier (cursor over the antenna, J6), `origin` = the cursor ray cut with the inliers' plane. The origin may then be off the mesh, which text stamps already do.
- Cost is about 19 raycasts per frame, on the UI thread.

Placement and hover (`stamp_place.rs::projector`) use the same `n` rule for `Footprint`, so hover, click and drag agree.

### F1b. Base frame (core, new `wrap_base.rs`, called at the top of `wrap_param_from` when `base == Footprint`)

1. **Collect.** BVH query of a capsule: axis through `origin` along stored `out`, radius `r_f = 0.9·min(hw, hh)`, half length `2·max(hw, hh)`. Keep visible triangles with `n·out > 0`. This ignores connectivity, so a separate antenna part does not hide the dome.
2. **Fit.** Weighted robust least squares (Tukey, 3 rounds, weight = area) of a height field `z = a + bx + cy + dx² + exy + fy²` in the hint frame.
   - `N̄` = the fitted normal at the axis.
   - Re-collect once around `N̄` and refit. Two passes are fixed, so the result is deterministic (f64, serial, id order).
3. **Results.**
   - `O*` = the axis cut with the fitted surface S.
   - `right`/`up` = stored right projected onto the plane of `N̄`.
   - `sigma_h` = max(1.48 × MAD of heights, half a texel, 1e-4 × diag).
4. **`ok = false`** when any of these hold:
   - inlier area is under 50 % of the collected area;
   - inlier projected area is under 30 % of the disc;
   - RMS height is over `0.15·r_f` (cube edge or corner, a tube thinner than the picture, a thin part).
   - Then the whole build runs exactly as `Centre`.

### F2. Feature re-embedding

1. **Growth seed** = the inlier triangle nearest the axis (ties by height, then id), instead of "nearest `origin`". The patch grows from it as today (`collect_grown`).
2. **Feature vertex:** `|h| > max(4·sigma_h, 0.02·r_f)`. On a jagged surface `sigma_h` is large, so roughness is never a feature.
3. **Island** = a connected set of triangles touching feature vertices. It is re-embedded only if:
   - it has one boundary loop of non-feature vertices and disc topology;
   - its projected area is at most 20 % of the footprint.
   - Other islands are left as real geometry. That covers a wall at the picture's edge, an arch, and a cone the picture mostly covers, so WA23 keeps its cut.
4. **Virtual positions.** Island interior vertices get positions on S from a mean-value harmonic solve with the loop fixed. Triangles stay non-degenerate, with no zero-area walls.
5. **The patch carries a position accessor** that returns virtual positions for island vertices and mesh positions otherwise. Spine, front, seams, relax and owner grid run unchanged on it.
6. **Anchor** = the virtual triangle containing `O*`, with frame normal = S's normal there and `d` = base `right` (or `up`).
   - If `O*` falls in a real hole, the anchor is the closest patch point A. The layout is offset by A's projected coordinates, and the reach grows by that offset before bucketing.

Result:
- The dome is laid exactly as the dome-only model.
- The antenna shows the picture's central disc stretched over it, like a projection.
- A separate antenna part gets nothing unless Jump small gaps is on.

### F3. Projection gauge (only when `base.ok` and `seed_is_exact` is false)

1. After the front, take each laid cap vertex (slope under 60° on S, Gaussian window σ = 0.5·min(hw, hh) around `O*`).
   - `s_i` = its seed position.
   - `q_i = p_i·(1 + κ(p̂)²|p|²/6)`, where `p_i` is its projection along `N̄` and κ is S's normal curvature in that direction. This is the exponential map on S to third order.
2. `ψ = atan2(Σ w·(s×q), Σ w·(s·q))`.
3. If `|ψ| > 0.25°`, turn `d` by ψ and re-trace the spine and front. At most two re-traces.

A developable footprint has an exact seed and is never gauged, so that guarantee holds literally.

### F4. Projection seed (only when F3's conditions hold, the reach rectangle lies inside the cap, and the anchor component has no seam wedges)

In `Layout::relax` for that component:
- start from `q_i` instead of the Fermi layout;
- pin only the anchor triangle (rigidly fitted to its `q`), with no strip or exact-region pins;
- run the same ARAP solver with the area push;
- then rotate and translate the result by a windowed Procrustes fit onto `q`.

Other components and all other cases keep today's pins. The centre line no longer bends the layout at each coarse vertex (J5).

## 4. Guarantees of 6.5a

- **`Centre`** is bit-identical to today. All existing WA and w1 tests build with the default, so they do not move.
- **`Footprint`, developable surfaces:** exact; neither gauge nor F4 runs. On a facet-shaded developable mesh the frame normal becomes `N̄` instead of the facet normal, so the centre line can differ by a small angle from `Centre`.
- **Once/whole, seams S1-S5, cuts, Jump, Overlap:** the same code, running on virtual positions.
- **Stated changes:**
  - Inside a re-embedded island the picture is not isometric.
  - Under F4 the centre line is no longer pinned straight on non-developable footprints (6.5a step 7′).
  - The anchor is `O*`, not the nearest point (step 2).
- **Project mode:** bake and drag untouched.
- **Undo:** the same Preview/Final flow, one entry per drag.

## 5. Edge cases

| Case | Behaviour |
|---|---|
| Stamp straddling a sharp edge or corner | Fit fails, so it runs as `Centre`. The drag lock still applies. |
| Thin part | Back faces are filtered; the fit fails if the part is narrower than the picture, so it runs as `Centre`. |
| Near a hole or mesh border | Fit on what exists; fails below 30 % coverage. `O*` in a hole uses the offset anchor. |
| Very large picture on a ball | Fit fails or the picture is out of the cap, so the spine engine runs with F1-F3 only. Centre dependence remains there. |
| Feature on a cylinder or edge (knob on a bottle) | Not handled; the base is a height field over one plane. |
| Text stamps | Same path. `O*` replaces "nearest surface point" for the shifted origin. Curve-point drag untouched. |
| Sticker stamps | Same path. The style margin scales `half_size` only, so `r_f` uses the bake size. |
| 2D/UV mode | No change. |
| Project to Wrap toggle | Rotation not modified (WA10). The core refits from the facet-normal hint. |
| Circle at hw == hh | The spine-axis flip remains in the spine engine. It has no effect under F4. |

## 6. Tests

Core tests, in a new `wrap_footprint_tests.rs`:

| Test | Threshold |
|---|---|
| `fp_centre_base_is_bit_identical` | WA9/WA26-style hash over 6 meshes equals the pre-change hash |
| `fp_ring_round_an_antenna_is_round` | Lathe dome + antenna, welded, anchors at tip, side and beside. 64-point ring at 0.7·hw: roundness ≤ 3 %, bias ≤ 2 % against dome-only, no `None` |
| `fp_dome_layout_equals_dome_only` | Dome vertices beyond the base + 10 %: layout difference ≤ 1 % of hw |
| `fp_separate_antenna_still_paints_the_dome` | Jump off: dome coverage ≥ 0.95 of dome-only |
| `fp_cone_tip_and_cube_corner_keep_centre_behaviour` | `base_ok` false or no island; stats equal `Centre` |
| `fp_developable_is_exact` | Cylinder, `assert_wa1` limits; `gauge_deg == 0` |
| `fp_low_poly_ball_angle_is_stable` | Faceted `uv_sphere(8,6)`, 48 drag positions, picture angle at centre and at ±0.8·hw: step ≤ 2°, drift ≤ 3° (smooth control ≤ 1°) |
| `fp_rough_field_angle_is_stable` | `rough_field`: step ≤ 3°, drift ≤ 4° |
| `fp_riveted_plate_ink` | Ink 0.95-1.10, no seams |
| `perf_fp_parameterizations_within_200_ms` | WA7 mesh set with `Footprint`, best of five |

Other tests:
- **`stamp_bake`:** `moved_locked_keeps_the_screen_angle` (≤ 0.01° over 1,000 random normals) and `moved_locked_two_drags_compose` (≤ 1e-4 rad).
- **App:** `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball` (one history entry, gizmo within 3 px, no parameterization inside a frame).
- **Round trip:** `wrap_base` (WA13 pattern and `project_roundtrip`), and "an old file opens as `Centre`".

Scenario `wrap_lock_path`, shots:
- `lock_faceted_start`, `lock_faceted_mid`, `lock_faceted_end`: an arrow picture keeps pointing up on screen.
- `ring_on_antenna_tip`, `ring_beside_antenna`: an even round ring.
- `ring_centre_base`: the old look, for comparison.
- JSON asserts screen angle change ≤ 2° and ring roundness ≤ 3 %.

Gate: the identity sweep, the 17-model wrap sweep in both bases, and the round-9 timing lines.

## 7. Risks and weaknesses

- **The fit is a plane-like height field.** Tubes, edges and pictures that wrap past about 60° fall back to today's centre-based layout. There "under the centre" is the main surface, but a feature on such a shape is not fixed.
- **Island thresholds are heuristics.** A wrong classification either flattens something the user wanted wrapped or misses a low feature.
- **The position accessor touches every reader of triangle positions in the wrap.** That is mechanical, but it risks the bit-identity of `Centre`; the first test guards it.
- **Owner test on stretched island triangles** (`OwnerGrid::keeps`) is not traced. It may drop fragments on the antenna.
- **F4 changes ARAP's start and pins.** Convergence and time are unknown. It is discontinuous where a picture stops fitting in the cap.
- **Time.** F3 adds up to two spine and front passes. Several round-9 timing lines are already over their limits, so "no regression over 10 % against `Centre`" is the realistic bar.
- **Sweep outputs change** for any scenario that places a stamp with the new default.
- **The Rotation number in the panel** still measures against world +Y and still spins at a pole (J7). It is not fixed here.

## 8. Size

| Package | Content | Size |
|---|---|---|
| P1 | `moved_locked`, tool sampling, placement/hover, app tests | small |
| P2 | `WrapBase` option, format, panel checkbox, round trips | small |
| P3 | `wrap_base.rs` fit, growth seed, `O*` anchor with offset | medium |
| P4 | Islands, harmonic re-embedding, position accessor | large, highest risk |
| P5 | F3 gauge | small |
| P6 | F4 projection seed and Procrustes | medium |
| P7 | Scenario, sweeps, timing, ARCH 5.12 / 6.5a / 7 / 8.6 / 9, gate | medium |

Seven packages. P1 alone removes most of the self-rotation and can ship first. P6 can be dropped if the two angle-stability tests pass after P5.

## 9. Decisions for the user

1. **What "locked" means.** I recommend the picture keeps its angle on screen during a drag. The alternative is a fixed world direction, which spins on a dome top.
2. **Drag lock in Project mode too?** The default here is no, because of the "Project stays identical" constraint. I would say yes.
3. **Default for new wrapped stamps.** I recommend `Footprint` on, with old stamps staying `Centre` behind a checkbox. This changes the identity-sweep outputs for stamps placed by the tool.
4. **What a raised feature shows.** Options: the picture stretched over it (my default), left unpainted, or painted only with Jump for separate parts.
5. **Island limits.** 20 % of the footprint and 2 % height are my proposals. Should rivet-sized bumps count?
6. **Accept the time cost** of up to two extra spine passes, given the undecided round-9 speed lines?
7. **Build F4 now, or only if the angle tests fail after P5?**
8. **Fix the panel's Rotation reference at poles** in this work, or leave it?