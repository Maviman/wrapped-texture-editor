# Round 9 plan — Wrapped Texture Editor ("wrap: once, nothing lost — then fast")

Date: 2026-11-22. Planner: Fable. Builders: Opus (lean process, HANDOFF section 7). Base = branch `round8-wip`
(worktree `G:\software_projects\texture_wrapper_ap_r8`), not `main`. `ARCHITECTURE.md` stays the binding contract; this
plan says which sections change. Round 8's plan (`docs/plans/ROUND8_PLAN.md`, sections 2, 3, 12) stays valid where this
plan does not replace it. A builder needs: this file, `HANDOFF.md` sections 6-7, `ARCHITECTURE.md` 6.5a.

| Item | What | Package |
|---|---|---|
| R9-1 | Quality: every picture point on one surface place; no picture lost without a reason the panel names | A (core) |
| R9-2 | Exact stays exact; the result does not depend on the texture's resolution | A (core) |
| R9-3 | Speed: per-mesh welded graph, growth from the anchor, a cheaper solve, Finals that do not wait | B (core + app) |
| R9-4 | Panel: warn when the model reuses texture area in several places | B (app, small) |

## 0. Facts every agent needs (this machine)

- Build from the root of your worktree, Git Bash: `cmd //c "G:\Claude_Resources\rust\cargo-gnu.cmd test --workspace"`
  (also `clippy --workspace --all-targets`, `build --release -p wte_app`). rustc 1.99.1 GNU. Cold release build 4-6 min,
  full test run ~3 min, `test -p wte_core --lib --no-run` ~3 min. Never edit `cargo-gnu.cmd`, `.cargo\config.toml`,
  `Cargo.toml`, `Cargo.lock`. **No new crates.**
- Machine: NVIDIA RTX 5070 (Vulkan), fast CPU and disk. Headless only: `<exe> [MODEL] --screenshot <out.png> --scenario
  <name> --size 1280x800` (writes `<out>.json` with `"ok"`, `<out>.log`). `WTE_FRAME_LOG=1`, `WTE_SYNC_FINAL_BAKES=1`,
  `WTE_STAMP_MODE=wrap`, `RAYON_NUM_THREADS=n` as in HANDOFF 4.2. No OS mouse / keyboard input. Never kill a running copy
  of the app.
