# How the wrap depends on the picture's centre point

Everything here comes from reading the code and ARCHITECTURE.md in `G:\software_projects\texture_wrapper_ap_stk` (branch `stickers` @ ef3fab4). I ran nothing. Statements marked **[inferred]** are my reasoning about geometry I did not run. Every line number refers to that worktree.

**Short answer:** the picture's centre (`Projector::origin`) is where the whole layout grows from. The anchor triangle is chosen there, and so is the spine direction. The spine (the centre line) is traced from there. Every vertex's coordinates come from its geodesic distance to that spine and its foot point on it. The seams, the exact region, the pins and the solve order all follow from the spine or from `g`. The owner test uses `g` too. Only the per-mesh weld, the reach sizes, the picture→(u,v) formula and the bake's raster steps do not depend on the centre. There is no seeding that does not use the centre.

---

## 1. Where the anchor (centre) lands on the surface

- **Where `origin` comes from:** the cursor ray's hit point. A new stamp uses `from_surface(hit.position, hit.normal, camera up)` (`wte_app/src/tools/stamp_place.rs:319-321`). A body drag uses `start.moved_to(hit.position, hit.normal)` (`wte_app/src/tools/transform.rs:362-365`), with the ray cast through the gizmo centre (`p.pos + d.grab`). So the picture centre is always the anchor.
- **`moved_to`** turns the frame by the shortest arc from the *drag-start* normal to the hit's interpolated shading normal (`stamp_bake.rs:203-214`; `Hit::normal` is the interpolated shading normal, `bvh.rs:35-37`). It is computed directly from the start of the drag, not accumulated along the drag path.
- **Anchor triangle** (`collect_grown`, `wrap_param.rs:2722-2770`):
  - spheres of `1e-3·diag·4^k` grow around `origin` until something is hit;
  - the candidates are the triangles within `off + ANCHOR_TIE (1e-4)·diag` of the nearest one (`:2742-2748`);
  - the one whose geometric normal faces `out` most wins, then the lowest id (`:2750-2766`).
  - ARCHITECTURE 6.5a step 2 (lines 4703-4710) and Round 9 T7 (4888-4893) describe the same.
- **Anchor point and frame** (`wrap_param_from`, `wrap_param.rs:2364-2392`):
  - point = the closest point on that triangle (`:2367`);
  - `nu` = the triangle's **flat geometric normal**, oriented like the shading normal (`:2381`);
  - `turn = from_rotation_arc(out, nu)` (`:2382`);
  - the spine direction `d` is `right_n` (or `up_n` when `hh > hw`), projected into the anchor triangle's plane (`:2385-2387`).
- **The patch also depends on the centre.**
  - Without Jump, the candidates are only the triangles reached from the anchor triangle over **welded** vertices, inside a sphere of radius `along_reach + stop` around `origin` (`:2783-2809`; radius `:2351-2354`). A separate (unwelded) part is never in the patch.
  - With Jump, the part closure starts at the anchor's part (`:2850-2853`).

## 2. Spine (centre line)

`trace_spine` (`wrap_param.rs:1762-2023`; ARCH 6.5a step 3, 4711-4718; T2 4912-4920; w1 4971-4979):

- Two traces start at the anchor point, one along `+d`, one along `-d`, and advance alternately, the shorter arc length first (`:1786, 1854-1858`).
- Each trace runs straight inside the current triangle's 2D development (`exit_of`, `:1671`). At an edge it crosses into the **most nearly coplanar neighbour**, keeping its angle to the edge. The oriented normal follows the hinge (`:1944-1972`).
- An exit within `SPINE_NUDGE` (1e-6) of a vertex is moved onto the edge interior (`:1939`).
- **Stops:** the along reach (`:1932`), a boundary edge (`reached_edge`, `:1980`), meeting itself (`enter_turn` with `closes_on`, `:1711, 1744, 1985-1987`), or passing beside itself (`:1810-1849`).
- **Strip seeds:** every crossed triangle is recorded with its exact development (corners, frame, normal, arc length `s`) (`:2005-2007`). These become the seeds (`:2448-2459`). The arc length along the spine **is** the picture's x (or y) coordinate.

## 3. Geodesic distance from the centre line (fast marching)

