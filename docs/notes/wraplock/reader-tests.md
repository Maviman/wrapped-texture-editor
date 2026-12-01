# What proves or constrains a change to the wrapped sticker's drag rotation and centre dependence (`stickers` worktree, ef3fab4)

This was a read-only review: nothing was edited, built or run. Paths are relative to `G:\software_projects\texture_wrapper_ap_stk`, with `ARCH` = `ARCHITECTURE.md`, `wt` = `crates/wte_core/src/wrap_tests.rs` and `wst` = `crates/wte_core/src/wrap_stable_tests.rs`.

## 0. How the code works today

These are read from the code, not measured. They explain why the tests below matter.

**Drag rotation**
- A click places a stamp facing the camera's up direction. The frame is `Projector::from_surface(hit.position, hit.normal, camera up)` (`crates/wte_app/src/tools/stamp_place.rs:315-326`).
- Every frame of a body drag recomputes the placement from the drag's start: `start.moved_to(hit.position, hit.normal)` (`tools/transform.rs:361-371`).
- `moved_to` turns the frame by the shortest arc from the old normal to the new one (`stamp_bake.rs:200-213`). `hit.normal` is the interpolated shading normal (`bvh.rs:35-37`).
- ARCH 8.6 makes this the contract for wrapped and projected stamps alike (ARCH:7498, 7503-7504).
- Inside the wrap, `right` is turned again by the shortest arc from `out` onto the anchor triangle's geometric normal (`wrap_param.rs:2364-2387`; ARCH:4703-4710).
- The spine is then traced straight from the anchor, across facets (ARCH:4711-4720).
- My inference: on a faceted mesh, each facet change and each pass near a high-deficit vertex re-orients the picture. Every drag restarts from a new `start`, so turns also add up across drags. I did not measure this.

**Centre dependence**
- The anchor is the mesh point nearest `origin` (`wrap_param.rs:2367`).
- Candidate triangles are grown from the anchor triangle over welded vertices (ARCH:4888-4893).
- The layout is ordered and bounded by geodesic distance from a spine through the anchor (ARCH:118-121, 4808-4812). The relaxation starts from the Fermi layout around that spine (ARCH:4930-4932).
- Consequences for a dome with an antenna:
  - The antenna's sides take picture area, so a ring is pushed inward on the dome.
  - An anchor on the antenna's side has a horizontal normal.
  - If the antenna is a separate, unwelded part and Jump small gaps is off, the dome never enters the candidate set.

## 1. Existing tests, grouped by what they assert

### a. Exact ground-truth layouts (these pin the frame wherever `out` equals the surface normal)

The helper `wrapped()` builds `from_surface(pos, n, up)`, so `out` equals the normal and the shortest arc is the identity (`wt:55-59`). Any new frame rule must reduce to today's frame in that case, or every test below breaks:
- WA1 cylinder, within 99.9 % at 2/255, max 8 (`wt:225`, `assert_wa1` `wt:150-153`)
- WA2 (`wt:643`), WA3 (`wt:265`)
- WA5 cube edge and corner (`wt:290`)
- WA6 (`wt:353`, `wt:383`), WA8 (`wt:754`), WA16 (`wt:1120`), WA18 (`wt:1246`)
- `a_flat_grid_unfolds_exactly` (`wt:1372`)
- `check_a_jump_across_three_parts` (`wt:1801`), `check_a_overlap_at_many_turns` (`wt:1852`)
- WA35 exact parts (`wt:3206`)
- `check_a9_a_picture_smaller_than_one_triangle`: no cut, no relax (`wt:3098`)
- WA25: seed kept, owner inert (`wt:2168`)
- `fix_the_water_bottle_label_is_exact_on_the_body` (`wst:499`)

