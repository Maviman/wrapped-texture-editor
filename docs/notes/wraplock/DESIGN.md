# Wrapped stamps: keep the drag angle steady and stop the layout depending on the picture centre (recommended design)

All of this was read-only work in `G:\software_projects\texture_wrapper_ap_stk` (branch `stickers` @ ef3fab4). Nothing was built or run. Every angle size below comes from the readers' numpy model of the formulas, and every threshold is a proposal to be measured in package E0. I checked three of the judges' claims against the code:
- `HOLE_FILL = 8.0` is at `wrap_relax.rs:41` and is used at `:1377`.
- `stamp_place.rs:324-325` copies the tool's mode and Wrap options onto every placed stamp, Project stamps included.
- `required_reader` is at `project/save.rs:140`.

---

## 1. Cause

### Why the sticker turns by itself while it is dragged
- **No angle is stored.** A placement is `origin` plus a quaternion (`crates/wte_core/src/stamp.rs:21-47`). The panel's Rotation number is worked out afterwards, against world +Y (`crates/wte_app/src/panels/tool_options.rs:643-650`).
- **Every drag frame rebuilds the frame from the one normal under the cursor.** It calls `start.moved_to(hit.position, hit.normal)` (`crates/wte_app/src/tools/transform.rs:358-372`). `moved_to` turns the drag-start frame by the shortest arc from the start normal to the new one (`crates/wte_core/src/stamp_bake.rs:203-214`).
  - `hit.normal` is the shading normal of a single triangle (`bvh.rs:35-37, 599-618`). Nothing averages it.
  - On a low-poly or jagged mesh the normal jumps from facet to facet, so the angle jumps. Modelled sizes: 4-7° median and up to 26-39° on jagged facets 40-60° from where the drag started; 8-37° per step on a ring of low-poly facets.
  - Measured against the screen or world it also drifts on smooth surfaces: about 19° at 45°/45°.
  - The jumps grow the further the drag goes, and they add up over several drags.
- **Wrap mode adds three more turns.**
  1. A second shortest arc onto the anchor triangle's flat normal (`crates/wte_core/src/wrap_param.rs:2364-2387`).
  2. A tie-break for the anchor triangle on edges and vertices (`wrap_param.rs:2750-2766`).
  3. A pinned centre line (the "spine", `trace_spine`, `wrap_param.rs:1762-2023`; pins at `wrap_relax.rs:382-394`). Its far half swings by the vertex's angle deficit when the spine passes on the other side of a coarse vertex: about 6° on an 8×6 ball, 60° at an icosahedron corner.

### Why the centre matters
- **The picture centre is where the whole layout is grown from.** The anchor is the surface point nearest `origin`, and `origin` is the cursor hit (`wrap_param.rs:2364-2367`; `collect_grown`, `:2722-2810`).
- **Picture coordinates are distances measured along the surface from a spine through that point** (`wrap_bake.rs:124-125, 348-349`).
- **Seams, pins, solve order and the owner test all depend on that point** (`wrap_relax.rs:1162-1522, 2049ff`).
- **A circle centred on an antenna tip goes wrong.** The first H + r of the picture (antenna height plus radius) is spent climbing up and over the antenna, so:
  - a slot about 2(H + r) wide is cut out of the design's middle;
  - the ring shrinks and stops being round;
  - a cut radiates from the base.
- **If the antenna is a separate (unwelded) part and Jump small gaps is off, the dome gets nothing.** The patch only grows over welded vertices.
- **There is no option today to seed the layout anywhere other than the picture centre.**

---

## 2. Recommended design: "Steady wrap"

The base is the "projection" design (best by judge 1), cut down and given the judges' grafts:
- footprint's perspective-correct drag lock and origin drop;
- minimal's one-option scheme, its cheap levelling, and tests that must prove they can see the fault;
- re-embedding by moving positions in `Patch.pos`, not by adding virtual triangles;
- every size taken from the bucketed reach.

Projection's F3 gauge and F4 projection seed are dropped. Footprint's free solve becomes an optional package that is built only if the measurements call for it.

### 2.1 Data
- **`WrapOptions.steady: bool`** (`stamp.rs:62`).
  - `Default` is false, so old files, every existing test and the `wrapped()` helper (`wrap_tests.rs:55-60`) are bit-identical.
  - It joins the reuse key automatically, because `serves_with` compares `p.wrap` (`wrap_param.rs:3739-3758`).
- **The tools set `steady = true` only on stamps whose mode is Wrap,** at placement or when the mode is switched to Wrap.
  - Without that restriction, `stamp_place.rs:325` would copy the flag onto every new Project stamp and raise `required_reader` for plain projected projects (`save.rs:136-158`).
- **File format.**
  - Manifest key `wrap_steady`, written only when true (the WA13 pattern, `manifest.rs:359-362, 501-502`).
  - `required_reader` returns 4 when any stamp has `steady`, including one kept on a Project stamp after a mode switch.
  - Format 4 is not released yet (stickers is not landed), so no version bump is needed.
- **No stored angle.** The quaternion stays the only orientation data, so old files need no migration.
- **`WrapParam` gets diagnostic fields:** `base_ok`, `islands`, `island_tris`, `level_deg`, `anchor_shift`. Each also gets a matching `WrapStats` line.
- **`Drag` (transform.rs) gets drag state only:** `lock: Option<Lock { s: Vec2 }>`, the start frame's up direction in screen space. It is never saved.
- **An environment knob, `WTE_WRAP_LAYOUT=centre`,** forces `steady` off on new stamps so that the identity sweep can still be compared.

### 2.2 Algorithm