- Worktrees (create with `git worktree add`): `G:\software_projects\texture_wrapper_ap_r9a` (branch `round9-a` from
  `round8-wip`), `..._r9b` (branch `round9-b` from checked `round9-a`), merged = `round9-wip`. Run outputs under
  `<worktree>\target\round9\` (git-ignored). Notes `docs/notes/round9/pkg_a.md`, `pkg_b.md`, `gate.md`; report
  `docs/reports/ROUND9_GATE_REPORT.md`. Commit on your branch only; nothing goes to `main` (the main session lands).
- Models: `G:\software_projects\texture_wrapper_ap\samples\` (the 6 Khronos GLBs; a junction to
  `G:\Claude_Resources\samples\khronos-gltf`) and `...\test-assets\shapes\*.obj` (incl. the git-ignored, locally
  generated `high_poly_sphere.obj`). Core tests use `samples.rs` meshes only.
- Reference exes: build `main` -> `target\round9\bin\wte_r67.exe` and `round8-wip` -> `wte_r8.exe` (today's copies, if the
  temp folder still exists: the round-9 session's scratchpad `sweep\bin\` (under `%TEMP%\claude\`),
  with today's sweep logs and shots beside them in `...\sweep\r67\`, `...\sweep\r8\`).
- Baseline on this machine: `main` 1,116 passed / 33 ignored / 0 failed; `round8-wip` 1,147 passed / 4 failed (`wa4_r8`,
  `wa20`, `wa22`, `wa24`), clippy 0. Sweep quality numbers equal the round-8 gate table (deterministic). Wrap times are
  about the old laptop's (the cost is algorithmic): high_poly_sphere Final 10-11 s, ABeautifulGame sweep Jump off 3.4 s,
  Jump on 20 s (three runs in parallel).
- **Do not edit**: `brush.rs`, `stroke.rs`, `texel_map.rs`, `bvh.rs`, `tip_bake.rs`, `stamp_bake.rs`, `composite.rs`,
  `project\`, `export\`. Use `raster_tri`, `Bvh::raycast` / `occluded` / `query_sphere_dist`, the `stamp_bake` helpers as
  they are.

## 1. What the user gets (plain words)

- A wrapped picture never shows the same piece twice (Avocado's seed, a box on a floor, a coarse model like Lantern, the
  Klein bottle), on fine and on coarse models alike.
- The picture no longer "disappears": on a thin tube it goes once round and its ends meet (the rest is cut off only
  because it is longer than the way round, and the panel says so); small rivets and dents no longer cut the picture.
- Labels on straight parts are exact again (WaterBottle's body); only the curved part is fitted.
- The same picture at any texture resolution.
- Releases on heavy models are several times faster; a release no longer waits for the drag's last preview.
- The panel warns when the model itself reuses texture area (mirrored halves, repeated pawns): paint then shows on
  every copy, in any mode. This is the model, not the wrap.

## 2. Diagnosis (round-8 code; paths under `crates\wte_core\src\`)

| # | Failure | Cause | Where | Kind |
|---|---|---|---|---|
| D1 | WA24 (cube on floor: dup 14.8 %), Avocado Jump on (dup 52.6 %), Lantern (26.9 %), nonmanifold (84 %), klein (4.1 %), WA22 larger (2.27 %), WA20 (10.7 %) | The owner test keeps a fragment when `g <= g_min + OWNER_TOL x (cell diagonal + its triangle's longest edge + the owner's)`. The tolerance grows with the **triangle size**: on a coarse mesh (WA17's 5.7-unit floor triangles, Avocado's 406 vertices, Lantern's 52 laid vertices) it exceeds the picture and the test rejects nothing. `g_min` is also the minimum over a cell's corners, not at a point. Ties between a part and what it stands on are not resolved at all (the floor under a cube has the smaller `g`; pkg_a.md check 6-3). | `wrap_relax.rs:1290-1293` (`keeps`), `:1250-1258` (min over corners), `wrap_bake.rs:94-100` | wrap bug |
| D2 | torus_knot: covered 1.0 -> 0.40, a sliver | The spine closes only when a trace enters a **triangle** the spine already crossed (`enter_turn`, `crossed[]`). On a tube a spine that is not exactly round the girth is a helix: the traces pass beside each other, never close, and wind on to the reach (log: `met_itself: false`, 76 S1 seam edges from the open-spine rule). Each winding then owns only the surface nearer to it than to the next winding, so the picture is cut to a band one helix pitch high. | `wrap_param.rs:1402-1428`, `:1591`; open-spine S1 `wrap_relax.rs:215-225` | wrap bug (round 6 had the same spine; it smeared instead, ink 1.87) |
| D3 | DamagedHelmet Jump off: covered 1.0 -> 0.655; Lantern: 19 cone cuts, stretch 220 %, 11 flipped | S4 cuts at every laid interior vertex whose own angle deficit exceeds 45 deg, **positive or negative**, and runs the cut to the laid set's boundary. A rivet, a bevel or a groove has such vertices although its total curvature is ~0; each cut opens a wedge without surface (coverage lost) or, at a negative vertex, two flaps that overlap (a duplicate, see D1). The helmet has 16 seam edges inside the picture (S3 5, S4 4, S5 7) on 233 vertices. Not verified by a run: how much of the 0.345 lost is cuts and how much is the visor part's edge (`reached_edge: true`); step A3 measures it. | `wrap_relax.rs:628-697` (`:643` `abs()`) | wrap bug (share to be measured) |
| D4 | WA4 at 60 deg (ink 1.136, 9 of 32 cells over 1.30, max 1.60); WA20 (ink 1.64, a cell 3.3 x, 45 flipped) | (a) The relaxation starts from an LSCM solve with the whole strip pinned: a conformal map cannot honour a pinned curve, so the start is folded next to the strip and ARAP stays in that fold (WA20's 3.3 x cell is a pleat: three layers). (b) WA4's centre line is the plate's nodal line, where the Gauss curvature is negative all along (about -475 at its worst point for the 60 deg plate; `sqrt(-K) x half height` ~ 1.5-3): the surface within the picture's half height of the line has ~1.4 x the picture's area. With the centre line exact (binding Q2) an as-rigid-as-possible sticker must take up more surface than its own area there. | `wrap_relax.rs:1157` (LSCM start), `:1165-1197`; `:306-320` (pins) | (a) wrap weakness; (b) geometry |
| D5 | WaterBottle label no longer exact (28 % of logo texels change) | The early-out is all or nothing per turn: one non-isometric triangle inside the reach rectangle (the bottle's shoulder; round 6 left 4 torn triangles there) sends the **whole** layout to the solver, the cylinder part too. | `wrap_relax.rs:240-278`, `wrap_param.rs:2031-2035` | wrap weakness |
| D6 | high_poly_sphere: 176 seams and 6.4 % rejected at a 256 px texture, 0 / 0 at 2048 px | The reach adds `2 x texel_world` **before** bucketing (steps of 1.25 x); the front's stop is `1.7 x` that bucket. A coarse texture tips the buckets (122k vs 78k laid vertices ~ 1.25^2), the laid set then goes far enough round the ball for its halves to meet (S2 49, S5 127). The bake itself clips at the picture plus one source pixel and needs no texel term. | `wrap_param.rs:312`, `:1866-1867`, `:1956`; `wrap_bake.rs:328-329` | wrap bug (likely cause; A6's test confirms) |
| D7 | Un-relaxed layouts differ from round 6 (flat_annulus +0.1 % ink, ngons_tiling 9.3 % of text texels, WA5 corner cut 1 -> 2) | The round-6 layout code changed (geodesic key, 1.7 x reach, labels). Within every exact test's limit. | `wrap_param.rs` front | accepted behaviour change (must be listed in the report; not "unchanged") |
| D8 | Speed | Every triangle in the reach sphere is collected, welded by a position hash and edge-sorted for each parameterization, however little is laid: 63-90 % on the chess set. LSCM (<= 600 CG steps) + 6 ARAP solves (<= 200 each), budget 2,500 steps per component, Jacobi only: 74-78 % on bumpy spheres. The app makes a Final wait for the drag's Preview job even when that job is for another placement (238-534 ms). | `wrap_param.rs:1871-1900`, `Patch::build :378-571`; `wrap_relax.rs:61-71, :1142-1199`; `wte_app\src\stamp_bakes.rs:220` | not built in round 8 (step 6) |
| M1 | DamagedHelmet: cells twice left / right | Mirrored UVs: 77.8 % of the surface shares texels with its mirror half | the model | **not a wrap bug** |
| M2 | ABeautifulGame: the same blobs on all 8 pawns, both bishops, both castles | Instanced meshes share one texture area | the model | **not a wrap bug** (what Jump paints on a piece at all is question (a)) |
| M3 | nonmanifold "book" | 52 overlapping UV pairs on top of D1 | the model + D1 | both |

Evidence gathered for this plan (planner's experiment, scratch copy of `round8-wip`, debug build, test-only knobs; not
in any branch): a start from Fermi coordinates (T4 below) with **no LSCM**, ARAP 6: WA4 60 deg ink 1.116, cells
0.760-1.445 (round 8: 1.136, 0.785-1.599); WA4b 1.124, 0.811-1.464 (meets its limits); WA20 ink 1.26, dup 0.99 %,
scatter 0.52 %, flipped 19, cells 0.637-3.149 (round 8: 1.64, 10.7 %, 4.1 %, 45); CG steps 945 vs 1,517 (WA20), 630 vs
1,048 (WA4). ARAP 30: WA20 ink 1.19, WA4 60 deg 1.119 / 0.742-1.506, WA21 dup 0, flipped 0. So the start helps and is
cheaper, and **does not by itself bring WA4 at 60 deg or WA20's cells inside round 8's limits** (question (d)).

## 3. Technique

**Course: keep round 8's architecture** (geodesic front, seam rules S1-S5, one position per wedge, LSCM / ARAP kernels,
owner grid, worker Previews, no format change). It delivered the continuity; its failures are five local rules (D1-D6)
and the missing step 6 (D8). No rewrite.

| # | Problem | Technique chosen | Alternatives rejected |
|---|---|---|---|
| T1 | D1 "once" | **Place owner.** Per owner-grid cell, at the cell **centre**: the owner is the stored triangle covering the centre with the smallest `(buried, g, triangle id)`; the cell stores the owner's `g`, its **3D point** and its stretch `s = sqrt(area 3D / area 2D)` (clamped 1..4). A fragment is kept iff its own 3D point lies within `OWNER_SAME x cell diagonal x max(1, s_fragment, s_owner)` of the owner's 3D point (`OWNER_SAME = 3`), i.e. iff it is the **same surface place**. No triangle size in the rule; the tolerance (~1/240 of the picture) is far inside the `dup` metric's `6c`. A cell whose centre no triangle covers keeps everything (as today). `buried` (only evaluated in cells whose candidates come from different parts, and only with answer (a)-1): a ray from the candidate's 3D point along its oriented normal (`Bvh::raycast`, `t_min` 1e-5 diag, `t_max` = `4 x GAP_JUMP x diag`) hits a triangle of another **entered** part. So the floor under a cube, the board under a piece base lose to the part standing on them; everywhere else the surface nearer the centre line wins. | Depth tolerance per triangle edge (round 8): inert on coarse meshes. "Jumped part always wins": leaves a bare ring on the board round every piece. Component ids: one component can fold over itself. Resolving overlaps in the solver (injective maps): heavy, and not needed for "once". |
| T2 | D2 helix | **Ends meet by passing.** In `trace_spine`, for turn 0: after each step, once `s+ + s- > 4 x across reach`, take `d = |q+ - q-|` of the two trace heads when their oriented normals agree (`nu+ . nu- > 0`). When `d` rises after having been below the bucketed across reach, the traces have passed each other: both stop (Ends meet) or start their next turn (Overlap, as `enter_turn` does for a crossing). New flag `Spine::passed`, `WrapStats::ends_share = (end0+ + end0-) / (2 x needed_along)` clamped to 1 (also set for a closed spine and 1.0 for an open one). The open-spine S1 rule (`wrap_relax.rs:215-225`) already cuts where the two ends lie side by side. | Closing only on a shared triangle (round 6 / 8): misses every helix. A geodesic-distance test against the whole spine: costly, same result. |
| T3 | D3 cones | **A cone is a net curvature, not a vertex.** S4 fires at vertex `v` only if `|deficit(v)| > 45 deg` **and** the sum of the deficits of the laid interior vertices within `CONE_RADIUS = 0.1 x across reach` of `v` (walk over laid edges, 3D distance) also exceeds 45 deg in absolute value; of several such vertices inside one radius only the one with the largest `|deficit|` (then lowest position rank) cuts. A cube corner (90 deg at one vertex) and a cone tip still cut (binding Q3); a rivet (tip + ring cancel), a bevel, a groove do not. | Raising the angle: a rivet tip can exceed any angle. Never cutting: binding Q3. |
| T4 | D4 folds | **Fermi start, no LSCM.** The front already carries each vertex's geodesic distance `g` and side. Add a continuous foot `foot_c`: seeds as today; a vertex reached by the triangle update from `(v, a)` gets `foot_c = foot_c(v) + tau x (foot_c(a) - foot_c(v))`, `tau = -alpha / beta` (the `alpha`, `beta` of `fmm_update`, `wrap_relax.rs:133-134`); by the edge update, the foot of the nearer end. Start positions of free wedges: `e x foot_c + rot90(e) x side x g`. Keep the inherited `foot` for the seam rules (seams stay bit-identical to round 8). Then ARAP only. Defaults to start from: `RELAX_ARAP_ITERS = 30`, stop when the energy drops < 0.05 %, <= 60 CG steps per solve, budget 2,500. The builder records the table of section 2 for ARAP 6 / 12 / 30 and keeps the cheapest setting that meets WA4 (30, 45 deg), WA4b, WA21, WA22 and is best on WA4 60 deg / WA20. LSCM code may stay behind a test knob. | LSCM start (round 8): folded next to the pinned strip. Seed start: 748 flipped on WA21 (check:A). An area term / symmetric Dirichlet with a barrier: the right tool for WA4 60 deg, a non-linear solver, not in a small round (named as the next step if (d) asks for it). |
| T5 | D5 exact parts | **Exact region.** Before relaxing: a laid vertex is *exact* when every laid triangle round it is isometric in the seed (edge ratios within `ISO_TOL`, not torn) and it is connected to a strip seed through such triangles. Exact vertices are pinned at their seed positions (bit-exact, as the seed path); only the rest is solved. Check after the solve: if a free triangle is flipped or the free triangles' 95th-percentile stretch exceeds `EXACT_STRAIN = 0.25`, the pins were inconsistent (a gentle cone): redo with the strip pinned only (round 8's behaviour). Also a speed gain: a flat board, a cylinder body cost no solver work. | All or nothing (round 8): D5. Blending exact and relaxed positions: not exact. |
| T6 | D6 resolution | The texel term leaves the bucket: `reach = [bucket(along), bucket(across)]`; the stop becomes `max(1.7 x across reach, across + (gutter + 2) x texel_world)` so UV-gutter texels still find their triangle on very coarse textures. `WrapParam::serves_with` keeps its texel key. | Keeping it: the picture changes with the texture size. |
| T7 | D8 collect | **Welded mesh graph, once per mesh** (`wrap_mesh.rs`, new): bit-exact position weld + the boundary snap over the whole mesh, welded corner ids per triangle, vertex -> triangles (CSR), a global edge id per half-edge. Built lazily (`OnceLock`, serial inside), shared by `Arc` through `BakeSets` and the jobs, replaced with the mesh. **Growth**: anchor from `query_sphere_dist` at `origin` with radius `1e-3 diag x 4^k` up to the reach radius (same anchor rule); candidates = triangles reached from the anchor triangle over welded vertices whose distance to `origin` is within today's radius (same `closest_point_on_triangle` test); with Jump small gaps also the in-sphere triangles of parts transitively within `GAP_JUMP` (the box test `Jumper` uses). `Patch::build` takes the welded ids (no hash) and groups half-edges by global edge id (no sort). Same local order rules (ascending triangle id, first use, position rank), so results stay equal except where the old sphere cut made an artificial boundary within `WELD_SNAP` of another vertex. | Front walking the global graph with lazy local ids (round 8's plan): a rewrite of `Layout`; the filter gives the same cost class. |
| T8 | D8 solve, Finals | T4 removes LSCM and caps CG per solve; T5 removes flat regions from the system. App: a Final waits for its stamp's Preview job **only if that job was made for the Final's placement**; otherwise the Final starts at once and the Preview's output is dropped as stale (`stamp_bakes.rs:220`). Warm-up: the graph is built by a silent job when Wrap is chosen or a wrapped stamp is selected / loaded. | Multigrid / sparse Cholesky: large, later. GPU: section 4. |
| T9 | M1-M3 | `uv_share.rs` (new, core): per texture set a 1,024^2 count raster of the triangles' UV footprints -> per triangle "shares texels" and the mesh's shared surface share; once per mesh, lazily, off the UI thread with the graph. Panel line for a selected 3D stamp whose laid (Wrap) or hit (Project) triangles share texels on >= 5 % of its area: "This model uses the same texture area in several places (mirrored or repeated parts): the picture also shows there." | Changing the model's UVs: out of scope. Silence: the user reads it as a wrap bug. |

Guaranteed after this round: "once" up to 3 owner cells (T1, by construction, any mesh density); the centre line exact
(unchanged pins); exact parts bit-equal to the seed (T5); determinism (all new work is serial or fixed-chunk; ray casts
and the owner build run per row chunk in fixed order). Not guaranteed: a stretch bound per cell on extreme bumps (D4b).

## 4. Questions for the user (the build goes ahead with the defaults)

- **(a) Jump small gaps and things standing in the picture** (chess piece, Avocado's seed, a box on a floor).
  1. *The piece takes its share* (**default**; what round 6's WA17 and round 8's text promised): the surface the
     picture reaches first keeps the picture; a piece gets only the part hidden beneath it, folded up its side. Nothing
     twice, the board stays whole. Build: T1 with the `buried` rule.
  2. *Skip standing pieces*: Jump continues only onto surfaces at about the same level (tiles, panels with gaps); a
     piece gets nothing. Cheapest and cleanest on the chess set. Build: no `buried` rule, a jump needs the landing
     normal within 45 deg of the source's; round-6 test WA17 ("the cube's side receives") is then changed on purpose.
  3. *Project onto pieces*: a piece shows the picture point straight above the board under it (stretched on steep
     sides). A new layout rule: not in this round; +1 package.
- **(b) Models that reuse texture area** (mirrored helmet, instanced pawns): **default: warn in the panel** (T9) and
  leave the pixels as they are. Alternative: no warning (drop T9).
- **(c) Scope**: **default: quality, then speed, in one round**; speed (package B) is cut first if usage runs short,
  and then lands as round 10 from the same plan. Alternatives: quality only; speed only (not advised: the quality
  fixes change what is laid).
- **(d) The steepest test bumps.** Round 8's limits for WA4 at 60 deg (ink <= 1.10, cells <= 1.30) and WA20's cells
  (<= 1.40) stay asserted. They are not geometrically impossible, but with the centre line exact they need an
  area-preserving solver that shears letters instead (D4b); T4 measured 1.12 / 1.45. **Default: the asserts stay, the
  gate reports the measured values, and the main session asks the user before landing with these two red** (real
  models pass: high_poly_sphere ink 1.04). Alternative: build the area-term solver first (+1 package, slower solve).
- **GPU (option, not default).** Only the relaxation solve would gain: the CG kernels (per-triangle terms, gather) are
  a natural compute shader, roughly 5-20 x on 100k+ unknowns. Against it: WGSL has no f64, results would differ between
  GPUs and from the CPU path (breaks "1 vs N threads, reused = fresh, same file on another PC"), and `wte_core` has no
  wgpu dependency today. The owner grid (0.5 M cells) and the bake (`raster_tri`, do-not-edit) gain nothing worth it.
  Recommendation: finish T4 / T5 / T7 first; revisit only if high_poly_sphere-size wraps stay over ~3 s. The GPU
  **brush** (HANDOFF section 6) is a separate question for the user.

## 5. Package A — core quality (`wte_core`), from `round8-wip`

Files: `wrap_param.rs`, `wrap_relax.rs`, `wrap_bake.rs`, `wrap_tests.rs`, `samples.rs`; `doc_stamps.rs` only for stats
plumbing; `ARCHITECTURE.md` 1.x (round-9 paragraph), 5.12 (constants, `WrapStats`), 6.5a, 9.1. No app file (the app
compiles unchanged; new stats fields only).

**Work order** (tests green between steps except the four known-red ones; notes after each step):

1. **A1 place owner (T1).** `OwnerGrid` gets `pos: Vec<[f32; 3]>`, `scale: Vec<f32>`; `build` takes the triangles' 3D
   corners and part ids, evaluates candidates at cell centres (keep the row-span visit), `buried` via the `Bvh` only in
   mixed-part cells; `keeps(k, point3d, s)`. `WrapJob` carries the triangle's 3D corners and `s` instead of `edge`;
   `WrapCtx::fragment` interpolates the 3D point with the fragment's barycentrics. `WrapLayer::edge` goes. `surface_of`
   / outline pick by the same order. `rejected` = share of covered cell centres whose triangle is not the owner's place.
   Constants `OWNER_SAME = 3.0`, `BURY_REACH = 4 x GAP_JUMP`; `OWNER_TOL` removed. Expect green: `wa24`, `wa22`; WA25
   stays 0 rejected.
2. **A2 spine passing (T2)** + `ends_share`, `passed` in `WrapStats` and the `wrap:` log line.
3. **A3 cones (T3).** First log, for DamagedHelmet-like input (`check_a9` test with a riveted plate), the picture area
   lost per cause; then the rule. Note in `pkg_a.md` what the helmet's 0.345 was made of (run the exe once on
   `DamagedHelmet.glb`, Jump off, before and after).
4. **A4 Fermi start (T4)** with the measured table and the chosen iteration setting.
5. **A5 exact region (T5).**
6. **A6 resolution (T6).**
7. **A7** `WrapStats::lost_cut: f32` = share of the picture's cells without an owner that lie inside the laid set's
   outline in the layout (cut wedges, shrink) — as opposed to beyond a mesh edge or beyond `ends_share`; logged.
   `ARCHITECTURE.md`.

**Tests A adds or changes** (`wrap_tests.rs`; `cells` picture; `dup`, `scatter` from `stamp_wrap_quality`):

| # | Test | Limit |
|---|---|---|
| WA4, WA4b, WA20-WA27, WA29, WA30 | Round 8's tests, **asserts unchanged** | round 8's limits (WA4 60 deg and WA20 cells: see (d)) |
| WA31 | Owner vs mesh density: `uv_cube_on_floor` with the floor as 2, 128 and 8,192 triangles (new `samples` parameter), Jump on | each: dup <= 1 %, ink 0.95-1.10, the cube's side receives; the three inks within 2 % |
| WA32 | Helix: the cylinder sample with the picture turned 15 deg, 1.5 x the way round; a thin torus with the picture across the tube, turned 20 deg | `passed`, `ends_share` within 5 % of the analytic value, covered >= 0.9 x `ends_share`, dup <= 1 %, scatter <= 3 %; Overlap: `turns >= 2`, no panic |
| WA33 | Rivets: flat plate with 5 x 5 pyramids (tip deficit > 45 deg, height 2 % of the picture); and a real cube corner next to them | plate: seams 0, covered >= 0.99, ink 0.95-1.10, dup 0; the corner: one S4 cut (WA23 unchanged) |
| WA34 | Saddle corner: new `samples::step_corner()` (a box corner pushed into a floor: one +90 and one -90 deg vertex) | dup <= 1 %, scatter <= 3 %, `lost_cut` reported, no panic |
| WA35 | Exact region: new `samples::capped_cylinder()` (cylinder + dome), picture half on each; a flat plate with one 45 deg bump | cylinder / plate texels: 99.9 % within 2/255 of the analytic unrolling, max 8; dome / bump: relaxed, seams 0, scatter <= 2 %; fallback path covered by a 20 deg cone (`EXACT_STRAIN` trips, result = strip-only pins) |
| WA36 | Resolution: one mesh, texel maps 256^2 and 2,048^2, same placement (WA20's ball and the sphere sample) | layers equal (triangle ids, corner bits, seams); stats equal except `micros` |
| WA37 | Nothing lost: `covered >= 0.95 x ends_share` on WA4 (all angles), WA20, WA22 taller, WA32, WA33; `lost_cut <= 2 %` there | as stated |
| WA26, WA27 (extended) | Determinism 1 / 2 / 5 threads and reuse = fresh, also on WA24, WA31, WA32, WA35 | byte-identical |
| WA25 (extended) | Owner inert where injective, incl. WA35's exact part | 0 rejected |

**Done means (A):** the table passes, or the measured value stands next to the limit in `pkg_a.md` and the assert
stays (never weakened); `cargo test --workspace` failures are at most `wa4_r8` (60 deg only) and `wa20` (cells only);
clippy 0; release build; `stamp`, `text_warp`, `export_run` (+ `tools/round3/check_exports.py` PASS), `roundtrip`
`shot.png` identical to `wte_r67.exe`; `wrap_surface` ok on the built-in sample; the exe run on Avocado, torus_knot,
Lantern, DamagedHelmet with the shots read and described in the notes.

## 6. Package B — speed and app, from checked `round9-a`

Files, core: new `wrap_mesh.rs`, new `uv_share.rs`; `wrap_param.rs` (candidate collection `wrap_param :1866-1900`,
`Patch::build`, `Jumper::new` only — B does not touch the front, seams, relaxation or owner code; a needed change there
is a request in `pkg_b.md`), `stamp_job.rs`, `doc_stamps.rs`, `document.rs` / `doc_build.rs` (`BakeSets` holds the
`Arc`s), `lib.rs`, `wrap_tests.rs` (own tests only). App: `stamp_bakes.rs`, `jobs.rs`, `tools\transform.rs` (warm-up),
`panels\tool_options.rs` (T9 line; "Longer than the way round: P % shown" when `ends_share < 0.95`),
`selftest\scenarios.rs`, `selftest\mod.rs`. `ARCHITECTURE.md` 2.1, 5.14, 5.20, 6.5a step 1, 8.x, 9.2.

**Work order:** (1) `wrap_mesh.rs` + `Patch::build` from it, old sphere path kept under `#[cfg(test)]` for comparison;
(2) growth (T7); (3) job / `BakeSets` plumbing, warm-up job; (4) Final-wait rule (T8); (5) `uv_share.rs` + panel
lines; (6) scenario step 10: third log state and the new asserts (section 7.2), extra shot `shot_off.png` after the
Jump-off Final; (7) WA15 probe, timings into the notes.

