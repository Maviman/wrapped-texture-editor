# Design C: whole-footprint wrap (free solve, footprint-fitted angle, relief-free base surface)

Nothing was edited, built or run, so every threshold and timing below is a proposal to measure, not a result. I spot-checked the reader reports against `G:\software_projects\texture_wrapper_ap_stk`: `moved_to` (`crates/wte_core/src/stamp_bake.rs:203-214`), the anchor frame turn (`crates/wte_core/src/wrap_param.rs:2364-2387`), the strip pins (`crates/wte_core/src/wrap_relax.rs:371-394`), `serves_with`, `required_reader` and `WrapOptions` (two bools today) match what the reports say.

## 0. Verdict on my own approach

A whole-footprint solve alone fixes ask A inside the wrap, but it does not fix ask B.

- **Why it fails B alone:** a free ARAP of dome plus welded antenna still has to put the antenna's side area (2πrH) somewhere in the plane. It either pushes the ring outward or folds.
- **What B needs:** a "base surface" step that takes small raised islands out of the layout. That step is independent of the free solve and does most of the work for the antenna case.
- **What the free solve adds:** it removes the pinned centre line. That ends the far-half swing past coarse vertices (J5), the kink at a coarse vertex, and the 90° layout flip of a circle at hw ≈ hh.

So the design has three separable parts:

| Part | What it is | Which ask it serves |
|---|---|---|
| T | Tool drag rule (screen-locked angle, averaged normal) | A: J1, J2, J6 |
| R | Relief-free base surface | B |
| F | Free solve plus footprint angle fit | A: J3, J4, J5, and B for gentle bumps |

If F misses its timing or quality gate, T + R still ship and deliver B fully and most of A.

## 1. Data

- **`WrapOptions`** (`crates/wte_core/src/stamp.rs:62`) gains two bools: `even` (F) and `skip_relief` (R).
  - `Default` stays false/false, so every existing test, old file and `wrapped()` helper is bit-identical.
  - Both join the reuse key automatically, because `serves_with` compares `p.wrap`.
- **Manifest:** keys `wrap_even` and `wrap_relief`, written only when true (the WA13 pattern). No new floats.
  - `required_reader` returns 4 when either is set; otherwise v0.3.0 would silently drop them. Format 4 is unreleased, so no bump.
- **No stored angle field.** The quaternion stays the only orientation data; old files need no migration.
- **`WrapStats`** gains `relief_islands`, `relief_tris` and `even_fallback`.
- **New stamps:** the Stamp and sticker tools set both flags on. An env knob `WTE_WRAP_LAYOUT=centre` forces them off, for the identity sweep.

## 2. Part T: drag keeps the angle

- **Where:** `transform.rs::dragged`. Applies only when `mode == Wrap` and `wrap.even` is set.
- **Project drags keep `moved_to`,** so `rotated_and_moved_to` and Project behaviour are untouched.

**New `Projector::moved_locked(position, n, screen_up_world, view_dir)`:**
- At press, compute once `s` = the start `up` projected into the view plane (drag state only, not stored).
- Each frame: `w = cam_right·s.x + cam_up·s.y`, then `up' = w − v·(w·n)/(v·n)`, with `v` the current ray direction.
- `up = normalize(up')`, `right = up × n`, rotation from those axes.
- If `|v·n| < 0.1` or `|up'| < 1e-4`, fall back to `moved_to`.

**Properties (by construction, not run):**
- The picture's up keeps its on-screen direction exactly.
- It has no pole (J7), because the reference is the screen, not world +Y.
- It depends only on the start frame and the current normal.
- Successive drags compose, so a loop of drags returns to the start angle with no accumulated turn.

**Averaged normal `footprint_normal`:**
- Twelve extra rays parallel to the cursor ray, on two rings of six at 0.35·m and 0.7·m, with m = min(half_size).
- Keep hits with `|t − t0| ≤ 2m`. Take the mean, drop normals more than 60° from it, and take the mean again.
- With fewer than 4 kept, use `hit.normal`.
- This damps facet steps by about 13× and rejects an antenna's side normals (J6). `origin` stays `hit.position`.

**Undo:** unchanged. It is still Preview per frame plus one Final.

## 3. Part R: base surface without small raised islands

Lives in `wrap_param_from`, before the anchor is chosen, and runs only with `skip_relief`.

1. **Base part.** Choose the welded part with the largest facing area inside a sphere of 0.35·m around `origin`, not the part under the centre.
   - An unwelded antenna then no longer captures the patch.
   - With Jump off it stays bare; with Jump on it is jumped as today.
2. **Smoothed normals.** A 3D hash grid with cell ρ_s = 0.5·m, area-weighted normals, 27-cell blur, O(n).
   - Flag a triangle when its normal is more than 60° from the smoothed normal at its centroid and `|N_s| ≥ 0.3`.
   - A cube edge gives 45° and a cube corner 54.7°, so neither is flagged.
   - A thin rod cancels to `|N_s| < 0.3`, so it is not flagged.