#### T: the drag keeps its screen angle (every wrapped stamp; Project untouched)
- **New function** `Projector::moved_locked(position, n, cam_right, cam_up, ray_dir)`, in `stamp_bake.rs`.
- **At press:** `s` = the start frame's up direction, projected into the view plane and normalised.
- **Each frame:**
  - `w = cam_right·s.x + cam_up·s.y`
  - `up' = w − v·(w·n)/(v·n)`, where `v` is the current ray direction. This is an oblique projection, so it stays exact under perspective.
  - `up = normalize(up')`, `right = up × n`.
- **Fallback:** if `|v·n| < 0.1` or `|up'| < 1e-4` (surface seen edge-on), keep the previous frame for that frame.
- **Properties:**
  - The angle depends only on the start frame, the camera and `n`.
  - There is no pole on a dome top.
  - Drags under the same camera compose, so nothing builds up over several drags.
  - It never reaches glam's arbitrary-axis branch for near-opposite normals.
- **Averaged normal `n` (`footprint_normal`, app):**
  - 19 rays parallel to the view: the target, plus rings of 6 and 12 at 0.45 and 0.85 of the picture's on-screen half size. Hidden triangles are skipped.
  - Drop any normal more than max(2 × median deviation, 15°) from the mean, and any depth more than 3 MAD off; re-average.
  - With fewer than 7 kept samples, use `hit.normal`.
  - Dead band: if the averaged normal is within 0.5° of `hit.normal`, use `hit.normal`, so smooth surfaces behave as today.