ARCH 4′ (4808-4821) and T4 (4924-4927); `Layout`, `wrap_param.rs:1003-1436`:

- **Seeds:** the key `g` = `SpineKey::dist` = `hypot(across, distance beyond the spine's along range)` (`:983-989, 1100`). Each seed also gets `foot` (its along coordinate, clamped to the range), `foot_c` and `side` (±1, or 0 on the spine) (`:1101-1103`).
- **Other vertices:** the fast-marching triangle update `relax::fmm_update_tau` (`wrap_relax.rs:176-189`) when it is causal, otherwise the edge update `g_v + |vw|`. `foot_c` is interpolated at `tau` (`wrap_param.rs:1406-1415`). `foot` and `side` are inherited from the producing vertex (`:1381-1384`).
- **Positions** come from rigid hinge unfolding (`hinge`, `:1144-1175`) with the consensus / one-front / never-fold rules (`add_cand`, `:1177-1276`).
- **Laid set:** a vertex is laid only while `g ≤ stop` (`:1341`). `stop = max(1.7 × bucketed across reach, across + (gutter+2)·texel)` (`stop_of`, `:423-428`). So the laid region is a **geodesic tube around the spine**.

## 4. Fermi layout (start of the solve)

`Layout::fermi` (`wrap_relax.rs:1045-1051`; ARCH T4 4930-4932):

- Each free wedge of a strip component starts at `e·foot_c + rot90(e)·side·sqrt(g² − out²)`, where `out` is how far `foot_c` lies beyond the spine's along range (`wrap_relax.rs:506-516`).
- Other components (jumped parts, parts without a strip) start from the seed instead.

## 5. Pins

`Layout::relax` (`wrap_relax.rs:371-731`):

- **Strip pins.** Every strip seed is pinned at its exact strip position, in the wedge of its strip triangle (`:382-394`). **The centre line is pinned exactly in ARAP.** ARCH 7′ (4850-4852) says the same.
- **Fallback pins.** A component with fewer than 3 pins pins its lowest-`g` triangle at its seed corners (`:496-504`).
- **Jumped parts.** The landing triangle is re-placed from the relaxed pose of its source vertex (`:483-494`).
- **Exact region (T5)** (`exact_region`, `:732-822`; ARCH 4934-4940):
  - a laid vertex qualifies when it has one wedge and all its laid triangles are isometric in the seed (`ISO_TOL` 2e-4);
  - it must be connected to a pinned strip seed through such vertices (flood from the strip pins, `:775-792`);
  - it is pinned at its seed position.
- **Developed exact region (w2):** `develop_exact` (`:834ff`) grows the region from those pins in lowest-`g` order, across flat vertices only (ARCH 5018-5030).
- **Pin check and fallback:** a component whose pins come out flipped, or whose free triangles' 95th-percentile area strain exceeds `EXACT_STRAIN`, falls back per component: first to the seed region only, then to the strip pins only (`:568-660`).
- **Solve order:** strip components first, then jumped parts in jump order, then the rest by lowest `g` (`:417-438`).
- **Solver:** ARAP only, with the area push (`relax_component_from`, `:1786ff`; ARCH 5031-5039).

## 6. Owner test (nearest the centre line along the surface)

- **Owner grid** (`OwnerGrid::build`, `wrap_relax.rs:2049ff`; ARCH T1 4941-4960; w2 4/5044-5050):
  - pass 1: per cell, the stored triangle covering the cell centre with the smallest `(g, triangle)` (`:2097`);
  - pass 2, only in "mixed" cells (several sheets or parts at several places): the smallest `(buried, g, triangle)`, where `buried` also includes "hidden along `out`" (`hidden_at`, `wrap_param.rs:3342`).
  - The grid is built from the per-corner `g` stored with each triangle (`corner_g`, `wrap_relax.rs:355-368`).
- **Bake** (`wrap_bake.rs:92-118`): a fragment is kept only if its 3D point lies within `OWNER_SAME (3) × cell diagonal × max(1, s, s_owner)` of the owner's point (`OwnerGrid::keeps`, `wrap_relax.rs:2599-2606`; ARCH 4961-4967).
- Where two surface places map to the same picture point, the one **geodesically nearer the spine** shows the picture.

## 7. Cut rules (`Layout::seams`, `wrap_relax.rs:1162-1522`; ARCH 6′ 4829-4849, T3 4921-4923, w1)

