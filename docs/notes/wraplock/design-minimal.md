# Minimal-risk design: "Steady wrap" (one per-stamp option, legacy path untouched)

Nothing was built or run. I checked these against the worktree `G:\software_projects\texture_wrapper_ap_stk`: `moved_to` / `from_surface` (`crates/wte_core/src/stamp_bake.rs:150-211`), `dragged` (`crates/wte_app/src/tools/transform.rs:358-372`), `wrap_param_from`, `collect_grown`, `reach_of` / `stop_of` and `serves_with` (`crates/wte_core/src/wrap_param.rs:405-428, 2335-2640, 2722-2810, 3739-3758`). All thresholds below are proposals to be measured.

## 1. Idea

One new bool, `WrapOptions.steady` (`crates/wte_core/src/stamp.rs:62`). It is off by `Default` and when loading old files, and on for stamps the tools create. With it off, every code path is today's, bit for bit. With it on, in Wrap mode only, three things change:

1. **Frame normal (ask A).** `out` becomes a robust average of the surface under the picture, not the one hit normal.
2. **Locked up (ask A).** The drag keeps the picture's angle to the camera-up reference that placement and the hover outline already use, instead of the shortest arc from the drag-start normal.
3. **Base anchor (ask B).** The layout is seeded from the base surface beside a small raised or sunken feature. The feature is left out of the layout and painted by straight projection.

A fourth, small step levels the relaxed layout to the frame, which removes the spine swing at coarse vertices (J5).

Project mode and the UV mode are not touched, drags included.

## 2. Data

- **`WrapOptions { jump_gaps, overlap, steady }`.** It joins the reuse key automatically, because `serves_with` compares `p.wrap`.
- **Manifest key `wrap_steady`**, written only when true (the WA13 pattern). `required_reader` returns 4 when `mode == Wrap && steady`. Format 4 is unreleased, so no version bump is needed.
- **`Drag` (transform.rs)** gains `lock: Option<Lock { theta0: f32, cam_up: Vec3, cam_fwd: Vec3 }>`, captured in `start()`. Nothing else is stored; the placement stays `origin + rotation`.
- **`WrapParam`** gains `anchor_local: [f64; 2]` and `level_deg: f32`, for diagnostics and tests.

## 3. Algorithm

### 3.1 `base_probe` (new `crates/wte_core/src/wrap_base.rs`, about 300 lines)

It is called with the centre O, an axis D (unit), the frame axes (right, up) and (hw, hh).

- **Rays.** One centre ray plus 7 elliptical rings of 12, at local `(f·hw·cos a, f·hh·sin a)` with f = 0.1, 0.2, 0.3, 0.4, 0.5, 0.65, 0.8. That is 85 rays. Each starts at `O + right·x + up·y + D·L` and runs along −D with L = 2·max(hw, hh). It uses the nearest hit, `Cull::None`, and skips hidden triangles.
- **Per sample.** Height `h_i = (P_i − O)·D`, hit normal `n_i`, hit triangle. Samples with `h_i < −L` (far behind) are dropped.
- **Normal.** `N1 = normalize(Σ n_i)`, then `w_i = max(0, n_i·N1 − 0.5)`, then `N = normalize(Σ w_i·n_i)`. Faces more than 60° off, such as the antenna's sides, get no vote. With fewer than 8 weighted samples the result is "none", and the caller uses the hit normal as today.
- **Base height.** Least-squares fit of `h = a + b·s²` over the samples of rings 0.1 to 0.5 with `n_i·D ≥ cos 40°`. One refit follows, without residuals above 3·rms. `τ = max(0.05·ρ, 3·rms)`, with ρ = min(hw, hh).
- **Irregular sample.** A miss, or `n_i·D < cos 40°`, or `|h_i − (a + b·s_i²)| > τ`.
- **Feature.** A connected cluster of irregular samples in the polar grid qualifies when all three hold:
  - it lies inside ring 0.5 with a fully regular ring outside it;
  - at least 75 % of the samples of rings 0.1 to 0.5 are regular;
  - its largest height residual is at least half the cluster's radius (tall or deep; shallow rivets stay wrapped as today, WA33).