| # | Test (B) | Limit |
|---|---|---|
| WA28 | Growth: on `cubes_on_floor(5 x 5)`, Jump off, the picture on the floor: triangles handed to `Patch::build` <= 1.25 x (laid + halo); graph path = sphere path byte for byte on WA1-WA5, WA16-WA27, WA31-WA35 | as stated |
| WA38 | The graph is built once per mesh (counter), shared by Preview / Full / ParamOnly jobs, replaced when the mesh changes; no rayon inside its `OnceLock` init | as stated |
| WA39 | `uv_share`: a mirrored-UV sample -> share 0.5 +- 0.02; sphere sample 0; `uv_cube_on_floor` 0 | as stated |
| app | A Final released while a Preview job for another placement runs starts in the same frame; for the same placement it waits and reuses the parameterization; Esc / undo races of round 8 still pass; the T9 line shows for the mirrored sample and not for the sphere | as stated |
| WA15 | Ignored probe (release): board and piece spots at 20 % and 100 %, Jump off / on, the bumpy ball, graph build time; phase shares (collect, front, seams, solve, owner) | reported; limits 7.3 |

**Done means (B):** the table passes; A's tests unchanged; clippy 0; release build; `wrap_surface` ok on the built-in
sample, WaterBottle, high_poly_sphere, and equal composites with `WTE_SYNC_FINAL_BAKES=1`; the Project scenarios of A's
list identical to `wte_r67.exe`.