3. **Islands.** Flood from the largest unflagged component; unreached triangles join the flagged set. A component is a relief island only if all four hold:
   - it does not touch the candidate boundary;
   - it has exactly one rim loop;
   - its rim radius is ≤ 0.35·m;
   - its area is ≥ 1.5× its cap area.
   - Anything else (a ledge, a wall, a big tower) goes back to base. With no islands the result is bit-identical to today.
4. **Cap.** Each island is replaced in the `Patch` by a virtual fan over its rim. It is not stored or baked.
   - The existing pipeline (spine, front, seams, relax, owner) then runs unchanged on "the dome without the antenna", so the 6.5a guarantees are inherited rather than re-proved.
5. **Anchor.** Drop `origin` along −N_s onto base plus caps by ray; fall back to the nearest point. The picture centre for a centre on relief is the drop point.
6. **Flap fill.** After the relax, island vertices get layout positions by a uniform-weight (Tutte) Laplace solve with the rim fixed. `g` continues from the rim by Dijkstra.
   - The antenna then carries the small piece of picture under it, pulled up its sides.
   - A non-convex rim can fold; the owner grid (smallest `g`) resolves duplicates.

## 4. Part F: free solve and footprint angle

Lives in `Layout::relax`, runs only with `even`, and only when all of these hold: the spine is open (no period, no `met_itself` or `passed`) and there is one layer. Wrap-around pictures and Overlap keep today's pinned centre line.

1. **Seed and seams** are unchanged; the spine is now only an initial guess and the cut finder.
2. **Pins.** The exact-region flood (`exact_region`, `develop_exact`) starts from the anchor triangle's three vertices instead of from all strip seeds.
   - Strip seeds outside that flood are free.
   - A developable neighbourhood is pinned exactly as today, so `seed_is_exact` and WA1/WA5-type results are unchanged.
   - On a jagged mesh only the anchor triangle is pinned, which fixes rigid motion only.
3. **Solve:** the same ARAP, from the Fermi start.
4. **Angle fit.** Over strip-component base triangles within ρ_a = max(0.5·m, 2.5 mean edges) of the centre:
   - weight `w_t = area·(1 − (d/ρ_a)²)²`;
   - `φ_t` = layout angle of `J_t·(R(out→n_t)·dir3)` minus the angle of `e`;
   - `Δθ = atan2(Σw·sin φ_t, Σw·cos φ_t)`; rotate the layout about the centre by −Δθ.
   - It is skipped (exactly zero) when every window triangle is in the pinned exact region.
   - The shortest-arc alignment gives zero bias on a plane and a cylinder, and matches geodesic-polar transport on a sphere.
   - I rejected a least-squares fit to the orthographic projection: it turns a diagonal picture on a cylinder by several degrees, and it breaks exactness.
   - The smooth window makes the angle continuous as the centre crosses facet edges and vertices.
5. **Scale stays 1 and the position stays the anchor.** A fitted scale would break true size; a fitted centroid would break WA1-type exactness.
6. **Guard.** If flipped area exceeds 0.5 % or p95 area strain exceeds the existing `EXACT_STRAIN` test, redo with today's strip pins and set `even_fallback`.

## 5. Edge cases

- **Sharp edge or cube corner:** developable, so pinned as today. The corner still gets the S4 cut.
- **Thin part or wrap-around:** unchanged (closed spine means pinned).
- **Real hole:** unchanged, including today's cut behind it. Only relief islands are capped.
- **Picture over most of a ball:** the free solve spreads the distortion, and the guard catches folds. Relief size scales with the picture. This is the weakest case; expect fallbacks.
- **Text:** the same drag path. The off-surface origin from `place_anchor_at_centre` is handled by the drop. The free solve can bow a baseline that is geodesic-straight today, so text should default to `even` off.
- **Sticker stamps:** `bake_placement_of` scales `half_size` only; nothing special.
- **2D/UV mode:** untouched, since `UvPlacement` has no surface frame.
- **Project mode:** bakes are pixel-identical and drags are unchanged.

## 6. Tests

New file `wrap_even_tests.rs`, plus two builders: `lathe(profile, seg)` factored from `lathe_piece`, and a flat-shaded `uv_sphere(8,6)`.