- **Fallback.** If any test fails, the probe reports no feature and the wrap takes the legacy path.

### 3.2 Frame rule (`Projector::steady_frame`, stamp_bake.rs)

- **Reference.** `t = U − N·(U·N)` with U = camera up.
  - If `|t| < 0.05`, use `t = s·(F − N·(F·N))` with `s = sign(U·N)` and F = camera forward. This is the limit of `t/|t|` for viewer-facing normals, so it is continuous.
  - `ref(N) = t/|t|`.
- **Drag start.** `theta0` = signed angle about the stored `out` from `ref(out)` to the stamp's up.
- **Each frame.** Raycast as today, then `N = base_probe(hit.position, D = −prev N, …).normal`, two iterations, the first with D = −hit.normal. Then `up = rot(N, theta0)·ref(N)`, `right = up × N`, `rotation = from_mat3(right, up, N)`.
- **Properties.**
  - The angle depends only on the position and the camera. It does not depend on the path or on where the drag started, so it cannot accumulate over drags.
  - The only pole is at N ∥ camera up, which lies on the silhouette.
  - A facet crossing moves N by at most about 1/85 of the normal step per sample that crosses.
  - Dead-band: if N is within 0.5° of the hit normal, the hit normal is used. This is meant to keep smooth-surface results identical to today's.

### 3.3 Base anchor (`wrap_param_from`, steady only)

1. Run `base_probe(p.origin, D = −out, …)`. `out` is the stored frame and is never recomputed here.
2. **No feature:** `c = 0`, `p_seed = p`. This is the legacy seeding, unchanged.
3. **Feature under or near the centre:**
   - **Offset.** Pick the smallest across-spine offset `c⊥ ∈ {0, +0.1, −0.1, +0.2, …, ±0.5}·ρ` whose line clears every feature cluster by one ring step, with a regular sample at that point.
   - **Anchor.** A = that sample's hit point, and `c` = its picture coordinates `((A−O)·right, (A−O)·up)`. Against the true surface distance the error is about `|c|³/(6R²)`, under 0.2 % of R for |c| ≤ 0.2 R.
   - **Mask.** F is the flood over welded vertices from the feature's hit triangles through triangles whose centroid lies inside the clear ring's cylinder and which are irregular by the 3.1 test. `collect_grown` gets `p_seed = { origin: A, ..p }`, `radius + |c|` and the mask; `in_sphere` returns `None` for F, as it does for hidden triangles.
   - **Seeds.** Strip corners get `+c` at `add_seed`. `SpineKey` gains `o = c` (across is measured from the line through c). The Fermi start (`wrap_relax.rs:506-516`) adds `c`. `stop += |c⊥|`.
   - **Everything else** (finish, seams, relax, owner grid, bake mapping) already works in picture coordinates centred on 0 and is unchanged.
4. **Fill.** F triangles are appended to the turn's stored triangles with projected corners `((P−O)·right, (P−O)·up)`, before `make_layer`.

The result: the dome is laid as a dome with a small hole, and the picture's (0,0) lies on the axis through O along `out`, whatever O's height.

- **Unwelded antenna, Jump off:** the patch grows from A, so it is the dome alone.
- **Unwelded antenna, Jump on:** the mask keeps the front off the antenna.

### 3.4 Levelling (after relax, before `make_layer`)

- **When.** Only when `stats.relaxed`, a single turn, and the spine is not closed.
- **Measure.** For each stored triangle that meets the picture, take the 3D direction of picture-x, project it onto the plane ⟂ `out`, and take its signed angle φ_t to `right`. φ̄ is the mean weighted by `area·max(0, n_t·out)`.
- **Apply.** If `0.25° < |φ̄|`, rotate every layout coordinate (tris, seam edges, `edge_pts`) about (0,0) by −φ̄. The rotation is clamped to `min(15°, asin(0.5·across_r/along_r))`.
- **Why it is safe.** The layout is rotated as a whole, so lengths and areas are unchanged. Exact seeds skip it. On a cylinder φ_t is 0 analytically.