## 7. Acceptance (gate)

### 7.1 Tests and identity
`cargo test --workspace` on `round9-wip`: 0 failed except, if (d) applies, `wa4_r8` (60 deg line only) and `wa20`
(cells only) with their numbers in the report; count >= 1,147 + the new tests. Clippy 0, no `todo!` /
`unimplemented!`. All 39 scenarios ok at 1280 x 800. **Byte / pixel identity with `wte_r67.exe`**: every non-wrap
scenario's `shot.png` (known exceptions: toast area in `final_bake_async` / `workflow_path`, the export dialog's folder
text), every brush scenario, exports byte-identical with `check_exports.py` PASS, `wrap_surface` step 1's Project hash
(`ws_h0`). Format: `FORMAT_VERSION` 3, no new key; a project saved by `wte_r67.exe` and one by `wte_r8.exe` open with
identical pixels and no `wrap:` line until a stamp is edited (binding Q5).

### 7.2 Sweep: `wrap_surface` with PATH on the 13 models, Jump off and on
Scenario asserts (both settings): **ink <= 1.3, dup <= 3 %, scatter <= 5 %** (round 8's) and new
**`covered >= 0.85 x ends_share` unless `reached_edge`**, **`lost_cut <= 10 %`**. Gate table adds per model:

| Model | Must hold (besides the asserts) | Screenshot must show |
|---|---|---|
| WaterBottle | ink 0.95-1.05; after a tint change of a round-6 project, label texels on the cylinder body 99.9 % within 2/255 (shoulder texels reported) | one whole 8 x 4 picture |
| Avocado | off: ink >= 0.50 (the seed is another part); on: ink 0.90-1.15, dup <= 3 % | no cell on both the cut face and the seed |
| DamagedHelmet | off: `lost_cut <= 10 %`, covered reported with A3's explanation (`shot_off.png` read); on: ink 0.90-1.3 | visor continuous; left / right repeats named as mirrored UVs (panel line present) |
| Lantern | dup <= 3 %, scatter <= 5 %, seams <= 6, stretch <= 60 % | faces continuous across the box edges; cuts only at box corners |
| ABeautifulGame | on: board rows continuous, ink <= 1.3, dup <= 3 %; pieces as answer (a) | panel line for shared texels; no claim about pawns beyond it |
| torus_knot | `passed` or `met_itself`; covered >= 0.85 x `ends_share`; ink >= 0.85 x `ends_share` | the picture once round the tube over its full height, ends meeting in one line; panel says how much is shown |
| klein_bottle, nonmanifold | dup <= 3 % | one piece on the visible side |
| high_poly_sphere | ink 0.95-1.15, seams 0 and rejected <= 1 % **at 256 px and at 2,048 px** (second run with the scaled checker), same cells in both shots | one whole picture (as round 8) |
| mobius, many_islands, flat_annulus, ngons_tiling | asserts; values next to round 8's | no change for the worse |

Shots of round 6+7, round 8 and round 9 side by side in the report for high_poly_sphere, torus_knot, Avocado,
DamagedHelmet, ABeautifulGame, Lantern, each read at 4-5 x and described cell by cell. "Met" needs the numbers **and**
the reading.

### 7.3 Timing (release, idle machine, 2 runs per line, P and W alternating; first re-run `wte_r8.exe` for the baseline)
Each line: **<= the absolute limit and <= 0.5 x round 8's time on this machine** (the ratio guards against a limit that
this machine makes trivial).