| Rule | What cuts | What it depends on |
|---|---|---|
| S1 ends meet (`closure_rules`, `:273-311`) | Closed spine: `foot` differs by more than `P/2`. Open spine: `foot` differs by more than `2·(g_a + |ab| + g_b)` and more than `3 × longest edge`, and the seed is torn across the edge | spine feet and `g` |
| S2 halves meet | ends on opposite `side`s, both `g > 3·edge`, seed torn | side and `g` |
| S3 | non-manifold edge or orientation flip in the laid set | laid set and orientation, both propagated from the strip |
| S4 cone (`:1221-1328`) | `|deficit| > 45°` **and** the net deficit within `0.1·across reach` above 45°; the strongest vertex cuts **along the steepest ascent of `g`** | which vertices are laid; the cut path follows `g` |
| S5 topology (`:1330-1510`) | dual spanning tree grown in `g` order **from the anchor triangle** (`:1398-1399`); the leftover handle edges are cut | anchor and `g` |

---

## 8. Your cases

### 8a. A dome with an antenna at the picture's centre, circular design **[inferred: not run]**

- **The anchor goes on the antenna.** The cursor ray hits the antenna, so `origin` lies on it and the anchor triangle is an antenna facet (`collect_grown` picks the nearest facet).
- **If the antenna is a separate, unwelded part** (common for kit-bashed models): without Jump small gaps the patch is **only the antenna** (`:2783-2809`) and the dome gets no picture at all. With Jump on, the dome comes in through the part closure, and the spine or front jumps onto it.
- **If the anchor is on the antenna tip** (out ≈ up, spine horizontal across the cap):
  - Both traces go across the cap, over the fold, **down opposite sides of the antenna** (the fold rule keeps the angle to the edge), then out across the dome in opposite directions.
  - The spine arc length is the picture coordinate, so the first `≈ H + r` of the picture on each side (antenna height plus radius) is used up on the antenna. The picture's centre disc is **stretched up the spike**.
  - Because the strip is pinned exactly, ARAP cannot undo this: on the dome, along the spine, picture radius R lands at dome distance **R − (H + r)** from the base.
  - Perpendicular to the spine, a dome vertex near the base gets its foot where the spine meets the dome (`foot ≈ ±(H+r)`) and `g ≈` its distance. Its Fermi position is `(±(H+r), d)`: the fronts from the two dome halves of the spine meet along the line through the base perpendicular to the spine.
  - Near the base, the feet differ by about `2(H+r)`, far more than `2(g_a+g_b+l3)`. The open-spine S1 rule cuts there wherever the seed is torn.
  - Expected result: the design's columns with |x| < H + r get no dome surface. A slot about **2(H + r) wide is cut out** of the design's middle, and the two halves are pushed outward.
  - **The ring shrinks and loses its roundness:** about `R − (H+r)` along the spine against about `sqrt(R² − (H+r)²)` across it.
- **If the anchor is on the antenna's side:**
  - out is horizontal. Either the spine runs round the antenna and meets itself after one circumference, so `period0` ≈ the circumference (`:2436`) and S1 cuts at `P/2`; the picture's width is then limited to the circumference, and its other axis runs as geodesic distance down the antenna and radially over the dome, roughly a polar unrolling.
  - Or the spine runs along the antenna, with the asymmetric version of the tip case: one half climbs to the tip and over, the other goes down to the base.
- **If the anchor is on the dome right beside the antenna** and the spine heads into it: only that half of the picture is shifted (by up to 2H). If the spine misses the antenna, the antenna's surface is laid as a flap at `g` = base distance + height, competing with the dome for the same picture cells.
  - On one welded sheet the cell is not "mixed", so the owner is simply the smaller `g`.
  - The cap's curvature (net deficit about 2π) passes the S4 test, so a cut runs from the strongest vertex up the `g` gradient to the laid set's boundary. Expect a slit or bare wedge radiating from the antenna.
- **In every case the geodesic distances are measured over the antenna's surface**, because the fast-marching front walks every welded triangle in the tube, the antenna's included.

### 8b. Centre on a sharp ridge, or on one coarse vertex of a low-poly ball **[inferred]**