### 3.5 Functions touched

| Area | Functions |
|---|---|
| Core, new | `wrap_base.rs` |
| Core, changed | `Projector::steady_frame`; `wrap_param_from`; `collect_grown` (mask); `SpineKey`; `Layout::fermi`; `stop`; manifest read/write; `required_reader` |
| App | `transform.rs` `start` / `dragged` (branch on `mode == Wrap && wrap.steady`, else `moved_to` verbatim); `StampTool::projector` (base normal, sets `steady`); `tool_options.rs` (checkbox) |
| Docs | ARCHITECTURE 5.12, 6.5a step 2 and a new step, 7, 8.6, 9; HANDOFF |

## 4. Guarantees

- **Project mode:** no code path changes, so pixels and drags are identical.
- **`steady = false`** (old files, every existing test, since `wrapped()` uses the default): bit-identical.
- **`steady = true`, no feature, exact seed:** bit-identical to off. This is a test.
- **Exact on developable surfaces:** kept, because of the exact-seed gate.
- **Once / whole, seams, Jump, Overlap:** rules unchanged.
- **Two deliberate changes to 6.5a:**
  - The anchor is no longer always the point nearest `origin`.
  - S4 no longer cuts at a skipped feature; the picture there is projected, not wrapped.
- **Undo:** unchanged. Previews per frame and one Final on release give one entry per drag.
- **Old files:** they open, and old wrapped stamps keep their look and their drag behaviour until the user ticks the box. The option is needed for exactly that.
- **Timing.**
  - Per drag frame: about 170 rays on the UI thread, expected well under 1 ms; to be measured.
  - Per parameterization: 85 rays plus one pass over the triangles.
  - The tube widens only when a feature is skipped, by at most 0.5·ρ.

## 5. Edge cases

- **Sharp straight edge:** N stays in the plane of the two face normals, so the anchor turn equals the hinge unfolding and there is no twist on crossing. The seed is exact, so there is no levelling.
- **Cube corner:** a jump of up to about 30° remains when the centre crosses an edge right at the corner. It decays with distance and comes from the corner's 90° deficit.
- **Thin part in front of a body, picture wider than the part:** the 75 % rule usually fails and the wrap is legacy. If it passes, the picture lands on the body behind. The checkbox is the way out.
- **Near a hole or mesh edge:** misses are dropped. The centre is regular, so the wrap is legacy.
- **Dent under the centre:** treated like the antenna (sunken feature).
- **Very large picture on a ball:** the outer samples graze and get no weight. The feature test uses only the inner half, and levelling is weighted by facing.
- **Feature wider than half the picture, or off in the outer half:** legacy behaviour (flap and cut). The look changes when a feature crosses the 0.5 ring.
- **Text:** same path. Long lines get a small levelling clamp, and the curve-point drag is untouched.
- **Sticker stamps:** same path. The probe uses the bake placement's half size.
- **UV mode:** unchanged.
- **Gizmo:** the handles stay at `origin` (the antenna tip) while the outline lies on the dome.

## 6. Tests

`rough_field`, `seam_cube` and `uv_sphere` exist. New builders: `lathe(profile, seg)` factored from `lathe_piece`, `dome_antenna(welded | separate | none)` and `faceted(mesh)`.

**Angle (ask A)**
- **`steady_drag_is_smooth_on_a_faceted_ball`** on `faceted(uv_sphere(8,6))` and `rough_field`, 48 steps along a diagonal screen line.
  - Twist beyond the shortest arc between consecutive frames: at most 3° per step.
  - At most 1.3 × the `uv_sphere(64,32)` value plus 1°.
  - The same path with `moved_to` must exceed 8°, which proves the test can see the fault.
- **`steady_drags_do_not_accumulate`:** four drags round a loop return the rotation within 0.1°.
- **`steady_picture_stays_level`:** over 24 positions, the laid picture's mean x direction against the frame is at most 2°, and at most 3° between neighbours.
- **`project_drag_is_unchanged`** and the existing `rotated_and_moved_to`.