| # | Line | Limit |
|---|---|---|
| T-a | Sweep: high_poly_sphere Final applied (round 8 here: 10-11 s) | <= 5 s |
| T-b | Sweep: ABeautifulGame Final, Jump off (3.4 s) / on (20 s in parallel runs; measure alone) | <= 1.0 s / <= 6 s |
| T-c | WA15: 20 % decal param, board / piece, graph built (old laptop 339-386 / 1,055-1,071 ms) | <= 60 ms / <= 150 ms; graph build <= 1.0 s once |
| T-d | WA15: Jump on vs off | <= max(1.5 x off, 150 ms) at both spots |
| T-e | ABeautifulGame `workflow_path`: wrapped Finals (image, text, move, scale, rotate) vs Project | each <= 1.5 x P or <= 150 ms; drag frame max <= P + max(30 ms, 25 %); 0 frames > 300 ms |
| T-f | Sphere sample `stamp`: W Final vs P | <= 1.5 x P or <= 40 ms |
| T-g | Fuzz seed 7, 1,000 steps, ngons_tiling, Wrap | 0 errors, <= 2 frames > 500 ms |
| T-h | `workflow_path` peak working set, ABeautifulGame | W <= P + 300 MB (graph + owner grids) |

A failed speed line is reported with the phase shares; quality is never traded for it.