| Test | Measures | Threshold |
|---|---|---|
| EV1 | flags off against today's layout | bit-identical (existing suite untouched) |
| EV2 | plane, cylinder, cube edge, flat grid: Even vs centre line | max difference ≤ 1e-9·diag; WA1 truth 99.9 % at 2/255 |
| EV3 | welded dome + antenna (r = 0.04, h = 0.3, hw = hh = 0.35); anchors at tip, side, beside; ring of 64 samples at 0.8 | roundness ≤ 3 %; bias vs dome-only ≤ 2 %; centre within 0.03·hw of the drop point; no `None`; 0 seams; dome vertices beyond 2r differ ≤ 0.01·hw from dome-only |
| EV4 | unwelded antenna, Jump off and on | same ring limits; Jump off leaves the antenna without ink |
| EV5 | 48 positions across faceted ball and `rough_field`; on-surface angle at centre and at ±0.8·hw | consecutive change ≤ 2°; drift ≤ 3° (smooth control ≤ 1°); a 1e-3·hw step across an edge or vertex moves the far point ≤ 0.02·hw |
| EV6 | centre on a coarse vertex: row angle left vs right | ≤ 2° |
| EV7 | two runs, serial vs parallel, reuse vs fresh | bit-identical |
| EV8 | Even on the WA7 and check_a meshes; sphere sample | ≤ 200 ms best of five; ≤ 1.5× centre line |
| EV9 | picture over 80 % of a ball | no panic; flips ≤ 0.5 % or fallback flagged; covered ≥ old − 0.02 |
| EV10 | `riveted_plate` anchored on a rivet tip | ink 0.95-1.10; rows ±2° |
| EV11 | ledge or wall (not an island) | `relief_islands == 0` |

- **`stamp_bake`:** `moved_locked_keeps_the_screen_angle`: 1,000 normals within 1e-4 rad; a loop of 5 drags returns within 1e-5; silhouette fallback.
- **`transform.rs`:** `a_wrapped_even_stamp_keeps_its_screen_angle_across_facets`: Cube edge and faceted ball, ≤ 0.1°, one history entry, no parameterization built inside a drag frame.
- **Project file:** keys written only when set; round trip; `required_reader` = 4; frozen v1-v3 fixtures load.
- **Panel and control sweep:** cover the two new checkboxes.
- **Scenario `wrap_even`:**
  - Cube: a 30° sticker dragged over an edge and round a corner.
  - Faceted ball: zigzag drag, shots `even_ball_a/b/c`.
  - Dome + antenna: ring centred on the tip, shots `even_antenna_tip` and `even_antenna_old` (flags off), roundness in the JSON.
- **Sweeps:** the 17-model wrap sweep with flags on against off; the identity sweep with `WTE_WRAP_LAYOUT=centre` must stay identical.

## 7. Risks

- **Relief detection is a heuristic.** The four thresholds (60°, 0.35·m, 1.5×, ρ_s) are untuned. A smooth bump with slopes under 60° is not an island and is only evened out by F.
- **Timing.** Fewer pins mean slower ARAP convergence on curved surfaces. I expect 1.2-2× relax time; a fallback pays for two solves. Developable cases cost nothing extra. Part R is O(n) plus small solves.
- **Angle is an average.** On a strongly jagged surface the picture at its exact centre can sit a few degrees off the gizmo frame.
- **Seed dependence.** Without pins the result depends slightly on the seed through solver tolerance and through cut placement (S4/S5 still use `g`).
- **Unverified in code:** that virtual cap triangles can be added to `Patch` without touching the texel and owner paths. This is the first thing package E0 must prove.

## 8. Size: six packages

| Package | Content | Rough size |
|---|---|---|
| E0 | builders, measuring harness, baseline numbers for J1-J6, cap-in-`Patch` spike, free-solve timing spike behind a test knob (go/no-go for F) | small |
| E1 | Part T and its tests | about 250 lines |
| E2 | flags, manifest, `required_reader`, panel, env knob, defaults | about 250 lines |
| E3 | Part R | about 600 lines plus tests |
| E4 | Part F | about 400 lines plus tests |
| E5 | scenario, sweeps, timing lines, ARCHITECTURE 5.12 / 6.5a / 7 / 8.6 / 9, gate | medium |

## 9. Decisions for the user

1. **What "locked" means.** I recommend the angle as seen on screen during a drag. The alternatives are world-up or today's carried frame.
2. **Project-mode drags.** Should they get the same lock? Bakes stay identical either way, but drag behaviour would change.
3. **Defaults.** New picture and sticker stamps get both options on. Old wrapped stamps keep their look until the options are ticked; nothing changes on open. Say whether you want an "apply to all" action.
4. **The raised part itself.** Either the picture is pulled over it (my default) or it is left bare.
5. **Text stamps.** Keep the straight centre line (my default: relief on, even off) or use the even layout.
6. **Size of a "small raised part".** Fixed at 35 % of the picture's smaller half-size, or a slider.
7. **Unwelded antenna with Jump off.** The picture goes to the dome (new) instead of the antenna (today).
8. **Panel Rotation number.** It is measured against world up and will still change while a screen-locked stamp moves. Leave it, or show the locked angle.
9. **Cost.** Accept up to about 1.5× wrap time on curved surfaces and a re-baselined identity sweep for the wrap scenarios; and if F fails its gate, accept shipping T + R only.