**Centre (ask B)**
- **`steady_ring_is_round_over_an_antenna`:** three meshes × Jump off/on × anchors on the tip, the side and beside the base. 64 ring samples through `stamp_wrap_surface` at 0.5 and 0.8 of the half size.
  - Roundness (max − min)/mean at most the dome-only control + 0.02.
  - Radius bias at most 0.02.
  - No missing sample.
  - The legacy result must exceed 0.2.
- **`steady_dome_layout_equals_the_dome_alone`:** dome vertices outside the clear ring differ from the control by at most 0.01·hw (95th percentile) and 0.03·hw (max). `seams == 0`.
- **`steady_centre_moves_do_not_reshape`:** nine origins on and around the antenna. The ring centre follows the projected centre within 0.02·hw, and the angle changes by at most 2°.

**Guarantees**
- **`steady_equals_legacy_without_a_feature`:** bit-equal on the plane, cylinder and cube, i.e. the WA1 and WA5 cases with the flag on.
- **Flag-on variants** of WA23, WA33 and the 200 ms perf tests.
- **Round trip:** WA13 extended, plus a v3 file opening with the flag off.

**Scenario `wrap_steady`**
- Shots: faceted ball before, mid and after a drag (the panel angle and the on-screen angle are logged); dome and antenna with a ring picture at three centres; legacy against steady side by side.
- JSON: twist, roundness, one history entry.

## 7. Risks and weak points

- **J5 is damped, not removed.** The spine stays a pinned geodesic. When it flips sides of a coarse vertex, the layout's shape still changes; levelling only removes the average turn. A few degrees of local movement will remain on icosahedron-like meshes.
- **Screen lock means the on-surface angle changes as the surface turns away from the camera.** That is the definition. It would be wrong for a user who expects "carried along the surface".
- **The hole left by a skipped feature** may trigger S5 (topology cut) or uneven fronts behind it. I did not read S5 closely enough to rule it out; the `seams == 0` test decides.
- **Owner choice** between a projected cap and hidden dome under an unwelded antenna relies on the existing "buried" pass. Unverified.
- **Projected fill streaks** on steep feature sides for designs that are not uniform near the centre.
- **Identity sweep.** New stamps have the flag on. The dead-bands (0.5° normal, 0.25° levelling) are meant to keep the smooth-sphere scenarios identical, but that is unproven. If they do not, the `wrap_surface`, `export_flow` and `workflow_path` baselines need acceptance.
- **Thresholds** (40°, 75 %, 0.5 ring, τ) are guesses until measured on the user's models.

## 8. Size

Five packages, each with a builder and a checker, then a gate:

| Package | Content |
|---|---|
| S1 | `wrap_base` probe, frame rule, drag and place (app) |
| S2 | Base anchor, mask, offset seeds |
| S3 | Levelling, projected fill |
| S4 | Option: file key, `required_reader`, panel checkbox, ARCHITECTURE |
| S5 | Test meshes, tests, scenario, timing lines |

Roughly 900 lines of code and 1,200 lines of tests. S1 alone delivers most of ask A and can ship first.

## 9. Decisions for the user

1. **What "locked" means.** Upright relative to the screen, as when placing (recommended); carried along the surface; or world up. World up spins on a dome top.
2. **Scope.** Wrapped stamps only, with Project drags exactly as today (recommended), or lock Project drags too.
3. **Old wrapped stamps.** Keep their look, with a "Steady wrap" checkbox off for them and on for new stamps (recommended), or switch them on their next edit.
4. **The raised centre itself.** Paint it by straight projection (recommended), or leave it bare.
5. **Identity baselines.** Accept new baselines for the wrap scenarios if the dead-bands do not keep them identical.
6. **Panel Rotation number.** Leave it on world +Y (it is unstable when typed on a dome top), or move it to the screen reference later.
7. **Checkbox name.** "Steady wrap" or "Ignore bumps under the picture"; and whether one box may govern both the angle lock and the feature skipping (recommended: one).