- **Ridge:** the anchor point lies on the shared edge, so both facets tie on distance, and "faces `out` most" decides (`:2759`). The tie flips as the centre crosses the ridge. `turn` is a shortest arc onto that facet's normal.
  - With a symmetric shading normal the arc's axis is the ridge line, which keeps the spine's angle to the ridge, so **no twist** in the ideal case.
  - With an asymmetric shading normal, or a ridge that is not straight, there is a twist.
  - The spine across or along a fold is developed exactly (folds are developable). A spine running along the ridge stays within 1e-6 of vertices and edges (nudged, `:1939`), so which side it runs on is close to arbitrary.
- **One coarse vertex:**
  - All its facets tie at distance 0. The anchor is the facet facing `out` most, and `out` ≈ the vertex normal (smooth) or the last facet's normal (flat-shaded hit).
  - Each facet's frame is set **independently** by a shortest arc from `out`. Across the facets round a vertex, the mismatch between those frames, compared by unfolding across shared edges, adds up to that vertex's angle deficit δ. For example, an icosahedron vertex has δ = 60°, and a coarse UV sphere has several degrees per vertex.
  - Result: moving the anchor across facet edges near a vertex **jumps the picture's angle** by a share of δ.
  - The `-d` trace starts at the corner and leaves through whichever edge `exit_of` finds first (t ≈ 0). With a positive deficit the two halves of the spine are not collinear, so there is a **kink of up to δ at the centre**.
  - A spine passing on either side of a coarse vertex (any point along it) diverges by that vertex's δ. Small cursor moves change which side, so **the picture's far half swings**.
  - The strip is pinned exactly, so the relaxation keeps every one of these jumps.
- **Two more sources of "rotates on its own":**
  - `moved_to` (`stamp_bake.rs:203-214`): the frame is the shortest arc from the **drag-start** normal, not one carried along the drag path. The same spot reached by different drags can get a different angle, differing by the spherical excess of the normals.
  - `wrap_param` then adds a second shortest arc, from the hit normal onto the flat facet normal (`:2382`).

---

## 9. Which steps change when only the centre moves onto a raised or irregular feature

**These change:**
1. The candidate patch: sphere around `origin`, grown from the anchor over welded vertices; with Jump, the part closure starts at the anchor's part (`:2351, 2722-2865`).
2. The anchor triangle, the anchor point, `nu` and the frame turn (`:2364-2392, 2750-2766`).
3. The spine: start, direction, path, closure (`met_itself` / `passed`, period), `reached_edge`, spine jumps (`:1762-2023`).
4. The strip seeds and their exact developments (`:2448-2459`).
5. The front: `g`, `foot`, `foot_c`, `side`, positions, the laid set (`g ≤ stop`), front jumps (only inside the reach rectangle around the anchor) (`:1324-1434`).
6. The halo and tears: placed from the corner "nearest the spine" (`finish`, `:1448-1500`).
7. The early-out test for an exact seed, made over the reach rectangle centred on the anchor (`seed_is_exact`, `wrap_relax.rs:313-353`; `:2511`).
8. The seams S1-S5: feet, sides, `g`, the S4 ascent path, the S5 tree rooted at the anchor triangle.
9. The wedges and components, which follow the seams.
10. The exact and developed regions (flooded from the strip pins, in `g` order), the pin check and the per-component fallback.
11. The relaxation: strip pins, Fermi start, component order by `g`, jump re-placement.
12. The owner grid: `(buried, g, triangle)`, `hidden_at` along `out`, mixed-cell detection; and the bare-cell classification (`at_part`, `classify_bare`), which uses the anchor's part (`:2562-2577`).
13. All statistics (`size_stats`), including `room`, which uses the turned frame's across axis (`:2610-2627`).

**These do not change:**
- The welded mesh graph (`WrapMesh::build`, per mesh, `wrap_mesh.rs`).
- The reach buckets, `stop`, `needed_along` and the spine axis: they come only from `half_size`, `src_size`, `diag` and the texel maps (`reach_of` / `stop_of`, `:405-428`).
- The constants (`CONE_CUT_DEG`, `ISO_TOL`, `OWNER_SAME`, `TEAR_RATIO`, ...).
- The picture→(u,v) mapping `u = 0.5 + l.x/(2hw)`, `v = 0.5 − l.y/(2hh)` (`wrap_bake.rs:124-125, 348`): fixed, but `l = 0` is wherever the anchor is.
- The bake's rasterization, mip choice and compositing given a parameterization (`bake_wrapped`, `wrap_bake.rs:327ff`).
- The sticker margin: `bake_placement_of` scales `half_size` only, leaving the centre and rotation alone (`sticker/pipeline.rs:55-69`).