## 8. Process, ownership, gate steps

| Order | Agent | Works in | Output |
|---|---|---|---|
| 1 | build:A | `..._r9a` | code, tests, `pkg_a.md` (plan number next to measured number) |
| 2 | check:A: reads the diff against sections 3, 5; tries to break it (a cube with no bottom face on a floor, two stacked boxes, a mug handle with Jump, a helix on a cone, a rivet on a box corner, a picture smaller than one triangle, 1 vs 12 threads, the 256 / 2,048 pair); fixes; reruns tests + clippy | `..._r9a` | notes |
| 3 | build:B | `..._r9b` | code, scenario, `pkg_b.md` |
| 4 | check:B: diff against 6; graph path vs sphere path on the 13 models (same sweep numbers as A's exe); job races; fixes | `..._r9b` | notes |
| 5 | gate: merge to `round9-wip`; 7.1, 7.2, 7.3; `ROUND9_GATE_REPORT.md` (verdict in plain words, every line with number and source, behaviour changes incl. D7, what to try by hand) | merged | report, exe + SHA-256 |

A owns the core wrap files and ARCHITECTURE 5.12 / 6.5a / 9.1; B owns `wrap_mesh.rs`, `uv_share.rs`, the three named
regions of `wrap_param.rs`, the app and ARCHITECTURE 2.1 / 5.14 / 5.20 / 8.x / 9.2. Nobody edits the do-not-edit list
(section 0). Nothing is landed by an agent: the main session reads the report, reruns tests and key scenarios, looks at
the shots, then merges to `main` and copies the exe to `dist`. Check weekly usage before each agent.

## 9. Binding constraints

1. No new crates without the user's OK; `glam`, `rayon`, `std` only. No GPU code in this round.
2. Project mode, the brush and all exports byte-identical to `main`; round-7 files untouched (section 0).
3. No file-format change. Round-6 and round-8 wrapped stamps keep their saved pixels until edited (Q5).
4. Determinism: 1 vs N threads, repeat runs, reused = fresh, job path = synchronous path — byte-identical.
5. HANDOFF section 6 and ROUND8_PLAN section 12: 3D and 2D stamps stay separate kinds; new stamps start in Project;
   Wrap folds over every edge; Jump small gaps and Ends meet / Overlap are per-stamp toggles; **the centre line stays
   exact** (strip pins unchanged); **cut at corners and tips sharper than 45 deg** (T3 keeps real corners);
   **larger than the object: the edges meet in one cut at the back** (T2 extends this to helices); **drags stay smooth,
   the picture catches up** (worker Previews unchanged; T8 only removes a wait).
6. A limit is never weakened silently: an unmet limit keeps its assert and is reported (question (d)).

## 10. Cut order (first cut first; quality is never cut silently)

1. T9 (shared-texel warning) — then M1 / M2 are only explained in the report.
2. Warm-up job (the first wrap on a heavy model pays the graph build inside its job).
3. T8's Final-wait rule.
4. Package B's growth (T7 step 2), keeping the hash-free `Patch::build`.
5. All of package B (speed becomes round 10; 7.3 reported as not met; A lands alone if 7.1 and 7.2 hold).
6. A5 exact region (WaterBottle's body line and its speed gain reported as not met).

Never cut: A1 (place owner), A2 (helix), A3 (cones), A6 (resolution), WA31-WA34, WA36, WA37, the sweep with its
screenshot reading, Project / brush identity.

## 11. Risks and what the planner could not verify

| Risk / open point | Handling |
|---|---|
| WA4 at 60 deg and WA20's cells stay outside round 8's limits (planner's experiment: 1.12 / 1.45; WA20 cells ~3.1 from a pleat) | T1 drops the pleat's extra layers (bare slivers instead of triple ink); question (d); the area-term solver named as the follow-up |
| D3's split of the helmet's lost third (cuts vs part edge) was read from stats, not measured | A3 measures first; the 7.2 line is `lost_cut`, not a guessed coverage |
| D6's cause (bucket tipping) is inferred from the vertex counts (1.57 x ~ 1.25^2), not traced | WA36 and the 256 / 2,048 sweep pair decide; if they fail after T6 the builder traces the 176 seams (`WTE_TEST_RELAX_DEBUG`) |
| `buried` ray misses (open-bottom cube, overhangs) or costs too much on the chess set | check:A's cases; only mixed-part cells are tested; reported in WA15's owner share |
| T5 pins hide a gentle cone's mismatch in a thin band | the `EXACT_STRAIN` check and fallback; WA35's cone case |
| T2 stops a spine that only passes near itself on a different sheet | normals must agree and `d` must fall below the across reach; WA32; mobius / klein in the sweep |
| T7 changes results where the old sphere cut the mesh | WA28's byte comparison on all samples; the sweep numbers of check:B |
| Owner grid memory (20 bytes per cell, <= ~20 MB per layer) | T-h |
| Timings: no round-8 WA15 or `workflow_path` numbers exist for this machine yet | the gate re-baselines with `wte_r8.exe` first; limits are also ratios |