### b. Tests that pin orientation directly
- `stamp_bake::tests::rotated_and_moved_to` (`stamp_bake.rs:1764-1793`) pins the shortest-arc `moved_to`, which Project uses too. Changing `moved_to` itself would change Project drags.
- `projector_angle_matches_rotated` (`panels/tool_options.rs:1298`). The panel's Rotation field is measured against world +Y projected onto the surface (`tool_options.rs:643-651`).
- `w1_a_part_on_a_plane_keeps_the_rows_on_the_plane` (`wst:119-150`): picture rows within ±5° of the frame. The anchor is on a part's base rim, which is an existing raised-centre case.
- `w1_the_chess_board_keeps_the_rows_under_a_pawn` (`wst:180-226`): ±5°, board share ≥ 0.7, `!passed`, `beyond` < 0.02. The projector's bits are hard-coded and the anchor is on a pawn. The test is skipped without the sample.
- Angle-measuring helper `rows_on_floor` (`wst:81-117`).
- `a_wrapped_stamp_drags_like_a_projected_one_and_keeps_its_mode` (`transform.rs:718-770`):
  - Previews plus one Final, one history entry.
  - No parameterization built inside a drag frame.
  - Gizmo centre within 3 px of the pointer target.
- Gizmo outline test (`view/gizmo.rs:335-360`): the wrapped outline's centroid must lie within 0.25 of the frame width from the flat frame's centre (`:350-351`). This constrains any method that shifts the picture away from `origin`.

### c. Raised or irregular centres and coarse meshes
- WA23 cone tip and cube corner (`wt:2116-2140`):
  - exactly one cut from the tip
  - smear ≤ 0.5 %
  - `covered` ≥ 0.95·0.5/√1.25 for the tip
  - `cut_tris` ≤ 8
- WA33 rivets (`wt:2738-2768`): no seams, ink 0.95-1.10. The anchor is beside a rivet, not on it.
- WA34 saddle (`wt:2769`), WA21 lathe piece (`wt:2078`)
- `check_a_a_stamp_at_a_mesh_boundary` (`wt:1626`)
- `checkb_a_coarse_mesh...` on `uv_sphere(64,32)` (`wt:1913`)
- WA31, owner independent of mesh density (`wt:2587-2601`)
- `w1_an_open_rough_field_never_closes`, a jagged height field (`wst:38`)

### d. Quality limits
- WA4 (r8) (`wt:2018`), WA20 (`wt:2053`), WA22 (`wt:2105`), WA24 (`wt:2144`), WA32 (`wt:2690`), WA36 (`wt:2790`), WA37 (`wt:2811`)
- w2 tests (`wst:309`, `335`, `354`)
- **WA20 is the known red:** cells 0.690..1.986 against the 0.70..1.40 limit; ink, dup, scatter and seams pass (`docs/reports/STABLE_GATE_REPORT.md:42`). It is red at P0 and at the sticker gate (`docs/reports/STICKER_GATE_REPORT.md:48-49`).

### e. Determinism and reuse (bit-exact)
- WA9 (`wt:809`), WA26 (`wt:2198`), `wa26_wa27_round9_cases...` (`wt:2840`), `check_a8_the_parallel_relaxation_equals_the_serial_one` (`wt:2531`)
- WA11 (`wt:873`), WA27 (`wt:2222`), `w1_reuse_equals_fresh_within_the_bucket` (`wst:234`)
- WA28 graph path equals sphere path (`wt:3331`, `3359`), WA38 (`wt:3429`), WA29 jobs (`wt:2252`)
- WA10, Project↔Wrap restores exactly (`wt:833`); WA19, options kept through Project (`wt:1333`)
- The reuse key compares origin and rotation bit for bit, plus `p.wrap` (`wrap_param.rs:3739-3757`). A new field inside `WrapOptions` joins the key automatically; a field elsewhere on `Projector` must be added by hand.
- The contract: f64, serial, ties broken by position (ARCH:4693-4697); hidden triangles never anchor (ARCH:4683-4689).

### f. Robustness
- WA7 (`wt:509`), `check_a_own_bad_meshes_never_fail` (`wt:1536`)
- check_a8 shape, sliver and boundary tests (`wt:2415`, `2473`, `2498`)
- `objects.rs:248` `a_wrap_never_enters_a_hidden_object`

### g. App tests
- `stamp_bakes.rs:868-1607`: wrap Preview and Final jobs, latest wins, Esc/undo
- `tool_options.rs:956`, `1017`: wrap panel lines
- `control_sweep/panel_tests.rs:1597`, `1675`: mode and option controls
- `stamp_place.rs:826`