---

## 10. Per-stamp cache, reuse rule, jobs: what a new seeding costs

- **Cache** (`bakes.wrap_params: WrapCache`, `document.rs:124-162`):
  - one entry per stamp (`insert` replaces the stamp's old one), at most `WRAP_CACHE_SIZE` = 16 entries, least recently used dropped first (`document.rs:117, 146-152`);
  - not saved and not in snapshots (ARCH 2108-2112, 2238);
  - cleared when objects are shown or hidden (`document.rs:328`).
  - It is stored by `store_wrap_param` (`doc_stamps.rs:1601-1607`) and used in `bake_and_apply` (`:1206-1213`), `ensure_wrap_param` (`:1691-1717`) and the job (`stamp_job.rs:334-347, 389-402`).
- **Reuse rule** (`WrapParam::serves_with`, `wrap_param.rs:3739-3758`; ARCH 4798-4802):
  - same mesh `Arc` and tag;
  - **bit-equal `origin` and `rotation`**;
  - same Wrap options, spine axis, reach buckets, `stop` and (Overlap) `needed_along`.
  - So **every move or rotate builds a fresh parameterization.** Only a scale within the bucket (0-25 %), a tint, a flip or a text edit reuses one.
  - The welded graph (`WrapMeshCell`) is shared and built once per mesh (ARCH 2234-2238).
- **Job and Preview flow during a drag:**
  - In async mode (`set_defer_wrap_previews`, `io_flows.rs:775`), a Preview edit only marks the stamp as waiting.
  - `pump_wrap` (`wte_app/src/stamp_bakes.rs:194-247`) runs **one wrap job at a time**: the lowest waiting stamp's Preview job, made from the stamp **as it is now** (latest wins), or else a param-only job.
  - `apply_wrap_preview` applies the result or marks it Stale. A Stale output still fills the cache if it serves the current placement (ARCH 5113-5133).
  - The Final reuses the job's parameterization only if the placement is unchanged (`final_waits_for_wrap_job`, `stamp_bakes.rs:252-257`).
  - The selected stamp's outline needs a parameterization that serves its placement, so it lags during a drag (ARCH 7505-7518).
- **Recorded costs** (from the reports; old laptop, i7-9700K; I did not re-measure):

| Case | Time |
|---|---|
| sphere sample | 31-58 ms per parameterization, 70-90 % of it the owner grid (`docs/reports/ROUND9_GATE_REPORT.md:216`) |
| ABeautifulGame `workflow_path` "move" | param 191 ms, relax 157 ms (`:212`) |
| WA15 piece / board | 144 / 14 ms (`:208`) |
| ABeautifulGame Final, stable build | param 512 ms Jump off (`docs/reports/STABLE_GATE_REPORT.md:200`) |
| high_poly_sphere | about 3.0 s (`STABLE_GATE_REPORT.md:198`) |
| ABeautifulGame Jump on, round 9 | about 8 s (`ROUND9_GATE_REPORT.md:207`) |

The relaxation is 80-90 % of the time on heavy wraps. A reseeding scheme that does not depend on the centre still pays the whole pipeline at every new placement, unless reuse no longer needs bit-equal `origin` and `rotation`.

---

## What I could not establish

- No runs: the antenna, ridge and low-poly results above are reasoning from the code. In particular, I could not determine the exact ARAP outcome round the antenna base (slot width after the solve, whether S1 or S4 fires first, how much `lost_cut` or `beyond` the panel would report).
- Whether the user's models have the antenna as a separate part (no dome painted without Jump) or welded to the dome.
- Whether their meshes are flat- or smooth-shaded. This decides whether `out` itself jumps per facet (flat) or only `nu` does (smooth).
- How large the frame mismatch per edge crossing is on their actual low-poly mesh. I only argued the bound: it sums to the vertex's angle deficit.
- Whether any test or scenario covers a raised feature at the anchor. I did not search the wrap tests for one.