- **Origin drop:** when the centre hit is an outlier (the cursor is on the antenna's side), `origin` = the hit dropped along the robust normal onto the inliers' fitted base. Aiming anywhere on a rod then centres the picture on its axis, within the rod's radius.
- **Gating:**
  - `moved_locked` is used when `mode == Wrap`.
  - The averaged normal and the origin drop are used when `steady` is set.
  - Project drags keep `moved_to` verbatim. `rotated_and_moved_to` is unchanged.
- **Placement and hover** (`StampTool::projector`, `stamp_place.rs:315-339`) use the same averaged normal for steady stamps, so hover, click and drag agree.
- **Undo is unchanged:** Previews during the drag, one Final on release, one history entry.

#### B1: base frame (core, new `crates/wte_core/src/wrap_base.rs`; runs at the top of `wrap_param_from` only when `steady` is set)
1. **Collect.** `query_sphere_dist` (`bvh.rs:527`), filtered to a capsule around the axis through `origin` along the stored `out`.
   - Radius `r_f = 0.9·min(reach_w, reach_h)` and half length `2·max(…)`, all from the bucketed reach, not the raw `half_size`. This keeps reuse equal to a fresh build within a bucket.
   - Keep visible triangles with `n·out > 0`.
   - Connectivity is ignored, so an unwelded antenna does not hide the dome.
2. **Fit.** Robust weighted (Tukey, 3 rounds, weight = area) quadric height field in the hint frame; re-collect once around the fitted normal and refit.
   - Deterministic: f64, serial, triangle-id order.
   - Outputs: `N̄`, base point `O*` (the axis cut with the fitted surface), `sigma_h`.
3. **`base_ok = false`** when any of these hold:
   - inlier area < 50 % of the collected area;
   - projected inlier area < 30 % of the disc;
   - RMS height > 0.15·r_f.
   - A cube edge or corner, a tube thinner than the picture, a thin part or a very large picture on a ball all trip this.
   - Then the whole build runs the legacy anchor and layout, with only levelling (B3) added.

#### B2: raised or sunken islands, re-embedded onto the base surface
- **Island triangle tests.** A triangle is flagged by either:
  - the height test: a vertex with |h| > max(4·sigma_h, 0.02·r_f); or
  - the slope test: the triangle's normal is more than 60° from a blurred normal (hash grid, cell 0.5·m, `|N_s| ≥ 0.3`). A cube edge gives 45° and a corner 54.7°, so neither is flagged.
- **An island is re-embedded only if** it has one rim loop with disc topology and its projected area is ≤ 20 % of the footprint. Anything else (a wall, a ledge, a cone the picture mostly covers) stays real geometry, so WA23 keeps its cut.
- **Re-embedding:** island interior vertices are moved onto the fitted surface in `Patch.pos` only (`wrap_param.rs:447`; also `geo`, `min_edge`, `max_edge`), by a mean-value harmonic solve with the rim fixed.
  - Every triangle stays a real mesh triangle. This keeps the `Patch.tris` invariant ("Mesh triangle of each local triangle, ascending", `:443-444`).
  - Topology stays a disc, so there is no S5 hole cut.
  - The owner grid and the bake still use the real mesh corners (`wrap_relax.rs:1914-1915`, `wrap_bake.rs:113-115`).
- **Anchor and growth:**
  - The growth seed is the inlier triangle nearest the axis, not the one nearest `origin`.
  - The anchor is the point of the patch at `O*`, with the frame normal taken from the fitted surface.
  - If `O*` falls in a real hole, the anchor is the nearest patch point A. The seeds are offset by A's projected picture coordinates and the reach grows by that offset before bucketing.
- **An unwelded antenna is a separate part.** The patch grows from the base part, so the dome gets the full picture. With Jump on, the antenna is excluded from the front by the island flag.
- **Result:**
  - The dome is laid exactly like the dome-only model.
  - The antenna carries the small central piece of the picture pressed onto it (stretched like a projection).
  - The picture's (0,0) lies on the axis through `O*`, whatever height the centre is at.
- **The rest of the pipeline (spine, front, seams, relax, owner) runs unchanged** on the moved positions, so the 6.5a guarantees carry over rather than being re-proved.

#### B3: levelling (after relax, before `make_layer`; steady only; only when relaxed, one turn, spine not closed)
- **Measure:** for each stored triangle, φ_t = the signed angle between picture-x mapped to 3D and `right`, in the plane perpendicular to `out`.
- **Average:** φ̄ with the smooth window `w = area·max(0, n_t·out)·(1 − (d/ρ)²)²`, where ρ = 0.5·reach. The window keeps the angle continuous as triangles enter or leave.
- **Apply:** if |φ̄| > 0.25°, rotate the whole layout about (0,0) by −φ̄, clamped to min(15°, asin(0.5·across/along)).
- **Exactness:** it is a rigid rotation, so lengths and areas are unchanged. Exact seeds skip it.
- **What it does:** it removes the average spine swing (J5), but not the local wobble.

#### B4 (optional, go or no-go after E0 and S4): free solve, footprint's Part F
- ARAP with the exact-region pins flooded from the anchor triangle only, so developable surfaces stay exact.
- Then the windowed shortest-arc angle fit.
- Guard: fall back to the strip pins if more than 0.5 % of the area is flipped, or the p95 strain is above `EXACT_STRAIN`.
- Build it only if the measured wobble after levelling exceeds the EV5-type limits below.

### 2.3 Functions touched
| Area | Functions |
|---|---|
| Core, new | `wrap_base.rs` (capsule filter, fit, islands, harmonic embed); `Projector::moved_locked` |
| Core, changed | `wrap_param_from` (branch on `steady`); `collect_grown` (growth seed); the seed offset in `SpineKey` / Fermi (`wrap_relax.rs:506-516`, only for a hole anchor); levelling before `make_layer`; manifest read/write; `required_reader`; `stamp_floats` (no new floats) |
| App | `transform.rs` `start` / `dragged`; `StampTool::projector` and hover; the mode switch sets `steady`; `tool_options.rs` "Steady wrap" checkbox and stats lines |
| Docs | ARCHITECTURE 5.12 (drag rule), 6.5a step 2 plus the new base-surface step, 7 (manifest key), 8.6 (drag), 9 (tests); HANDOFF |

### 2.4 Old files, existing stamps, Project mode
- **Old files:** they open with `steady = false`. Stored pixels are kept, and a re-bake gives exactly today's layout.
  - They get the new drag lock the next time they are dragged (recommended; see decision 3). Dragging already re-bakes them.
  - Their layout changes only when the user ticks "Steady wrap".
- **New wrapped stamps:** `steady` is on.
- **Project mode:** bakes and drags are identical; no Project code path changes.
- **Text stamps:** they get T and B1-B3 (the origin drop replaces `place_anchor_at_centre`'s off-surface origin) but not B4, which would bow the baseline. The curve-point drag is untouched.
- **Sticker stamps:** same path. The probe uses the bake placement's size (`sticker/pipeline.rs:52-68`), bucketed.
- **2D/UV mode:** untouched.

---

## 3. How it is proved

Every new test must also show that the old path fails it, so each test can actually see the fault.

### 3.1 New builders
- `faceted(mesh)`: shading normals set to face normals.
- `lathe(profile, seg)`, factored out of `lathe_piece`.
- `dome_antenna(Welded | Separate | None)`: dome R = 1, antenna r = 0.04, H = 0.3.
- Reused: `rough_field`, `seam_cube`, `uv_sphere(64,32)` as the smooth control, `bumpy_sphere(1,…)` as an icosphere (check that its input is valid), `riveted_plate`, `cone_fan`.

### 3.2 Angle tests (ask A)
| Test | Threshold | Must fail on the old path |
|---|---|---|
| `moved_locked_keeps_the_screen_angle` | 1,000 random normals: screen angle within 1e-4 rad; silhouette fallback keeps the previous frame | — |
| `moved_locked_drags_compose` | a loop of 5 drags returns within 1e-5 rad | `moved_to` leaves the loop's solid angle |
| `steady_drag_is_smooth_on_a_faceted_ball` (`faceted(uv_sphere(8,6))`, `rough_field`; 48 positions on a diagonal screen line) | on-surface picture angle at the centre and at ±0.8·hw: step ≤ 2° (rough ≤ 3°); drift ≤ 3° (rough ≤ 4°); smooth control ≤ 1° | `moved_to` path step > 8° |
| `steady_centre_on_a_coarse_vertex` | rows left of the centre vs right of it ≤ 2° after levelling (B4 decides if this is not met) | — |
| app `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball` (Cube sample edge plus faceted ball, `ToolController` press/drag/release) | ≤ 0.1° on screen; one history entry; no parameterization built inside a frame; gizmo within 3 px of the target (no outlier) | — |

### 3.3 Centre tests (ask B)
| Test | Threshold | Must fail on the old path |
|---|---|---|
| `steady_ring_is_round_over_an_antenna`: 3 meshes × Jump off/on × anchors at the tip, side and beside; 64 samples at 0.5 and 0.8 of the half size via `stamp_wrap_surface` | roundness ≤ dome-only + 0.02; radius bias ≤ 0.02; no `None`; seams 0 | legacy roundness > 0.2 |
| `steady_dome_layout_equals_the_dome_alone` | dome vertices beyond base + 10 %: difference ≤ 0.01·hw at p95 and ≤ 0.03·hw max | — |
| `steady_separate_antenna_still_paints_the_dome` (Jump off) | dome coverage ≥ 0.95 of dome-only | legacy: dome without ink |
| `steady_centre_moves_do_not_reshape` (9 origins on and around the antenna) | ring centre within 0.02·hw of the dropped centre; angle ≤ 2° | — |
| `steady_cone_tip_and_cube_corner_keep_legacy_layout` | `base_ok` false or no island; stats equal legacy; WA23 limits hold | — |
| `steady_riveted_plate` (anchor on a rivet tip) | ink 0.95-1.10; rows within ±2° | — |
| `steady_ledge_is_not_an_island` | `islands == 0` | — |

### 3.4 Guarantee tests
- **`steady_equals_legacy_without_a_feature`:** plane, cylinder, cube edge and flat grid are bit-equal with the flag on and off (the WA1 and WA5 cases; WA1 truth 99.9 % within 2/255).
- **`steady_reuse_equals_fresh_within_the_bucket`:** the w1 pattern with the flag on.
- **Determinism:** serial equals parallel (the WA9/WA26 pattern) with the flag on.
- **Performance:** `perf_steady_parameterizations_within_200_ms` on the WA7 and check_a meshes, best of five.
- **Round trip:** the WA13 pattern for `wrap_steady`; `required_reader` = 4 when the flag is set, including on a Project stamp; frozen v1-v3 fixtures load with the flag off; a format-3 file reopens bit-identical.

### 3.5 Scenario `wrap_steady`
Off-screen and without focus, like the other `--screenshot` runs: only an exe built from current `stable`-based code, never an old exe.

- **Faceted ball** with an arrow sticker, drag zigzag: shots `steady_ball_start`, `steady_ball_mid`, `steady_ball_end`. The arrow must point the same way on screen. The JSON logs the screen angle per frame (limit ≤ 2°) and the panel angle.
- **Cube sample:** a 30° sticker dragged across an edge and round a corner (`steady_cube_edge`).
- **Dome + antenna** with a ring picture centred on the tip, the side and beside: `steady_ring_tip`, `steady_ring_side`, `steady_ring_beside`, plus `legacy_ring_tip` with the flag off for comparison. The JSON carries roundness (≤ 3 %) and one history entry per drag.

### 3.6 Existing tests: what changes and what must stay green
- **Expected to change, and why that is right:**
  - Identity-sweep files for scenarios that place new wrapped stamps (`wrap_surface`, `export_flow`, and `stamp` / `text` / `workflow_path` / `fuzz_path` run with `WTE_STAMP_MODE=wrap`). New stamps now get `steady`, and wrapped drags get the lock.
  - Plan: run the sweep once with `WTE_WRAP_LAYOUT=centre`, which must be identical to the baseline except for drag frames (the lock is ungated). Then accept the steady outputs as new baselines after reviewing the shots.
  - Step (6) of `wrap_surface` (the drag on the smooth sphere) may change the stored rotation. The dead band does not cover the lock itself.
- **Must stay green with no edits:**
  - every WA test and every w1/w2 test (they build with the default flag off);
  - `rotated_and_moved_to`, `projector_angle_matches_rotated`;
  - the gizmo outline centroid test (`gizmo.rs:350-351`);
  - `a_wrapped_stamp_drags_like_a_projected_one_and_keeps_its_mode` (check that it does not assert equality with `moved_to`; the judge says none does);
  - the `stamp_bakes.rs` job and Preview tests, round trips, control sweep, `a_wrap_never_enters_a_hidden_object`;
  - the 200 ms perf tests.
- **Stays red as before:** WA20 (a known red at P0).
- **17-model wrap sweep:** flag off must match today's; flag on gets no metric regression beyond noise, except on models with a detected island (which are reviewed by eye).

---

## 4. Risks and cost

### Risks
- **The island thresholds are heuristics** (20 %, 0.02·r_f, 4·sigma_h, 60°).
  - A wrong call either flattens something the user wanted wrapped or misses a low feature.
  - A feature crossing the size limit during a drag makes the look switch between "pressed flat" and legacy.
  - Measure on the user's real models.
- **Re-embedding stretches the antenna's triangles.** The mip and texel choice and `OwnerGrid::keeps` on strongly anisotropic island triangles were not traced (blur or dropped fragments are possible). A non-convex rim can fold; the owner grid resolves duplicates.
- **About 8 `mesh.tri_positions` reads in `wrap_param.rs`** (anchor, growth, hidden and owner checks) must be reviewed so they do not mix real and moved positions.
- **The quadric fit is plane-like.** Tubes, edges and pictures that wrap past about 60° fall back to the legacy layout. A knob on a bottle is not fixed.
- **Levelling removes the average swing only.** A few degrees of local wobble remain on icosahedron-like meshes unless B4 is built.
- **Screen lock means the on-surface angle changes as the surface turns away** from the camera during a long drag. That is the definition, but it is not "carried along the surface".
- **The origin drop moves the gizmo** off the cursor by up to the rod's radius when the cursor is on the antenna side.

### Cost (estimates)
- **Drag frame:** 19 rays on the UI thread. Expected well under 1 ms, but it must be measured on high_poly_sphere. Limit: drag frame ≤ Project + max(30 ms, 25 %).
- **Per parameterization:** one sphere query, a fit, a flood and a small harmonic solve. Target ≤ 10 % over legacy. The limits that still have room: ABeautifulGame Final 512 ms against 1.0 s; the 200 ms perf tests at 137.7 / 90.5 ms.
- **B4, if built:** 1.2-2× relax time, plus a second solve on fallback.
- **The reuse key is unchanged in kind.** Every move still builds a fresh parameterization, as today.

### Packages (builder plus checker each, then gate and critic)
| Package | Content | Size |
|---|---|---|
| E0 | builders, measuring harness, baseline J1-J6 numbers on the faceted ball, `rough_field` and dome+antenna; spike on re-embedding through `Patch.pos` | small |
| S1 | T (`moved_locked`, averaged normal, origin drop, placement and hover), the `steady` flag, manifest key, `required_reader`, panel checkbox, env knob, app tests. **Ships first; removes most of ask A.** | ~350 lines + tests |
| S2 | B1 base fit, growth seed, `O*` anchor, hole offset | ~400 lines |
| S3 | B2 islands and harmonic re-embedding (highest risk) | ~500 lines |
| S4 | B3 levelling | ~120 lines |
| S5 (optional) | B4 free solve, only if E0 or S4 numbers miss the limits | ~400 lines |
| S6 | scenario, sweeps, timing lines, ARCHITECTURE 5.12 / 6.5a / 7 / 8.6 / 9, HANDOFF, gate | medium |

Total: roughly 1,400 lines of code (1,800 with S5) and about 1,500 lines of tests.

---

## 5. Alternatives considered

- **Minimal as written** (ring-ray probe, a masked hole with projected fill, camera-up plus theta0).
  - Its probe aims along the hit normal, so a cursor on the antenna side probes sideways and falls back to the legacy layout. That is the user's exact case.
  - The masked hole gets an S5 cut on a finely meshed dome, because the hole is longer than `HOLE_FILL` (8 × the longest edge).
- **Projection as written** (adds the F3 gauge re-trace and the F4 projection seed without strip pins).
  - It solves the same problem with two mechanisms, up to two extra spine passes, and an ARAP start with unknown convergence. Levelling (with B4 as an option) is cheaper.
  - Its cursor-ray cut with the base plane lands behind the antenna (about hit height × tan(view angle)), not on its axis.
- **Footprint as written** (virtual cap triangles, free solve by default).
  - Virtual triangles break `Patch.tris`' "real mesh triangle" invariant, which storage and the bake rely on.
  - Its 0.35·m sphere never reaches the dome from a tall unwelded antenna's tip.
  - Its free solve costs 1.2-2× relax time on lines that already have little room.
- **Lock to world up (model up).** Simple, but it is undefined on a dome top, the user's case: the angle spins with tiny normal changes, the same fault the panel's Rotation field has.
- **Only fix the drag (S1 alone).** It fixes most of ask A for the price of one package, but leaves ask B (the antenna-centred circle) exactly as today.

---

## 6. Decisions for the user

1. **What "locked" means while you drag.**
   - (a) **The picture keeps pointing the same way as you see it on screen while you drag it** (recommended). Rotating the camera between drags does not turn it.
   - (b) It is carried along the surface as if slid by hand. That is today's rule, and it is what causes the turning on bumpy models.
   - (c) It points at a fixed direction of the model, such as "up". This breaks on the top of a dome, where "up" points straight out of the surface and the angle spins.
2. **Should plain (non-wrapped) projected stamps get the same steady drag?**
   - (a) **No, only wrapped stamps, as you asked** (recommended). Projected stamps behave exactly as today.
   - (b) Yes, both kinds. Projected stamps then also stop turning, but their drag behaviour changes.
3. **Wrapped stamps already in your saved projects.**
   - (a) **They keep their current look. They get the steady drag the next time you move them, and a "Steady wrap" checkbox (off for them) lets you switch each one to the new centre handling** (recommended).
   - (b) They keep the old behaviour entirely, including the drag, until you tick the box.
   - (c) They switch to the new behaviour automatically the next time they are edited.
4. **Option per stamp, or the new behaviour for everything?**
   - (a) **A per-stamp "Steady wrap" checkbox, on for every new wrapped stamp** (recommended). You can always go back to the old look for one stamp.
   - (b) No checkbox; new behaviour for all new stamps.
   - (c) Also add an "apply to all wrapped stamps" button for (a).
5. **What the raised bit under the centre (the antenna) shows.**
   - (a) **The middle of the picture pressed onto it, slightly stretched, like a sticker pushed over a bump** (recommended).
   - (b) Left unpainted.
6. **What counts as a "small raised bit".**
   - (a) **Fixed: up to about a fifth of the picture's area, and clearly taller or deeper than the surface's roughness** (recommended). Bigger features keep today's behaviour.
   - (b) A size slider in the panel.
7. **An antenna that is a separate part of the model (not joined to the dome), with "Jump small gaps" off.**
   - (a) **The picture goes onto the dome around it** (recommended, new).
   - (b) As today: the picture goes onto the antenna only.
8. **Sharp corners and very large pictures.** On a cube corner, on a thin tube or rod, or when a picture covers most of a ball, there is no clear "base surface". Planned behaviour:
   - (a) **Today's layout, but with the steady drag and the picture kept level on average** (recommended).
   - (b) Today's layout with no changes at all for those cases.
9. **The Rotation number in the panel.** It is measured against the model's "up" and spins on a dome top.
   - (a) **Leave it for now** (recommended; it is separate work).
   - (b) Measure it against the screen at the moment you select the stamp.
10. **Speed and test baselines.**
    - (a) **Accept up to about 10 % slower wrapping, and new reference pictures for the wrap test scenarios after review** (recommended).
    - (b) Also allow the optional "even layout" step (B4) if the measurements show leftover wobble. It costs up to about 1.5-2× wrap time on curved models.
11. **When it ships.**
    - (a) **Build it on the `stickers` branch and land it together with stickers (v0.4.0)** (recommended; the new file key then needs no format bump).
    - (b) Land stickers first and do this afterwards. The new key would then need format 5.
12. **Text stamps.**
    - (a) **Same steady drag and centre handling; the text line stays straight** (recommended).
    - (b) Leave text exactly as today.

---

## 7. Completeness critic: what the readers and designers did not establish

These must be checked when planning:

- **Nothing was run.** All angle sizes (J1-J6) are numpy models of the formulas. E0 must measure them on the faceted ball, `rough_field`, the Cube sample and dome+antenna before the thresholds are fixed.
- **The user's models are unknown:**
  - flat- or smooth-shaded (decides whether `out` itself jumps);
  - antenna welded or separate;
  - sizes.
  - Ask the user for one example model, or at least those facts.
- **Whether format-4 files from sticker hand-test builds already exist on the user's side.** The new key is ignored by older readers (no `deny_unknown_fields`), so an older stickers build opens a steady file silently with the old layout. Confirm this is acceptable.
- **The `required_reader` rule for options kept on a Project stamp** (`save.rs:136-138`) must cover `steady`. The mode switch must set the flag only for Wrap.
- **Every size in the new code must come from the bucketed reach** (`reach_of` / `stop_of`, `wrap_param.rs:405-428`), or WA11, WA27 and w1 reuse-equals-fresh break with the flag on.
- **The bake on re-embedded island triangles is untraced:** mip choice, texel stretch and `OwnerGrid::keeps` with real against moved positions. Also the roughly 8 `mesh.tri_positions` call sites in `wrap_param.rs`.
- **The harmonic embed on a non-convex rim** (fold risk), and whether S4 cone detection still fires correctly at the rim of a moved island.
- **The circle design at hw == hh flips its spine axis** after a slight non-uniform Shift-scale (`wrap_param.rs:405-421`). Not addressed; a tie-break rule in steady mode is worth considering.
- **J5 leftover after levelling is unknown.** S5 (B4) is a go or no-go on measured numbers, not a default.
- **Drag-frame cost of 19 rays on high_poly_sphere (55 MB) on the UI thread** is not measured. The sticker gate's "no frame over 50 ms" applies.
- **Gizmo position after the origin drop:** check the 3 px pointer test and the 0.25-width outline centroid test (`gizmo.rs:350-351`) on the antenna-side case.
- **The glam near-opposite `from_rotation_arc` branch** remains in `wrap_param_from`'s turn from `out` to `nu` when `out` is far from the anchor face (for example an off-surface text origin). Check how often it fires.
- **Not traced:** the text curve-point drag, companion and pen input paths (assumed to share the pointer path), and the sticker editor (no separate on-model path was found).
- **Hidden objects:** all new rays and queries must skip hidden triangles (ARCH 4683-4689), and the base fit must not see hidden parts.
- **The round-9 speed lines were never decided by the user.** The gate needs explicit limits for this work: proposed, ≤ 10 % over legacy plus the existing absolute lines that still pass.
- **Identity-sweep procedure:** confirm that `WTE_WRAP_LAYOUT=centre` keeps non-drag outputs bit-identical. The drag lock is ungated for wrapped stamps, so drag-step outputs will differ either way.
- **Process (CLAUDE.md):**
  - Only run new exes, which open without focus. Never start older exes.
  - No new crates.
  - Plan with Fable at medium effort; build, check and gate with Opus.
  - No merge until the user OKs it.
  - Push as it goes.
---

## 8. User decisions (2026-11-30)

Asked: 1 = (a) locked to the screen; 5 = (a) the picture pressed onto the raised bit; 3 = (a) old stamps keep their look,
get the steady drag, per-stamp "Steady wrap" checkbox (on for new wrapped stamps); 11 = (a) built on `stickers`, lands
with v0.4.0 (no format bump). Defaults taken (told to the user): 2a, 4a, 6a, 7a, 8a, 9a, 10a (B4 / S5 not built unless
the measurements need it and the user OKs it), 12a.

S3 decisions (main session, after E0's spike said "no-go as planned"; recorded by the S3 builder, build-S3.md):
- **Full smoothing** (asked, 2026-11-30): circles must come out round on domes with or without a raised bit. Steady
  builds run the relaxation to convergence (a relative-change stop with an iteration / CG cap); legacy keeps its 12
  iterations bit for bit; exact (developable) seeds still early-out. The user accepted about 2 x the wrap time on curved
  surfaces for steady stickers (told ~0.12 -> ~0.25 s on the test dome; the preview while dragging updates less often);
  the worst case capped at 2.5 x the legacy relax time. It applies to every steady build on a curved surface (a plain
  dome's pole too). Measured by S3: steady 0.93-1.35 x legacy over the perf list and the dome fixtures, 2.01 x on
  ABeautifulGame's hardest placement, worst relax phase 2.09 x (Anderson acceleration made the converged solve cheaper than E0's estimate).
- **Anchor off the island**: the anchor is the base (non-island) triangle nearest O*, with S2's hole-style offset; never
  a pressed triangle.
- **Pressed triangles are exempt from the bake's owner test** (plan 3.5 item 7; E0: a tall welded rod 0.39 -> 1.00 ink).
- **Limits** (replacing e0.md section 5 where they differ): ring roundness <= the converged same-mesh dome alone + 0.02 on
  48 / 64 / 96 segments, both frames, h / r 7.5 and 25; the dome layout against the converged dome alone p95 <= 0.05 hw,
  max <= 0.10 hw (old path >= 2 x); the plain dome's ring <= 0.05 on 48 / 64 / 96 segments and both frames (old path
  fails on 48: 0.31).
- **The hole case** (2026-12-01): in a steady build with a steady anchor the hole the axis runs through is filled for the
  S5 seam rule (steady-only; legacy untouched); `steady_hole_under_the_centre` limits: the ring's centre <= 0.04 hw at
  0.5 and 0.8, roundness <= the converged same-mesh dome alone + 0.05, `anchor_shift` within 10 %, the old side
  (offset off) >= 2 x the new limits; un-ignored.
- Every S3 comparison uses the same-mesh dome with the antenna hidden, relaxed the same way; plan 3.5 item 8 reads as
  "the part's triangles inside the capsule's feature set".
- **S4b, the lock's view** (main session, 2026-12-01, after S4 was blocked; build-S4b.md): a steady stamp stores the
  view of its lock (the click's ray or a drag's last frame, `Projector::lock_view`, manifest `wrap_view`); its layout
  carries the frame onto the anchor facet along it and levels the picture's mean up as seen along it. The spike missed
  the plan's 2-degree limits (on facets the centre and the windowed mean cannot both be steady); the main session adopted
  it as the best path against the old one (the mean up drifts 2-16 x less) with limits from what is reachable: the
  measured value + 15 % (rounded up to 0.1 degree) where the old path is at least 1.5 x it, else no regression; far
  points, the cube corner and coarse vertices recorded as geometric. S5 is not built; the user is told that on low-poly
  models a flat picture must look different on each facet.

- **After the S6 check and fixer (main session, 2026-12-02; the decision text, copied as given):**

```text
Main-session decisions after the S6 check / fixer (2026-12-02). Binding. Copy this text into docs/notes/wraplock/DESIGN.md
section 8 (main-session decisions) in the same commit as the code.

1. S4 fixer's lock deviation (30b9acb): CONFIRMED. A press on a steady stamp whose layout the cache holds locks the laid
   picture's look (Document::stamp_wrap_look) instead of the frame's up. It is what D1 and the user's request ("the angle
   stays locked as it moves") mean. Plan 3.1 is amended accordingly (say so in ARCHITECTURE where 3.1's rule is described).

2. Finding 1 of check-S6 (noisy400 turned 6-34 degrees on screen, coverage 0.78; high_poly_sphere seams): fix it with
   package S4c = the check's option (b):
   - The anchor frame is carried along the lock's view (S4b's anchor_axes / oblique_axes) ONLY when the resulting seed is
     exact (layout.seed_is_exact: the seed is kept as laid). When the carried seed is not exact, the seed is built again
     with the anchor frame by C8's shortest arc (from the probe's averaged normal onto the anchor facet, as for a steady
     stamp without a view), relaxed (converged, unchanged), and levelled ALONG THE VIEW as S4b levels (mean up seen along
     v, grid samples, 0.5 window, the same clamp). Exact carried seeds stay never turned (cube edge centre 0.00).
   - If the arc seed itself comes out exact, it must not be left with the arc's angle un-levelled: either level it by
     the same rigid turn (a rigid 2D turn of an exact development stays exact) or relax and level it; choose, test, note.
   - Cost: a second seed only when the carried seed is not exact. The relaxation runs once. Perf caps unchanged
     (perf_steady_overhead_within_the_cap, perf_steady_parameterizations_within_200_ms, ABeautifulGame Final <= 1.0 s line).
   - Deterministic, serial == parallel, reuse == fresh within a bucket; the stored view, manifest keys and reuse key
     unchanged; legacy / Project / old files bit-identical (identity sweep legacy run == E0 baseline as before).
   - The S4 fixer's Look (press keeps the laid picture) must keep working with arc-seeded layouts: its tests
     (fix_s4_*) and the app test a_steady_drag_after_an_orbit_keeps_the_picture stay green with their limits or better.
   - Remove the test knob seed_turn_knob or keep it test-only and inert; no release-build trace.

   Acceptance (measure everything; do not weaken a limit):
   a. steady_view_keeps_a_picture_upright_on_a_noisy_field: limit = mean up after levelling within 2.0 degrees of the
      screen's up at all nine points and covered >= 0.95 (today 7.16 / 4.36 red; the fixer's knob measured 1.32). Un-ignore it.
   b. S4b's frozen drag table (build-S4b.md "Final limits", s4b_rows): every bold limit still holds; every row that is a
      "no regression" check today still holds. Re-measure all rows and print old / S4b / S4c.
   c. noisy400 and high_poly_sphere turn bands (-8..8, the fixer's measurement): noisy400 covered >= 0.849 (the legacy band's
      low) at every turn and the screen turn after levelling reported per turn; high_poly_sphere seams / flipped within the
      no-view range (<= 126 / 62) - recorded as a known limit of converged relaxation on spiky surfaces (the user chose full
      smoothing).
   d. The 17-model sweep with Steady wrap on, read with the turn band as the noise (check-S6's table): no model outside the
      legacy layout's own turn band except high_poly_sphere's seams (known limit, recorded with numbers).
   e. wrap_steady scenario ok, every shot looked at; S3 ring/antenna limits unchanged (centre <= 0.04 hw etc.).

   Fallback, decided in advance: if (b) breaks a bold limit of b. that S4b holds today, build option (e) instead: lay with
   the carry first; only when the view levelling would CLAMP, build again with the shortest-arc seed and keep the build
   whose residual after levelling (mean up along v) is smaller (tie: the carry). Measure (e) on the same a.-e. If neither
   holds everything, choose the one that holds b. and a., report status "partial" with both tables; do not loosen limits.

3. check-S4 finding 2 (a cone tip's level_deg jumping 15-23 degrees between drag positions): ACCEPTED as a known limit
   (a picture centred on a cone's tip alternates between exact seeds and relaxed layouts clamped at 15). Re-measure after
   S4c and record the numbers; if S4c happens to reduce them, say so.

4. Observations 5 (the ball's 6.19 / 6.4 margin) and 6 (Rotation near the pole, plan D9): recorded, no change.

5. The user will be told: on low-poly models a flat picture must look different on each facet (far points wobble); spiky
   very dense surfaces may show small cuts with Steady wrap (full smoothing); a ±0.5 noise field shreds any picture.
```

  Outcome (S4c builder, build-S4c.md): option (b) was built and measured first; it broke two bold limits of S4b's
  frozen drag table that S4b holds (faceted 8 x 6 ball mean up step 7.39 against 6.4, rough field 2.52 against 2.3), so
  the pre-decided fallback, option (e), is what is built: the carry kept, laid again by the shortest arc only where the
  carried layout's view levelling clamps, the build with the smaller mean up left along the view kept (a tie: the
  carry). (e) holds a. (the noisy field: at most 0.14 degree left, covered 1.00) and b. (every bold limit and every
  no-regression row of the drag table and the coarse vertex rows); it does not hold everything: the cube corner's far
  point at -0.8 hw is missing at one position (a recorded row), the fixer of S4's first frame after a 45-degree orbit
  is over its limits on two rows, and c. / d. as in build-S4c.md. Status "partial"; the open items are listed in
  `S4C_OPEN` and checked red by the ignored `s4c_open_items_for_the_main_session`.

- **After check-S4c (main session, 2026-12-02; the decision text, copied as given; package S4c2):**

```text
Main-session decisions on check-S4c's open items (2026-12-02). Binding; newest, wins over steady_s4c_decision.txt where they differ.
Copy this text into docs/notes/wraplock/DESIGN.md section 8 in the same commit as the code.

Option (e) (224f055, check fixer 9594a3f) is confirmed as what ships, with ONE change and the rest recorded as known limits:

1. Coverage guard (check-S4c item ii): the shortest-arc build replaces the carried build only when BOTH (1) its residual mean
   up along the view is strictly smaller (as now) AND (2) its coverage of the picture (the same `covered` measure the tests
   and sweeps use, or the build's own equivalent that is available at that point) is not lower than the carried build's
   (arc >= carry, exact comparison; tie: the arc may be kept). Otherwise the carried build stays (S4b's behaviour).
   Deterministic, release has no knobs, reuse == fresh, serial == parallel; legacy / Project / old files unchanged.
   Expected: cube corner positions 19, 20, 26 keep the carry (no lost far point, no 7 % loss); noisy field and noisy400
   keep the arc where it covers as much (covered 1.00). Re-measure everything acceptance a.-e. of steady_s4c_decision.txt
   measured and print S4b / (e) / (e)+guard.

2. First frame after a 45-degree orbit (check-S4c item i): ACCEPTED as a known limit; the trial build at the press
   (measure_fix4c_first_frame_correction) is NOT built (it adds a parameterization to the press). The quarantined
   fix_s4 rows become recorded limits = their value under the final rule x 1.15 rounded up to 0.1, asserted (no row left
   out silently); every other fix_s4 row keeps its limit. Say so in the build note and ARCHITECTURE 9.1.

3. high_poly_sphere seams / flips (item iii) and the small band misses of the 17-model sweep (item iv: high_poly_sphere
   flips 3 / shown 0.9891, klein_bottle flips 3, Lantern flips 5, DamagedHelmet Jump-on seams 75; all S4b's values):
   ACCEPTED as known limits of converged relaxation (the user chose full smoothing). Recorded in the gate's known limits.
   noisy400 turns -6 / -4 (20.4 / 23.2 deg): known limit of a +-0.5 noise field.

4. S4C_OPEN and the red ignored s4c_open_items_for_the_main_session: resolved by 1.-3. Whatever remains open after the
   guard is either fixed by the guard (its rows assert their normal limits again) or a recorded limit per 2./3.; remove
   the quarantine mechanism (no test leaves rows out), so every test asserts what it prints. If the guard makes a row of
   S4b's frozen table or acceptance a. fail, report it with numbers (status partial), do not loosen.
```

  Outcome (S4c2 builder, build-S4c2.md): the coverage guard is built on option (e): the shortest arc's build replaces
  a clamped carried build only when it leaves the mean up strictly nearer the lock's and covers the picture's footprint
  at least as much (the clipped areas over the bucketed footprint, as an f32 like `WrapStats::covered`; a tie keeps the
  arc's). Two readings: the footprint instead of the picture's own rectangle (a reused parameterization must equal a
  fresh one within a reach bucket; the choice is the same as the picture's on the cube corner and the noisy field, it
  differs on noisy400 at the turns -8 / +8, where the arc is kept), and f32 shares (two full covers compare equal; f64
  sums differ by 1e-16). Round the cube corner the carry is kept at positions 19, 20 and 26 and 21 is laid again; the
  noisy field and noisy400 keep the arc (covered 1.00). S4b's drag table holds every row with no position missing
  (S4b / (e) / S4c2 printed); the two first-frame rows after a 45-degree orbit are recorded limits (3.1 / 2.3 and 4.5 /
  6.0, the values 2.631 / 1.960 and 3.882 / 5.166 x 1.15); `S4C_OPEN` and the ignored open-items test are removed. The
  17-model sweep (34 / 34 rows) and `wrap_steady` equal S4c's; the identity sweeps equal S4c's (legacy == E0 as before);
  the known limits are those of decision item 3.

## 9. Smooth over facets (2026-12-03)

The user, after evaluating the workflow-driven approach (2026-12-03): "instead of doing the workflows, you should build
the rest of the parts. you then test the entire addition for bugs, and fix it if nesesarry. the goal/objective is to
create an easier process of aligning and placing stickers onto a topology that might not be welcoming. the jaggedness
most likely comes from the way the point on the model (which aligns the sticker) interacts with verticies or even
points on a model, which should be fixed for smoother transitions and alignments." Then: "the stopping point for you
is the direct output of a better wrap function, as described before".

Decision (main session): this is the follow-up S4b's decision named ("a 'smooth over facets' wrap: lay on the smooth
base fit, project onto facets"). A steady single open turn is laid on a smooth surface fitted round the picture and
every facet takes the picture from it, so the layout no longer depends on the facet or vertex under the centre; S4c's
path stays where the smooth surface would be wrong (sharp features, a picture wrapped far round, several turns, closed
spines, Overlap) and where the surface is developable and the front's seed exact (the true development). S5 (free
solve) stays unbuilt. Built and tested by the main session without a workflow: `build-smooth.md` (numbers, fixes,
known limits); ARCHITECTURE 6.5a "Smooth over facets".