### h. Identity and sweep checks
- Identity sweep against the P0 exe (`tools/sticker/jobs_identity.txt`) includes `wrap_surface`, `export_flow` and `workflow_path` on ABeautifulGame. At the gate, 214 of 216 files were identical (`STICKER_GATE_REPORT.md:119-133`).
- Any default-on change to the wrap layout or to the drag frame will change the `wrap_surface` composites and the `export_flow` export bytes. That needs explicit acceptance, or the change must be opt-in.
- Wrap sweep: 17 models via `wrap_surface` step 10, under the rule "no regression in any metric beyond noise" (`docs/notes/stable/fix_wrap_2.md:35-36`, `127-128`). A fix was once rejected for +5.7 % seams.

### i. Saved-file round trips
- WA13 (`project/manifest.rs:842-884`)
- `wrapped_stamps_and_wrap_options_round_trip` and `reopened_wrapped_stamps_rebuild_their_parameterization_exactly` (`tests/project_roundtrip.rs:1624`, `1689`)
- Frozen fixtures v1, v2 and v3 (`ARCH:5983-5996`; `tests/fixtures/project/v3_roundtrip.wtep`). The v3 fixture has no wrapped stamp.

## 2. Scenarios that place or move wrapped stamps

- **`wrap_surface`** (`scenarios.rs:8388-8404`):
  - Step (5) moves the stamp onto the UV seam with a constructed `from_surface` (`:9146-9163`).
  - Step (6) body-drags a quarter of the view horizontally on the smooth `uv_sphere(64,32)` (`:8666-8691`). It asserts only that the anchor moved ≥ 0.3 r, ink 0.93-1.07, one history entry and still wrapped. **No orientation check.**
  - Step (10), with a model PATH, logs stats only; its shots have `expect: ""`.
- **`sticker_flow_path`** (`scenarios/sticker_flow.rs`):
  - Step (4) switches the mode to Wrap; there is no drag (`:530-560`).
  - Shot `flow_styled_wrapped` expects only "lying on the model's surface" (`:562-566`).
  - Step (6)'s "move" is a synthetic origin offset with the same rotation, possibly off the surface (`:615-620`).
- **`export_flow`**: one wrapped stamp placed by a click on the sphere sample (`scenarios.rs:2099-2125`). It is in the identity sweep, so its export bytes are compared.
- **Others:** `objects_flow_path` with Jump on (`scenarios/objects.rs:755-803`); `export_unsettled` and `save_unsettled` (`scenarios.rs:2546`).
- **Wrap env var:** `stamp`, `text`, `workflow_path` and `fuzz_path` run wrapped with `WTE_STAMP_MODE=wrap` (`app.rs:152-154`; `scenarios.rs:586-592`).
- **Gap:** no scenario drags across a faceted surface, and none checks the angle after a drag. The Cube sample `seam_cube(1.5)` (`doc_build.rs:396-404`) is available in-app for a facet-crossing drag.

## 3. Test meshes and how to measure the two problems

### Available
- **In-repo builders** (`samples.rs`): `uv_sphere(seg, rings, r)` (`:55`), `bumpy_sphere(subdiv, bumps, slope)` (`:1036`), `seam_cube` (`:117`), `lathe_piece` (`:1153-1222`), `riveted_plate(h)` (`:1431`), `capped_cylinder` (`:1475`).
- **Builders in the wrap tests:** `cone_fan(seg)` (`wt:1425`), `rough_field(n, amp, seed)` (`wst:10-31`), `a9_bump_plate` (`wt:3139`), `torus` and `rowed_cylinder`.
- **Measuring helpers:** `doc_with_stamp` (`wt:606`), `r8_measure` / `r8_line` (`wt:1947-1970`), `rows_on_floor` / `layout_share` (`wst:85`, `166`), `deficit_at` (`wt:2722`), `cylinder_truth`-style texel truth (`wt:89-111`).
- **Document lookups:** `stamp_wrap_surface(id, local)` and `stamp_wrap_local` (`doc_stamps.rs:1735-1742`), `stamp_wrap_outline`, `stamp_wrap_quality`.
- **Mesh files:** `test-assets/shapes/` has no low-poly ball and no dome+antenna. `samples\` has BoxTextured (faceted cube), ABeautifulGame, DamagedHelmet, Avocado, WaterBottle and Lantern.

### Low-poly ball (problem 1)
- Smooth-normal version: `uv_sphere(8, 6, 1.0)`.
- Faceted version: set each triangle's `normals = Some([face normal; 3])`. Without that, `normalize` generates smooth normals (`mesh.rs:217-222`; `mesh_build.rs:283-303`). Shading normals then equal facet normals, as in flat-shaded glTF exports.
- Also useful: `bumpy_sphere(1, …)` as an icosphere with 60° vertex deficits (above `CONE_CUT_DEG` 45, `wrap_relax.rs:28`), `rough_field` as the jagged case, `seam_cube` and BoxTextured for crossing a cube edge.
- Control: `uv_sphere(64, 32)`.

**Measuring "angle stays locked":**
1. Fix a camera and take N = 24-48 rays along a screen line.
2. Raycast each and apply `start.moved_to(hit.position, hit.normal)`, which is the drag maths (`transform.rs:363-365`). Alternatively drive `ToolController` press/drag/release as `transform.rs:722-760` does.
3. Measure the projector angle against world +Y projected, with the `projector_angle` formula (`tool_options.rs:646-651`). It is singular where `out` is parallel to Y, so keep the path off the poles.
4. Measure the laid picture's angle too: build the parameterization, get `stamp_wrap_surface(id, (0,0))` and `(0, δ)`, project the 3D up vector onto the tangent plane and take its angle to the same reference. Repeat at (±0.8·hw, 0) to catch the spine bending on facets (the `rows_on_floor` gradient method works per triangle).
5. Metrics: largest change between consecutive positions, and total drift from position 0. Compare faceted against smooth.
6. A loop of several drags returning to the start exposes accumulated turn.

### Dome + antenna (problem 2)
- Factor `lathe_piece`'s profile-to-mesh code into a helper `lathe(profile, seg)`. Profile: a spherical cap from rim radius R0 in to radius a, then up the antenna side by height h, then a cap to the pole.
- Build three variants, each with Jump small gaps off and on:
  - welded (the profile above);
  - antenna as a separate closed part sitting on a closed dome;
  - dome only (the control).
- Anchors to test: antenna tip; antenna side (horizontal normal); beside the antenna on the dome.
- Small variants: `cone_fan` at its tip, `riveted_plate` anchored on a rivet tip.
- Note: the lathe UV island compresses the antenna, so a large texture side is needed for its bake to be visible.

**Measuring "centre-independent":**
- **Ring test:** sample K = 64 angles θ at local `(ρ·hw·cosθ, ρ·hw·sinθ)` and map each to the surface with `stamp_wrap_surface`. Measure the distance from the dome axis, or the geodesic from the apex, R·acos(n·apex).
  - Roundness = (max − min) / mean.
  - Bias = |mean − ρ·hw| / ρ·hw, measured against the dome-only control.
  - A sample with no surface point (`None`) is a failure.
- **Ink version:** bake an annulus picture and measure its inked texels' 3D positions through `TexelMap::locate`, as `cylinder_truth` does.
- **Differential test:** use the same projector on dome-only and on dome+antenna. For each dome vertex beyond the antenna base radius plus a margin, the difference in layout position should be about 0. Ties are broken by position, so the shared vertices are comparable.

## 4. Performance limits a new method must meet

- **Serial perf tests:** `perf_wa7_parameterizations_within_200_ms` and `perf_check_a_own_meshes_within_200_ms`, 200 ms per parameterization, best of five runs (`wt:520-526`, `1544-1550`; `ARCH:11132-11136`). Sticker gate: 137.7 ms and 90.5 ms (`STICKER_GATE_REPORT.md:166`).
- **Round 9 timing lines** (`docs/reports/ROUND9_GATE_REPORT.md:199-220`):

| Line | Limit |
|---|---|
| high_poly_sphere Final | ≤ 5 s |
| ABeautifulGame Final, Jump off / on | ≤ 1.0 s / ≤ 6 s |
| WA15 decal, board / piece | ≤ 60 / 150 ms |
| Mesh graph build | ≤ 1.0 s |
| Jump on | ≤ max(1.5 × Jump off, 150 ms) |
| `workflow_path` move / scale / rotate | ≤ 1.5 × Project or 150 ms |
| Drag frame max | ≤ Project + max(30 ms, 25 %) |
| Frames over 300 ms during Finals | 0 |
| Sphere sample | ≤ 1.5 × Project or ≤ 40 ms |
| Fuzz run | ≤ 2 frames over 500 ms |
| Memory | ≤ Project + 300 MB |

- Many of those lines were not met. The report left them to the user (`:45`), and I found no recorded decision on them.
- **Idle-machine baseline** to not regress against (`STABLE_GATE_REPORT.md:190-216`):
  - high_poly_sphere: param 3.0 s, applied 3.4 s
  - ABeautifulGame Jump off: param 512 ms, applied 1,095 ms; Jump on: 3,363 / 4,096 ms
  - text move 187 ms
  - drag frames 16-20 ms
- **Drag responsiveness:**
  - Wrapped Previews run on worker jobs (ARCH:5089-5096).
  - Deferred Preview throttle: `MAX_WAIT` 400 ms (ARCH:7145-7151).
  - Sticker gate: no frame span over 50 ms (`STICKER_GATE_REPORT.md:168-172`).
  - Any per-frame work on the UI thread, such as a new drag frame rule, must stay cheap.
- **ARCH 8.4 has no wrap-specific budget.** The "8.4" table in the sticker report covers sticker operations only.

## 5. Project file (format 4) and old-file compatibility

**What is stored:**
- Each stamp stores `PlacementEntry::Projected`: origin, rotation quaternion, half_size, depths, angles, culling, flips.
- Plus `mode` ("wrap" or absent) and `wrap_gaps` / `wrap_overlap`, written only when true (ARCH:5902-5911; `manifest.rs:359-362`, `501-502`, `534-549`).
- `FORMAT_VERSION` is 4 (`project/mod.rs:28`). No `deny_unknown_fields` is used in `project/`, so unknown keys are silently ignored.

**If the change is a new option:**
- `required_reader` returns 3 for any wrap use (`project/save.rs:140-158`). A new `WrapOptions` field would count as wrap use, so it would still give only 3.
- The released v0.3.0 (format 3) would then open the file with the "newer format" warning and forced Save As (ARCH:5976-5978), drop the key, and re-bake with the old method on the next edit.
- So the option needs `required_reader` to return 4. Format 4 is not landed or tagged yet (CLAUDE.md, Stickers section), so it can join format 4 without a bump. After release it would need format 5 plus a `v4_to_v5` migration.
- Also needed:
  - add any new float to `stamp_floats` validation (`save.rs:165+`);
  - extend the WA13 pattern (key written only when set);
  - add round-trip coverage like `project_roundtrip.rs:1624`;
  - an unknown mode string already loads as Project with `StampFeatureUnknown` (ARCH:5907-5908).

**If the change only alters how the drag computes the rotation:** only the stored quaternion changes. No format change.

**If the new wrap method becomes the default (no option):**
- No new data, but behaviour changes on old files.
- Loading keeps the stored layer pixels and re-bakes only flagged stamps (ARCH:5724, 5809), so an old wrapped sticker looks the same until its first edit, then jumps to the new layout.
- The identity sweep (1h) will differ from the baseline exe.

## 6. What I could not establish

- How large the turn per facet is, or how much each cause contributes (shading-normal shortest arc, the anchor's geometric-normal turn, spine bending at vertices). Nothing was run.
- Whether `bumpy_sphere(…, 0 bumps, …)` is valid input.
- Whether any sample model contains a dome with an antenna.
- Whether the user's real models are flat-shaded or smooth-shaded.
- Whether the user ever decided the round 9 speed lines.
- Whether any format-4 files already exist on the user's side from testing branch builds.
- Which reference "locked" should mean: world-up projected (what the panel's Rotation field uses), the camera's up at placement (what the click uses), or the start frame carried along the drag. This is a user decision.