# STEADY_WRAP_PLAN - a locked drag angle and a wrap that does not depend on the picture's centre

Branch `stickers` (worktree `G:\software_projects\texture_wrapper_ap_stk`, @ ef3fab4, version 0.4.0, not landed). Planned
2026-11-30. This plan is the contract for builders and checkers who have not seen the planning conversation. Read first:
`CLAUDE.md`, `HANDOFF.md`, `ARCHITECTURE.md` sections 1 (1.6-1.6d), 5.12, 5.20, 6.5a, 7.2, 7.3, 8.6, 9, then all of
`docs/notes/wraplock/` (`DESIGN.md` is the decision document; its section 8 holds the user's decisions; where this plan
and `DESIGN.md` disagree, **this plan wins**, and section 1.2 says where and why).

Words: **steady** = the per-stamp flag and the behaviour it turns on; **legacy** = today's layout and today's drag rule;
**base** = the surface a picture lies on once small raised or sunken parts are taken away; **island** = such a part;
**pressed** = an island's triangles laid as if pushed flat onto the base; **screen lock** = the drag rule that keeps the
picture's angle as seen on screen; `hw`, `hh` = the picture's half width and half height; `diag` = the model diagonal;
`wt` = `crates/wte_core/src/wrap_tests.rs`, `wst` = `crates/wte_core/src/wrap_stable_tests.rs`.

---

## 0. Summary

Two faults, one option. (A) A wrapped stamp turns by itself while it is dragged over a low-poly or jagged model, because
every drag frame rebuilds its frame from the one normal under the cursor (`moved_to`). (B) The whole wrap layout grows
from the picture's centre point, so a circle centred on a raised part (a dome with an antenna) is laid over the antenna
first and comes out slotted and not round.

The fix has four parts: **T** a screen-locked drag with a normal averaged over the footprint; **B1** a base surface fitted
to the whole footprint; **B2** islands pressed onto that base, so the layout sees "the dome without the antenna"; **B3**
levelling, a rigid turn of the relaxed layout onto the stamp's frame. A fifth part, **B4** (a free solve), is not built
unless the measurements call for it and the user agrees.

### 0.1 The user's request and decisions (binding)

Request (verbatim): "For the wrapped part of the editor for stickers, moving a model over a "jagged" or low poly object is
very rough, where the sticker rotates, on its own. i would like the angle to stay locked at an orientation as it moves
around, and that the wrap is not reliant on where the center of the image is, because it makes it tough to apply circular
designs with a center that is elevated or irregular to the surface around it (like a dome with an antenna on it)".

Decisions (`DESIGN.md` section 8, 2026-11-30). D1, D3, D5 and D11 were asked; the rest are defaults the user was told.

| # | Decision |
|---|---|
| D1 | "Locked" means: the picture keeps pointing the same way **as seen on screen** while it is dragged. Turning the camera between drags does not turn it. |
| D2 | Only wrapped stamps get the steady drag. Projected stamps behave exactly as today. |
| D3 | Wrapped stamps in saved projects keep their look. They get the steady drag the next time they are moved. A per-stamp checkbox **"Steady wrap"** (off for them, on for every new wrapped stamp) switches one stamp to the new centre handling. |
| D4 | A per-stamp checkbox; no "apply to all" button. |
| D5 | The raised part under the picture shows the middle of the picture **pressed onto it**, slightly stretched. |
| D6 | "Small raised part" is fixed: up to a fifth of the picture's area and clearly taller or deeper than the surface's roughness. No slider. Bigger features keep today's behaviour. |
| D7 | An antenna that is a separate part, with Jump small gaps off: the picture goes onto the dome around it. |
| D8 | Cube corners, thin tubes, a picture over most of a ball: today's layout, with the steady drag and the picture kept level on average. |
| D9 | The Rotation number in the panel is left as it is. |
| D10 | Up to about 10 % slower wrapping is accepted; new reference pictures for the wrap scenarios after review. B4 (S5) is not built unless the measurements need it **and** the user says yes. |
| D11 | Built on `stickers`, lands with v0.4.0. No format bump. |
| D12 | Text stamps get the same steady drag and centre handling; the text line stays straight. |

### 0.2 Scope

In: 3D stamps in Wrap mode (image, text, sticker sources). Out: Project mode (bake and drag), 2D / UV stamps, the
panel's Rotation number, the text curve-point drag, the sticker editor, the companion protocol.

### 0.3 Hard rules (every package; a checker fails the package on any of them)

1. **Project mode is pixel-identical**, bake and drag. No Project code path changes: `moved_to`, `bake_projected`,
   `fit_projector_depth` and the Project branch of `transform.rs::dragged` keep their text.
2. **Old files open with `steady = false` and bake exactly as today.** The frozen v1, v2, v3 fixtures load unchanged; a
   format-3 or format-4 file without the key re-saves byte for byte as before.
3. **Every WA test and every w1 / w2 test stays as written and green.** No edit to `wt` or `wst` test bodies or helpers.
   WA20 stays the one known red. (This is why the flag lives on `Projector`, 1.2 C1.)
4. **No format bump.** Format stays 4. The manifest key `wrap_steady` is written only when true.
5. **`required_reader` returns 4 when any projected stamp has `steady`**, also a Project-mode stamp that keeps the flag
   for switching back.
6. **One undo entry per drag** (Previews, then one Final). A checkbox click is one entry.
7. **Every size in the new code comes from the bucketed reach** (`reach_of(..).reach`, `wrap_param.rs:405-421`), never
   from the raw `half_size`, so a reused parameterization equals a fresh one inside a bucket.
8. **Hidden objects are skipped by every new ray and query** (ARCHITECTURE 6.5a, first paragraph): only `Document::raycast`,
   `Bvh::raycast`, `Bvh::query_sphere_dist` and patch members are used; anything read from the welded graph checks
   `bvh.is_hidden`.
9. **Deterministic, serial equals parallel.** New core code runs in f64, serially, in ascending triangle id or position
   rank; no `HashMap` iteration decides an order; no thread pool.
10. **No new crates.** New files are LF; existing files keep their line endings (`git ls-files --eol` unchanged).
11. **Never steal focus.** Only exes built from this branch are run (they open off-screen); never `main`, `wte_r9.exe`,
    `wte_stable.exe` or other old exes; never `photocraft.exe`; no OS input injection.
12. Clippy 0 warnings after every package. Commit and push after every package (`git push origin stickers`). No merge
    to `main`, no tag.
13. A package that cannot meet a limit of section 4 does not change the limit: it stops and reports (4.1).

---

## 1. What was verified in the code (2026-11-30, this worktree)

### 1.1 Claims of `DESIGN.md` that hold

| Claim | Where |
|---|---|
| A placement is `origin` + quaternion; `WrapOptions` is two bools | `stamp.rs:21-47, 59-68` |
| Body drag: ray at `p.pos + d.grab`, `start.moved_to(hit.position, hit.normal)` | `transform.rs:358-372` |
| `moved_to` = shortest arc from the old `out` to the new normal | `stamp_bake.rs:203-214` |
| `Hit::normal` is the interpolated shading normal of one triangle, facing the viewer | `bvh.rs:35-37` |
| Placement and hover share `StampPlaceTool::projector`; it copies the tool's mode and options onto every stamp | `stamp_place.rs:315-339`, copy at `:324-325`, hover `:441-457` |
| Second turn onto the anchor triangle's normal; spine direction from it | `wrap_param.rs:2364-2387` |
| Anchor search and growth are centred on `p.origin` | `collect_grown`, `wrap_param.rs:2722-2810` |
| `reach_of` / `stop_of`; the spine axis is `hh > hw` | `wrap_param.rs:405-428` |
| `Patch` owns `pos`, `geo`, `min_edge`, `max_edge`; `tris` = real mesh triangles, ascending | `wrap_param.rs:442-471` |
| Reuse key: bit-equal origin and rotation, `p.wrap`, axis, reach, stop | `serves_with`, `wrap_param.rs:3739-3758` |
| Strip pins; Fermi start | `wrap_relax.rs:382-394, 506-516` (`fermi` at `:1045`) |
| `HOLE_FILL = 8.0`, used by S5 | `wrap_relax.rs:41, 1377` |
| Owner grid and bake use the real mesh corners | `make_layer` `wrap_param.rs:3439`; `wrap_bake.rs:226` |
| `required_reader`: 4 for stickers, 3 for any wrap use, options kept on a Project stamp count | `project/save.rs:140-158` |
| Wrap keys written only when true; WA13 | `manifest.rs:359-362, 501-502, 842-884` |
| `wrapped()` builds `from_surface` with default options | `wt:57-60` |
| No test asserts that a body drag equals `moved_to`; the wrapped drag test checks Previews + one Final, no parameterization inside a frame, gizmo within 3 px | `transform.rs:718-770` |
| Gizmo outline centroid within 0.25 of the frame width | `view/gizmo.rs:350-351` |
| The frozen v3 state hash hashes the stamps' manifest JSON, so a key written only when true leaves it unchanged | `tests/project_roundtrip.rs:1735-1763` |

The eight direct `mesh.tri_positions` reads the design asks to review are at `wrap_param.rs:2366` (anchor point), `2775`
(growth sphere test), `3162`, `3234` (bury index), `3439` (owner triangle), `3806`, `3823` (`surface_of`), and
`wrap_bake.rs:226`. **All eight keep reading the real mesh** (3.5 item 9); only `Patch.pos` and what is derived from it
changes.

### 1.2 Corrections to `DESIGN.md` (binding)

- **C1. The flag is `Projector::steady`, not `WrapOptions::steady`.** A third field in `WrapOptions` breaks 32 exhaustive
  struct literals `WrapOptions { jump_gaps, overlap }`, 8 of them in `wt` / `wst` (`wt:535, 997, 1107, 1578, 3576` ...):
  hard rule 3 would be broken by a compile error. `Projector` is built exhaustively in three places only
  (`stamp_bake.rs:161`, `manifest.rs:536`, and the manifest test helper `manifest.rs:610`, which gets one line
  `steady: false`: the only edit to existing test code this plan allows in the core). Consequence: the flag does **not**
  join the reuse key by itself; `serves_with` compares it by hand (2.1), and a test proves it.
- **C2. The diagnostics are not fields of `WrapStats`.** `WrapStats` is built exhaustively in four panel tests
  (`tool_options.rs:957, 1018, 1173, 1239`) and printed with `{:?}` in the determinism fingerprints. They go into a new
  `SteadyInfo` (2.1).
- **C3. Levelling must also turn the relaxed seam edges** (`relax::SeamEdge::ends`, layout coordinates, read by
  `size_stats`). The design names only the triangles. `edge_pts` (`|x|, |y|` of seed positions, `wrap_param.rs:1351`) are
  left as they are: they are seed positions today as well.
- **C4. "Drop any depth more than 3 MAD off" breaks on a smooth dome**: with parallel rays 12 of 19 samples lie on the
  outer ring at almost one depth, the MAD is near zero, and the centre and inner ring are thrown out. The probe tests the
  residual against a fitted paraboloid, with a floor (3.2).
- **C5. `collect_grown` needs a seed override**, not only another start triangle: its reach sphere, anchor offset and tie
  search are all centred on `p.origin` (`wrap_param.rs:2724-2748`).
- **C6. "A cube edge trips `base_ok`" is doubtful.** For a 90-degree edge through the centre the best quadric leaves an
  RMS height of about 0.07 x `r_f` (worked by hand, not run), under the 0.15 limit. This plan does not rely on it: the
  steady layout is taken only when an island is accepted or the centre sits on a separate part (3.4), so an edge or a
  corner keeps the legacy layout whatever the fit says. E0 measures `base_ok` on those shapes for the record.
- **C7. "The origin drop moves the gizmo by up to the rod's radius" is wrong on screen.** The picture's centre lands
  within the rod's radius of its axis *on the surface*; on screen the gizmo sits at the rod's foot, up to
  `height x sin(view tilt)` away from the cursor that points at the rod's tip. The 3-px test holds only when the centre
  hit is not dropped (S1 tests both).
- **C8. The anchor frame keeps today's rule** (shortest arc from `out` onto the anchor triangle's normal, 6.5a step 2).
  The design's "frame normal taken from the fitted surface" would put the spine direction out of the anchor triangle's
  plane; levelling (B3) is what aligns the laid picture with the frame.
- **C9. The footprint probe is a core function** (`Document::footprint_probe`), not app code, so it is unit-tested
  without a window. The app only builds the rays.
- **C10. A separate island part with Jump small gaps on is pressed by projection** (3.5 item 8), not "excluded from the
  front": excluded, it would be left bare, which contradicts D5 and is worse than today for Jump on. Section 8 lists
  this for the main session.
- Line numbers: `required_reader` is at `save.rs:140` (the design's `136-158` includes its comment); `wrapped()` at
  `wt:57-60`.

---

## 2. Data model

### 2.1 Core (`wte_core`)

```rust
// stamp.rs - Projector gains one field, after `wrap`:
pub steady: bool,   // Steady wrap (STEADY_WRAP_PLAN): used only in Wrap mode, kept (and ignored) in Project mode.
                    // false in `from_surface`, in every file without the key, and for every stamp made before 0.4.0.
```
- `Projector::from_surface` sets `steady: false`. `Projector` stays `Copy + PartialEq`; a changed flag is a changed
  placement (re-bake, one history entry).
- **Manifest** (`project/manifest.rs`, `PlacementEntry::Projected`): `#[serde(default, skip_serializing_if = "is_false")]
  wrap_steady: bool`, read and written next to `wrap_overlap`. No migration (`v3_to_v4` unchanged). No new float in
  `stamp_floats`.
- **`required_reader`** (`project/save.rs`): `uses_steady = any Placement::Projected(p) with p.steady` joins the
  conditions that return 4 (before the wrap test). Doc comment and ARCHITECTURE 7.3 say so.
- **Reuse key** (`wrap_param.rs`): `WrapParam` gains `steady: bool`; `serves_with` returns false when
  `p.steady != self.steady`. The key's `reach` stays `reach_of(p).reach`; a grown internal reach (3.4, hole offset) is
  stored separately and is a function of the key.
- **Diagnostics**:
```rust
/// What the steady path did for one parameterization (all zero / false for a legacy build).
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct SteadyInfo {
    pub base_ok: bool,        // the base fit was usable (3.3)
    pub steady_anchor: bool,  // the layout was seeded from the base, not from the centre (3.4 cases C, D)
    pub islands: u32,         // islands pressed (re-embedded or projected)
    pub island_tris: u32,     // their stored triangles
    pub refused: u32,         // islands found and left as real geometry (too big, not a disc, folded)
    pub anchor_shift: f32,    // |hole offset|, world units (0 without one)
    pub level_deg: f32,       // the levelling turn applied (0 when skipped)
}
impl WrapParam { pub fn steady_info(&self) -> SteadyInfo; }
impl Document  { pub fn stamp_wrap_steady(&self, id: StampId) -> Option<SteadyInfo>; }   // doc_stamps.rs, as stamp_wrap_stats
```
- **`WrapLayer`** gains `pressed: Vec<bool>` (one per stored triangle; **empty** when the layer has none, so a layer
  without islands is the same bytes as today). The bake reads it (3.5 item 7).
- **New files**: `crates/wte_core/src/footprint.rs` (the probe, 3.2), `crates/wte_core/src/wrap_base.rs` (child module of
  `wrap_param`, like `wrap_relax`: fit, islands, embedding, levelling), `crates/wte_core/src/wrap_steady_tests.rs`
  (`#[cfg(test)]`, registered in `lib.rs` next to `wrap_tests`).
- **`Projector::moved_locked`** (`stamp_bake.rs`, 3.1). `moved_to` and `rotated` are untouched.

### 2.2 App (`wte_app`)

- `StampSettings` (`state.rs`) gains `#[serde(skip)] pub steady: bool`, default **true**. `WTE_WRAP_LAYOUT=centre` (any
  case, spaces ignored; read once in `app.rs` next to `WTE_STAMP_MODE`, logged) sets it false: new stamps are then
  legacy, for the identity sweep. `pub(crate) fn wrap_layout_from_env(Option<&str>) -> bool` with a unit test.
- `StampPlaceTool::projector`: `p.steady = p.mode == SurfaceMode::Wrap && state.tools.stamp.steady`. A new Project stamp
  never carries the flag, so plain projected projects keep `min_reader_version` as today.
- The selected stamp's mode selector (`tool_options.rs:809-811`): Project -> Wrap sets `steady = state.tools.stamp.steady`
  in the same edit; Wrap -> Project keeps the flag (like the other options). One history entry, as today.
- Checkbox **"Steady wrap"** (`tool_options.rs`, new `steady_control(ui, mode, steady) -> Option<bool>`, drawn directly
  under the mode selector by `tool_surface_options` for the tools and by the selected stamp's block): enabled in Wrap,
  greyed out in Project with the existing `WRAP_ONLY_HOVER`. Hover text: "Keeps the picture's angle while you drag it and
  lays it around small raised parts instead of over them. Off: the layout of earlier versions." For a selected stamp a
  click is one `Commit::Final` edit.
- One panel line for a selected steady stamp with `islands > 0`: "Pressed over 1 small raised part" / "... N small
  raised parts" (from `stamp_wrap_steady`; drawn after `wrap_stats_lines`; no line otherwise).
- `Drag` (`transform.rs:24-43`) gains `lock: Option<Lock>`, `struct Lock { s: egui::Vec2, from_right: bool }` (3.1).
  Drag state only, never saved.

---

## 3. Algorithms

### 3.1 T: the screen-locked drag (`Projector::moved_locked`; every wrapped stamp, steady or not)

```rust
/// Same decal at another surface point, its up direction kept as seen along `view`: `up = w - view (w.n)/(view.n)`
/// normalised (`w` = the reference direction in the camera plane), `right = up x n`, `out = n`.
/// `None` when the surface is seen edge-on (|view.n| < LOCK_MIN_FACING) or the result has no direction.
pub fn moved_locked(&self, position: Vec3, normal: Vec3, w: Vec3, view: Vec3) -> Option<Projector>;
pub const LOCK_MIN_FACING: f32 = 0.1;      // |view . n| below this: no frame this drag frame
```
- At press (`TransformTool::start`, Body handle, `Placement::Projected` with `mode == Wrap`): `(cr, cu, f) =
  xf.camera.basis()`, `v0` = the direction of the ray through the gizmo centre, `a` = the start frame's up,
  `w0 = a - v0 (a.f)/(v0.f)`, `s = (w0.cr, w0.cu)`. If `|s| < 1e-4` (up points along the view) the same is done with the
  start frame's right and `from_right = true`. `s` is normalised and stored in `Drag::lock`.
- Each drag frame (`dragged`, Body, Wrap): `w = cr s.x + cu s.y`, `v` = this frame's ray direction, `n` and `position`
  from 3.2 (steady) or `hit.normal`, `hit.position` (not steady). `up' = w - v (w.n)/(v.n)`; fail when
  `|v.n| < LOCK_MIN_FACING` or `|up'| < 1e-4`; `up = up'/|up'|`, `right = up x n`, `rotation =
  Quat::from_mat3(&Mat3::from_cols(right, up, n)).normalize()` (with `from_right`: `right` is the locked axis and
  `up = n x right`). Everything else of the start placement is copied; `backface_cull` is kept (round 6 rule).
- `None` => the frame returns `Some(d.current)`: the stamp stays where the last good frame put it.
- Why it is exact: `up'` differs from `w` by a multiple of the ray direction, so both project to the same screen
  direction, under perspective too. At the press point with the start normal it returns the start frame (so a drag that
  does not move changes nothing). It depends only on the start frame, the camera and `n`: no facet-to-facet jumps, no
  drift, no pole on a dome top, and drags under one camera compose.
- Project stamps: the existing lines, verbatim. The Rotate knob, the corners, the wheel and `rotated_and_moved_to` are
  untouched. Depth auto-fit still runs for wrapped stamps as today.

### 3.2 The footprint probe (`footprint.rs`; steady stamps only: drag, placement, hover)

```rust
pub struct FootprintProbe { pub normal: Vec3, pub origin: Vec3, pub kept: u32, pub centre_dropped: bool }
impl Document {
    /// `centre` = the cursor ray; `right`, `up` = two unit directions across it (the camera's); `m` = the smaller
    /// half size of the picture as baked. `None` when the centre ray hits nothing (as today: no move, no placement).
    pub fn footprint_probe(&self, centre: &Ray, right: Vec3, up: Vec3, m: f32) -> Option<FootprintProbe>;
}
pub const PROBE_RINGS: [(f32, u32, f32); 2] = [(0.45, 6, 0.0), (0.85, 12, 15.0)];  // radius / m, count, first angle (deg)
pub const PROBE_MIN_KEPT: u32 = 7;   pub const PROBE_NORMAL_DEG: f32 = 15.0;
pub const PROBE_DEPTH_FLOOR: f32 = 0.1;  /* x m */   pub const PROBE_DEAD_BAND_DEG: f32 = 0.5;
```
1. 19 rays: the centre ray, then per ring `count` rays with the **same direction** and the origin moved by
   `rho m (cos a right + sin a up)`. Each through `Document::raycast` (hidden objects passed through, `Cull::None`).
   Sample = `(hit.position, hit.normal)`. Fixed order: centre, inner ring, outer ring, ascending angle.
2. Fewer than `PROBE_MIN_KEPT` hits => `normal = centre.normal`, `origin = centre.position`, done.
3. Normals: `nbar` = the normalised sum; `d_i` = the angle of sample i to `nbar`; drop `d_i > max(2 x median(d),
   PROBE_NORMAL_DEG)`; `nbar` again from the rest.
4. Heights: frame `z = nbar`, `x` = `right` projected off `z` and normalised (fallback `up`), `y = z x x`, origin = the
   kept positions' mean. Least squares (f64, 4 x 4 normal equations) of `h = a + b x + c y + d (x^2 + y^2)` over the kept
   samples; residuals `r_i` for **all** samples; drop `|r_i| > max(3 x 1.4826 x median|r|, PROBE_DEPTH_FLOOR x m)`. If
   this dropped any sample, steps 3-4 run once more on the survivors (two rounds, fixed).
5. Fewer than `PROBE_MIN_KEPT` kept, or a singular fit => step 2's fallback.
6. `normal = nbar`. Dead band: when the centre sample is kept and `nbar` lies within `PROBE_DEAD_BAND_DEG` of
   `centre.normal`, `normal = centre.normal` (a smooth surface behaves bit for bit as today).
7. `origin = centre.position` when the centre sample is kept; else (`centre_dropped`) the centre position moved along
   `-z` onto the fitted paraboloid at its own `(x, y)`. Aiming anywhere on a rod puts the centre at the rod's foot.

App side (`tools/` shared helper `steady_frame(state, xf, ray, m) -> Option<(Vec3 position, Vec3 normal)>`): `m` =
`min(|half.x|, |half.y|)` of the **bake placement** (`Document::bake_placement(id)` for a placed stamp: sticker styles
grow it; the tool's half size at placement). Used by `dragged` (steady stamps), `StampPlaceTool::projector` (when
`mode == Wrap && tools.stamp.steady`: `from_surface(origin, normal, camera up, ..)`, then as today), and therefore by the
hover outline. Text: the probe is centred on the click; `anchored` then shifts the origin as today. 2D / UV placement and
Project placement do not call it.

### 3.3 B1: the base fit (`wrap_base.rs`; top of `wrap_param_from`, only when `p.steady`)

Constants: `BASE_RADIUS 0.9`, `BASE_HALF_LEN 2.0`, `BASE_MIN_INLIER 0.5`, `BASE_MIN_DISC 0.3`, `BASE_MAX_RMS 0.15`,
`TUKEY_C 4.685`. `r_min = min(reach[0], reach[1])`, `r_max = max(..)` of the **bucketed** reach; `r_f = BASE_RADIUS x
r_min`; `L = BASE_HALF_LEN x r_max`.

1. **Collect.** `bvh.query_sphere_dist(origin, sqrt(r_f^2 + L^2))`, sorted by triangle id; keep a triangle when it is not
   collapsed in the welded graph, its centroid lies within `r_f` of the axis (through `origin` along the stored `out`)
   and within `L` along it. Two sets: **fit set** `geo . out > 0`; **feature set** `geo . out > -0.2` (an antenna's
   sides belong to it, the far side of a shell does not). Connectivity is not used, so an unwelded antenna cannot hide
   the dome.
2. **Fit.** Frame `(x, y, z) = (right, up, out)` at `origin`. Per fit-set triangle its centroid `(x, y, h)` with weight
   `area x (geo . out)`. Weighted least squares of `h = a + b x + c y + d x^2 + e x y + f y^2` (6 x 6 normal equations,
   Cholesky, f64, triangle order). Three Tukey rounds: `s = max(1.4826 x weighted median |r|, 1e-6 diag)`, weight x
   `(1 - (r / (TUKEY_C s))^2)^2` inside `TUKEY_C s`, else 0.
3. **Refit once** in the frame of the fitted normal at the axis: `z' = normalize(-b, -c, 1)`, `x'` = `right` projected
   off `z'`, `y' = z' x x'`; collect again around that axis (step 1), fit again (step 2). Exactly two passes.
4. **Results.** `nbar = z'`; `O* = origin + z' a'` (the axis cut with the fitted surface); `sigma_h = max(1.4826 x
   weighted MAD of the inlier residuals, 1e-4 diag)` (no texel term: the layout must not depend on the texture's size,
   round 9 T6); inlier = final weight > 0; `fit(x, y)` for 3.5.
5. **`base_ok = false`** when: fewer than 6 fit triangles or a singular system; inlier weight under `BASE_MIN_INLIER` of
   the fit set's; inlier projected area under `BASE_MIN_DISC x pi r_f^2`; the weighted RMS residual of the whole fit set
   over `BASE_MAX_RMS x r_f`. Then the build is the legacy one plus levelling (3.6).

### 3.4 Which layout: the four cases, the growth seed, the anchor, the hole offset

Let `Lg` = the legacy anchor triangle (nearest `origin`, today's tie rule), `F` = the flagged triangles and the accepted
islands of 3.5 (all found on the welded graph `WrapMesh` restricted to the feature set, before any patch exists), `seed`
= the unflagged inlier triangle nearest the axis (centroid distance; ties: smaller `|h - fit|`, then lower id), `base` =
the unflagged triangles joined to `seed` over welded edges.

| Case | Condition | Layout |
|---|---|---|
| A | `!base_ok` | legacy collect and anchor; levelling |
| B | `base_ok`, no island accepted, `Lg` in `base` | legacy collect and anchor (**bit-identical to legacy up to levelling**); levelling |
| C | at least one island accepted (3.5) | steady anchor; islands pressed; levelling |
| D | no island accepted, `Lg` not in `base`, and `Lg`'s welded part is not `seed`'s part | steady anchor (the picture goes onto the base part); levelling |
| - | no island accepted, `Lg` not in `base`, same welded part (a refused island: a cone the picture mostly covers, a ledge) | as B |

An off-surface `origin` alone (a text stamp's shifted centre) is case B: it keeps today's nearest-point anchor.

**Steady anchor (cases C, D).**
1. `collect_grown(.., seed: Option<GrowSeed>)`, `GrowSeed { centre: O* (f32), tri: seed }`: the reach sphere, the anchor
   offset and the growth start use `centre` and `tri` instead of `p.origin` and the tie search; with Jump small gaps the
   part closure starts at `seed`'s part. `None` is today's code path, unchanged. The `#[cfg(test)]` sphere path is not
   used for steady builds.
2. Islands in the patch are pressed (3.5): `Patch.pos` now holds the base surface there.
3. Spine anchor = the patch triangle nearest `O*` on the **moved** positions (ties within `ANCHOR_TIE x diag`: facing
   `out` most, then lowest id); anchor point `A` = the closest point on it; `nu` = that triangle's moved `geo`, flipped
   to `nu . out > 0`; then today's rule (`turn = arc(out, nu)`, `d` from `right_n` / `up_n`).
4. **Hole offset.** When `|A - O*| > ANCHOR_TIE x diag` (the axis runs through a real hole, e.g. a separate antenna
   standing in an opening of the dome), one layer and an open spine: `a = ((A - O*) . right_n, (A - O*) . up_n)`; the
   reach is grown before bucketing (`along + |a_along|`, `across + |a_across|`), `stop` and the candidate radius follow,
   and `collect_grown` runs a second time with them; the layout is built around `A` exactly as today; then every stored
   corner and every seam-edge end is translated by `a` (before levelling and `make_layer`). `relax`'s picture rectangle
   and `seed_is_exact`'s rectangle use the grown reach. With several turns or a closed spine the offset is not applied
   (`anchor_shift = 0`, the picture's centre is `A`).
5. A plain hole under the centre with no raised part (case B) is today's behaviour: out of scope.

### 3.5 B2: islands (`wrap_base.rs`)

Constants: `ISLAND_SIGMA 4.0`, `ISLAND_MIN_H 0.02`, `ISLAND_SLOPE_DEG 60`, `BLUR_CELL 0.5`, `BLUR_MIN 0.3`,
`ISLAND_MAX_AREA 0.20`, `EMBED_TOL 1e-10`, `EMBED_SWEEPS 2000`.

1. **Height flag.** A welded vertex of the feature set is high when `|h - fit(x, y)| > max(ISLAND_SIGMA x sigma_h,
   ISLAND_MIN_H x r_f)`; a triangle with a high vertex is flagged. On a jagged surface `sigma_h` is large, so roughness
   is never an island.
2. **Slope flag.** Uniform grid over the feature set, cell `BLUR_CELL x r_f`, cells in sorted key order; per cell the
   sum of `area x geo`; `N_s` at a centroid = the sum over the 27 cells round it, divided by the summed area. A
   triangle is flagged when `|N_s| >= BLUR_MIN` and its `geo` is more than `ISLAND_SLOPE_DEG` from `N_s`. A cube edge
   gives 45 degrees and a corner 54.7: neither is flagged. A thin antenna's side normals cancel, the dome's normal
   remains, the sides are flagged.
3. **Components.** `base` as in 3.4. Every other feature-set triangle belongs to a component of non-base triangles
   joined over welded edges.
4. **An island is accepted (welded)** when all hold: every edge on its border is shared with a base triangle and those
   edges form exactly one closed loop (the rim); it is manifold with disc topology (`V - E + F = 1`); none of its
   triangles has a neighbour outside the feature set (it does not run out of the capsule); the rim polygon's area in
   the fit frame is at most `ISLAND_MAX_AREA x 4 reach[0] reach[1]`; at least one of its triangles is flagged. Anything
   else is `refused` and stays real geometry (a wall, a ledge, a cone the picture mostly covers: WA23 keeps its cut).
5. **Re-embedding.** Rim vertices keep their real positions. Interior vertices get fit-frame `(x, y)` from the harmonic
   system with **mean-value weights** `lambda_ij = (tan(alpha_ij / 2) + tan(beta_ij / 2)) / |e_ij|` taken from the real
   3D triangles (positive, so the solve cannot overshoot), Gauss-Seidel in position-rank order until the largest move is
   under `EMBED_TOL x r_f` or `EMBED_SWEEPS`; then `z = fit(x, y)`. If any island triangle comes out with non-positive
   area against its orientation in `(x, y)` (a strongly non-convex rim), the island is `refused` (and with no other
   accepted island the case falls back to B). Otherwise `patch.pos` of the interior vertices is overwritten, and `geo`
   of every triangle and `min_edge` / `max_edge` of every vertex touching a moved vertex are recomputed. `tris`, `tv`,
   the CSR, edge groups, parts, `part_box`, `on_boundary` and `rank` are **not** touched: every triangle is still a real
   mesh triangle, the topology is still a disc (no S5 hole cut), ties still go by the real position order.
6. Spine, front, seams, relaxation and owner grid then run unchanged on the moved positions: the 6.5a rules are
   inherited, not re-proved.
7. **Pressed triangles in the store and the bake.** `WrapLayer::pressed[k]` is true for a stored island triangle. They
   are ordinary owner candidates (their cells count as shown). In `bake_wrapped` a fragment of a pressed triangle skips
   the place owner test (it is always kept): their 3D stretch can exceed the test's `1..4` scale and would drop
   fragments on a tall thin part. Their `stretch` ratio is NaN (left out of the statistic, like slivers) and they do
   not count in `flipped`. E0's spike measures whether the exemption is needed for welded islands (5, E0); for
   projected parts (item 8) it always is.
8. **A separate island part with Jump small gaps on.** A welded part of the feature set, other than `seed`'s, all of
   whose triangles lie in the feature set, at least half of whose area is flagged, and whose projected area in the fit
   frame is at most `ISLAND_MAX_AREA x 4 reach[0] reach[1]`, is an accepted island of kind *projected*: it is never a
   jump target (pre-marked entered); after the relaxation its vertices get layout positions from the least-squares
   affine map (fit-frame `(x, y)` -> layout) over the laid base triangles within three part radii of its axis, `g` =
   the largest `g` of those triangles; its triangles are stored `pressed`. With Jump off the part is not in the patch
   and stays bare (D7).
9. The direct mesh readers of 1.1 keep the real positions: growth is by real distance, the bury index and the owner's
   3D points are real, `surface_of` returns real surface points (so the ring tests measure where the picture really
   lies), and the bake's level of detail uses the real area (a pressed triangle is magnified, never minified).

### 3.6 B3: levelling (`wrap_base::level`; in `wrap_param_from` after the relaxation, before `make_layer`)

Constants: `LEVEL_WINDOW 0.5`, `LEVEL_MIN_DEG 0.25`, `LEVEL_MAX_DEG 15`. Runs only when `p.steady`, the turn was relaxed
(`seed_is_exact` false), there is one layer, and the spine did not close (`!met_itself && !passed`). In every case A-D.

1. Per laid, non-degenerate, non-pressed triangle `t` with layout corners `q` and patch corners `P`: `X3` = the 3D image
   of the layout's x axis (`[q1 - q0, q2 - q0] (al, be)^T = (1, 0)`, `X3 = al (P1 - P0) + be (P2 - P0)`; `orient` < 0
   mirrors); `xh = X3 - out (X3 . out)`; `phi_t = atan2(xh . up, xh . right)` with the stamp's stored `right, up, out`.
2. Weight `w_t = area3 x max(0, geo_t . out) x max(0, 1 - (d_t / rho)^2)^2`, `d_t` = the layout distance of the
   triangle's centroid from (0, 0), `rho = LEVEL_WINDOW x min(reach)`. The window makes the angle continuous as
   triangles enter and leave.
3. `phibar = atan2(sum w sin phi, sum w cos phi)`. Skipped when the weight sum is under `1e-12 diag^2`, fewer than three
   triangles count, or `|phibar| <= LEVEL_MIN_DEG`.
4. Apply: `theta = clamp(phibar, +-min(LEVEL_MAX_DEG, asin(min(1, 0.5 across / along))))`; every stored corner and
   every `SeamEdge` end becomes `R(theta) q`. A rigid turn about the picture's centre: lengths, areas, `g`, flips and
   the centre are unchanged. The sign is pinned by a test: measured again after the turn, `|phibar| < 0.01` degrees.
5. `level_deg = theta`. An exact seed is never turned, so planes, cylinders, cones, folds and box edges stay exact.

### 3.7 The spine axis of a near-square picture (steady only; `reach_of`)

Today `spine_y = hh > hw`: a circle (`hw == hh`) lies along x and flips to y after the slightest uneven scale. In steady
mode `spine_y = hh > NEAR_SQUARE x hw` with `NEAR_SQUARE = 1.25`: a picture within 25 % of square always takes x. `p.steady`
is known to `reach_of`; `serves_with` already compares the axis. With `steady` false the rule is today's, bit for bit.

### 3.8 Edge cases (each has a test in the package named)

| Case | Behaviour | Package |
|---|---|---|
| Cube edge, cube corner (the Cube sample) | case A or B: legacy layout, WA5 / WA23 results; screen-locked drag; levelling only when relaxed | S1, S2, S4 |
| Thin tube or rod narrower than the picture | `base_ok` false (disc share) or no island: legacy + levelling | S2 |
| Very large picture on a ball | fit poor at the rim; any flagged ring runs out of the capsule or has two loops: refused, legacy + levelling | S2, S3 |
| Hole under the centre, no raised part | case B: today's behaviour | S2 |
| Separate antenna standing in a hole of the dome | case D with the hole offset | S2 |
| Separate antenna, Jump off | case D: the dome gets the whole picture, the antenna none | S2 |
| Separate antenna, Jump on | case C, projected part: dome as dome-only, antenna pressed | S3 |
| Welded antenna; cursor on its tip, its side, beside it | case C; the probe drops the centre to the foot | S1 (probe), S3 |
| Old stamp ticked steady whose stored `out` is an antenna's side normal | fit fails: case A until it is dragged once | S2 (test), hand test text |
| Text stamps | same path; off-surface centre is case B; curve-point drag untouched; B4 never applies | S1, S3 |
| Sticker stamps | reach and probe from the bake placement (`sticker/pipeline.rs:55-69`), bucketed | S1, S3 |
| 2D / UV stamps, Project stamps | no code path touched | all |
| Circle at `hw == hh` after an uneven scale | 3.7 | S2 |
| Overlap turns, closed spines | no levelling, no hole offset; islands still pressed | S3, S4 |

---

## 4. Limits

### 4.1 Thresholds and the rule for adjusting them

Every angle and roundness figure in `docs/notes/wraplock/` comes from a numpy model, not from a run. Package E0 measures
the old path on the real fixtures and fixes the final limits. The proposals are the tables of section 5. The rule:

1. A test whose row says **old path must fail** computes both paths on the same fixture and asserts `new <= L` **and**
   `old >= 2 L` (a factor of two, so the fault is seen clearly and not by noise).
2. E0 may lower any `L`. E0 may raise an `L` by at most 50 % over the proposal, and only while rule 1 still holds.
3. If the old path does not reach `2 L` on a fixture, the **fixture is made harder** (a coarser mesh, a longer path, a
   steeper view, a taller antenna), never softer, until it does. `L` is never moved to make a weak fixture pass.
4. Limits without an old-path column (exactness, bit equality, round trips, performance) are fixed by this plan. Only
   the main session changes them.
5. After E0 the limits are frozen in `docs/notes/wraplock/e0.md`, section "Limits". A later package that misses one
   stops and reports with its numbers; that report is the input of the S5 decision (5, S5).

### 4.2 Time

| Line | Limit | Measured by |
|---|---|---|
| Drag frame, steady wrapped stamp (UI thread, max) | <= the same drag of a Project stamp + max(30 ms, 25 %) | app perf test, scenario frame spans |
| 19 probe rays | reported (expected well under 1 ms on the Sphere sample; measured on `high_poly_sphere.obj` when present) | E0, S1 |
| No UI frame during a drag | over 50 ms (the sticker gate's frame rule) | scenario `wrap_steady`, `tools/sticker/frame_spans.py` |
| One parameterization with steady on | <= 1.10 x the legacy one + 2 ms, best of five, per mesh of the perf list | `perf_steady_overhead_within_10_percent` |
| `perf_wa7_parameterizations_within_200_ms`, `perf_check_a_own_meshes_within_200_ms` | 200 ms, unchanged (sticker gate: 137.7 / 90.5 ms) | existing |
| The same two mesh sets with steady on | 200 ms | `perf_steady_parameterizations_within_200_ms` |
| ABeautifulGame Final, Jump off | <= 1.0 s (stable gate: 512 ms param) and <= 1.10 x the E0 exe | gate timing table |
| high_poly_sphere Final | <= 1.10 x the E0 exe | gate timing table |
| Sphere sample `workflow_path` move / scale / rotate | <= 1.10 x the E0 exe | gate timing table |

The round-9 absolute lines that were never met and never decided stay informational; the gate reports them next to the
E0 exe's numbers and judges only the ratios above.

---

## 5. Work packages

Order: **E0 -> S1 -> S2 -> S3 -> S4 -> (S5 decision) -> S6 -> Gate**. Each package: one builder, then one checker (a
different agent, Opus), notes `docs/notes/wraplock/build-<pkg>.md` and `check-<pkg>.md` (LF). Every builder ends with
`test --workspace`, clippy, the release build and the identity run of 5 S6 (b) step 2; every checker repeats them.
Test names start `steady_` (core), `perf_steady_` (ignored perf), `measure_e0_` (ignored measurements).

### E0 - Measure first (no behaviour change)

- **Files.** `samples.rs` (builders, public: the scenario needs them); new `wrap_steady_tests.rs` + `lib.rs` line;
  `wrap_param.rs` (one `#[cfg(test)]` hook, below); `docs/notes/wraplock/e0.md`; `tools/wraplock/jobs_identity.txt`,
  `tools/wraplock/jobs_sweep17.txt`. Commit also the eight notes of `docs/notes/wraplock/` (untracked today; check LF).
- **Builders** (`samples.rs`):
  - `faceted(raw: &RawMesh) -> RawMesh`: every triangle's `normals = Some([face normal; 3])`.
  - `lathe(profile: &[(f32, f32)], seg: u32, material: &str) -> RawMesh`, factored out of `lathe_piece`
    (`samples.rs:1153-1222`). `lathe_piece()` must return the same mesh bit for bit: a test hashes positions, UVs and
    triangle order **before** the refactor and asserts the constant after it.
  - `enum Antenna { None, Welded, Separate, SeparateInHole }`, `dome_antenna(kind) -> RawMesh` and
    `dome_antenna_with(kind, r, h)`: a spherical cap of radius 1 about +Y from the pole to 60 degrees (open rim), 48
    segments, profile steps <= 0.04; antenna radius `r = 0.04`, height `h = 0.3`, rings every 0.05. Welded: one lathe
    profile (cap in to radius `r`, up the side, top disc to the pole). Separate: the full cap plus a closed cylinder
    whose bottom lies 0.005 inside the dome, no shared vertex position. SeparateInHole: the cap open at radius 0.05, the
    same cylinder through it. None: the full cap. One UV island per part; no explicit normals. Material "Dome".
  - `arrow_picture(size)`, `ring_picture(size)` (`PixelBuf`; an upward arrow; an annulus between 0.6 and 0.8 of the half
    size with a tick at the top) for the scenario and the ink tests.
  - Check that `bumpy_sphere(1, 0, 0.0)` is valid input (an icosphere); if not, the icosphere cases use
    `faceted(uv_sphere(5, 3, 1.0))`. Say which in the note.
- **Harness** (`wrap_steady_tests.rs`, all `pub(crate)` helpers):
  - `Cam { right, up, forward }` (orthographic test camera) and `drag_line(doc, cam, from, to, n) -> Vec<(Ray, Hit)>`.
  - `screen_angle(p: &Projector, cam) -> f32`; `surface_angle(doc, id, at: Vec2, cam) -> Option<f32>` (the picture's up
    at local point `at`: `stamp_wrap_surface(id, at)` and `(at + (0, 0.05 hh))`, the difference projected to the screen).
  - `angle_run(..) -> AngleRun { step_max, drift_max }` at the centre and at `(+-0.8 hw, 0)`, for a drag rule given as a
    closure (old: `moved_to`; new: `moved_locked`).
  - `ring_stats(doc, id, rho) -> Ring { roundness, mean, none }`: 64 samples at `rho x hw`, each mapped with
    `stamp_wrap_surface`; radius = the great-circle distance on the unit dome from the picture centre's surface point;
    `roundness = (max - min) / mean`.
  - `dome_layout_diff(doc_a, id_a, doc_b, id_b)`: per dome vertex beyond the antenna radius + 10 %, the distance between
    its layout positions (`stamp_wrap_local`), as p95 and max over `hw`.
  - `steady_fingerprint(&WrapParam)`: the existing layer / owner / stats bits plus `SteadyInfo` and `pressed`.
- **Baseline numbers** (`measure_e0_*`, ignored, each prints one table row; all on the **old** path):
  1. J1/J2: screen angle of the `moved_to` frame over 48 positions on a diagonal screen line: `faceted(uv_sphere(8, 6))`,
     `rough_field(24, 0.35, 7)`, the control `uv_sphere(64, 32)`, `seam_cube(1.5)` across an edge and round a corner.
  2. J3-J5: the on-surface picture angle (legacy parameterization) at the centre and at +-0.8 hw on the same paths.
  3. Composition: a closed loop of 5 `moved_to` drags; the angle left over.
  4. Centre on a coarse vertex: rows left of the centre against right of it.
  5. Rings: `dome_antenna` Welded / Separate / None x Jump off / on x centre on the tip, on the side (0.15 up the rod),
     beside (0.25 hw from the axis); roundness and mean at 0.5 and 0.8; `None` count; seams; dome coverage.
  6. Time: legacy parameterization (best of five) on every fixture above and on the WA7 / check_a sets; 19 raycasts on
     the Sphere sample and on `test-assets\shapes\high_poly_sphere.obj` when present.
- **Spike: re-embedding through `Patch.pos`.** A `#[cfg(test)]` thread-local hook in `wrap_param_from`, called once after
  the collect with `&mut Patch` (no hook installed: nothing runs; not compiled outside tests). The spike test installs a
  function that moves the Welded antenna's vertices (chosen by hand: within 0.05 of the axis) onto the unit sphere with
  the harmonic weights of 3.5 item 5, recomputes `geo` / `min_edge` / `max_edge`, and reports: ring roundness and
  `dome_layout_diff` against dome-only; `seams`, `flipped`, `cg_iters`; the share of the antenna's texels inside the
  picture that receive ink, with and without the owner exemption (3.5 item 7), for `h / r` = 7.5 and 25; the lowest and
  highest mip level sampled on the antenna; whether the S4 cone rule fires at the rim. **Go / no-go for S3** in the
  note: go when the ring is within the proposed limits of S3 and no invariant of `Patch` had to change; otherwise the
  note says what broke and S3 is not started before the main session answers.
- **Baselines for later packages.** The release exe of E0 (it behaves as ef3fab4) is copied to
  `target\wraplock\bin\wte_e0.exe`; its outputs for `tools/wraplock/jobs_identity.txt` (the lines of
  `tools/sticker/jobs_identity.txt` plus `stamp`, `text`, `workflow_path`, `fuzz_path` with `WTE_STAMP_MODE=wrap`) go to
  `target\wraplock\baseline\identity\`; its outputs for `jobs_sweep17.txt` (the 17 models of the stable gate's wrap
  sweep, `docs/notes/stable/fix_wrap_2.md`, `docs/reports/STABLE_GATE_REPORT.md`; `wrap_surface` step 10, Jump off and
  on) go to `target\wraplock\baseline\sweep17\`. Old-machine paths in the job lists are adjusted, not run.
  E0 also records, as a constant in a new passing test, the manifest hash of the format-3 fixture's re-save
  (`tests/fixtures/project/v3_roundtrip.wtep` loaded and saved by the E0 code) for S1's `steady_old_files_open_off`.
- **`e0.md`** holds: the tables, the hardware line, section "Limits" (every limit of S1-S4 fixed by rule 4.1, with the
  old-path value next to it), the spike verdict, `base_ok` measured on cube edge / corner / thin tube (C6), and whether
  the probe's `PROBE_DEPTH_FLOOR` separates the antenna from the facets of the faceted ball (the residuals of both).
- **Tests.** Passing: `lathe_piece_is_unchanged`, `faceted_normals_are_face_normals`, `dome_antenna_variants_are_sound`
  (closed loops, part counts 1 / 2 / 1 / 2, no degenerate triangle, UVs inside 0..1), `the_spike_hook_is_inert_by_default`
  (two fingerprints equal). Ignored: the `measure_e0_*` rows and the spike.
- **Checker.** `git diff --stat`: only the files above. The non-test code is unchanged except the builders: the identity
  run of the new exe against itself rebuilt from ef3fab4 is not possible (no old exe is run), so the checker proves it by
  reading the diff and by the unchanged test fingerprints. Re-runs three of the measurements and compares to the note
  within 2 %. Tries to break the builders: `faceted` on a mesh with a degenerate triangle; `dome_antenna_with` at
  `r = 0.01, h = 1.0`. Confirms every limit in "Limits" obeys 4.1 (old >= 2 L where required).

### S1 - The steady drag, the flag, the file, the panel

- **Files.** Core: `stamp.rs`, `stamp_bake.rs` (`moved_locked`, `from_surface`), new `footprint.rs`, `lib.rs`,
  `wrap_param.rs` (`WrapParam::steady`, `serves_with`, `SteadyInfo` type and accessor returning the default for now),
  `doc_stamps.rs` (`stamp_wrap_steady`), `project/manifest.rs`, `project/save.rs`. App: `state.rs`, `app.rs`,
  `tools/transform.rs`, `tools/stamp_place.rs`, a shared `steady_frame` helper in `tools/`, `panels/tool_options.rs`,
  `control_sweep/panel_tests.rs` (new tests only).
- **Content.** 2.1 (without `pressed` and the layout), 2.2, 3.1, 3.2. The core layout ignores `steady` in this package:
  a steady stamp bakes exactly like a legacy one, but it has the locked drag, the probe, the flag in the file and the
  reuse key.
- **Core tests.**

| Test | Limit | Old path must fail |
|---|---|---|
| `steady_moved_locked_keeps_the_screen_angle` | 1,000 seeded random normals and view rays (perspective rays included): screen angle within 1e-4 rad of the start; `None` below `LOCK_MIN_FACING`; at the start point with the start normal the start frame comes back within 1e-6 | - |
| `steady_moved_locked_drags_compose` | a closed loop of 5 drags returns within 1e-5 rad | `moved_to` leaves >= 2 x 1e-2 rad on the same loop (E0 row 3) |
| `steady_moved_locked_has_no_pole` | 360 positions round a dome top: step <= 1e-4 rad | - |
| `steady_probe_on_a_smooth_ball_is_the_hit` | dead band: `normal == hit.normal`, `origin == hit.position`, bit for bit, at 64 points of `uv_sphere(64, 32)` | - |
| `steady_probe_averages_facets` | faceted ball, 48 positions: the step of `normal` <= half the step of `hit.normal` (E0 fixes the factor) | - |
| `steady_probe_drops_an_antenna_hit` | Welded and Separate dome: cursor on the tip and on the side from a 45-degree view: `centre_dropped`, `normal` within 3 degrees of the dome's normal at the foot, `origin` within `1.5 r` of the foot | `hit.normal` is >= 60 degrees off on the side |
| `steady_probe_edge_cases` | no hit => `None`; fewer than 7 hits (a picture hanging over the model's edge) => the hit; a thin rod alone => the hit; hidden objects are not sampled | - |
| `steady_probe_is_deterministic` | two runs, bit-equal | - |
| `steady_flag_round_trips` (in `manifest.rs` tests, WA13's pattern, a **new** test) | key present only when true; unknown-free load; Project stamp with the flag keeps it | - |
| `steady_required_reader` | 4 for a wrapped steady stamp and for a Project stamp keeping the flag; unchanged (1 / 2 / 3 / 4) without | - |
| `steady_old_files_open_off` (`tests/project_roundtrip.rs`, new) | the three frozen fixtures: every projected stamp `steady == false`; a format-3 file re-saved is byte-equal to its re-save before this package (hash recorded by E0) | - |
| `steady_is_part_of_the_reuse_key` | a parameterization made with the flag off does not serve the same placement with it on, and the reverse | - |

- **App tests** (`transform.rs`, `stamp_place.rs`, `panel_tests.rs`, `state.rs`):
  - `a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`: `ToolController` press / drag / release over 24 frames on
    a faceted ball document and across an edge of the Cube sample; the frame's screen angle stays within 0.1 degree; one
    history entry; no parameterization built inside a frame (`ensure_wrap_param` false); gizmo within 3 px of the target
    when the centre is not dropped. Runs for a steady and for a legacy wrapped stamp (D3: both get the lock). The same
    path with `moved_to` (called directly) turns by at least the E0 figure (old path fails).
  - `a_projected_drag_is_unchanged`: 24 frames of a Project stamp's drag equal `start.moved_to(hit.position,
    hit.normal)` bit for bit (hard rule 1).
  - `a_drag_over_an_antenna_centres_on_its_foot`: dome + antenna document, cursor on the rod's tip and side: origin
    within `1.5 r` of the axis on the dome; the gizmo's distance from the cursor is reported (C7).
  - `new_wrapped_stamps_are_steady_and_projected_ones_are_not`: placement in both modes, Stamp and Text tools, a
    sticker source; with `wrap_layout_from_env(Some("centre"))` nothing is steady.
  - `the_steady_checkbox`: greyed out in Project, one history entry per click in Wrap, Project -> Wrap sets it, Wrap ->
    Project keeps it, a locked stamp ignores it; the tool settings queue no action. The two existing panel tests
    (`panel_tests.rs:1597, 1675`) are not edited and stay green.
  - `hover_click_and_drag_agree`: the hover outline's frame, the placed frame and a zero-length drag's frame are equal.
  - `perf_steady_drag_frame` (ignored): 4.2 line 1 on the Sphere sample and, when present, `high_poly_sphere.obj`.
- **Scenario.** None new. The identity run (5 S6 b, step 2) must pass.
- **Checker.** Reads the lock formula against 3.1 and the probe against 3.2. Tries: a drag that starts with the stamp's
  up along the view ray; a drag through the silhouette and back; a drag with the camera in perspective and in a steep
  view; a back-face hit; a wheel rotate in the middle of a drag; Esc; Save during a drag (one Final); undo / redo after a
  drag (exact quaternion back); pen and companion input (same pointer path: one test each through their routers if a
  harness exists, else read the path and say so); a text stamp with an off-centre anchor; a sticker stamp with a wide
  stroke style (the probe's `m` is the bake size). Confirms no Project file gains `min_reader_version` (save a project
  with one projected stamp placed after Wrap was selected and deselected: still 1). Greps for any struct literal or
  hash that now sees `steady` and should not.

### S2 - Base fit, growth seed, anchor, hole offset, near-square axis

- **Files.** New `wrap_base.rs` (fit, flags, components: the parts of 3.3 and 3.5 items 1-4 needed to decide the case),
  `wrap_param.rs` (`wrap_param_from` branch on `p.steady`, `collect_grown` seed parameter, `reach_of` 3.7, the
  translation of 3.4 item 4, `SteadyInfo` filled), `wrap_steady_tests.rs`.
- **Content.** 3.3, 3.4 (cases A, B, D complete; case C is detected and, until S3, treated as B), 3.7.
- **Tests.**

| Test | Limit | Old path must fail |
|---|---|---|
| `steady_base_fit_on_known_surfaces` | plane: `nbar` exact to 1e-9, `sigma_h` at its floor; unit sphere, `r_f = 0.3`: `nbar` within 0.1 degree, `O*` within 1e-3; `rough_field`: `base_ok`, `sigma_h` within 30 % of the noise's MAD | - |
| `steady_base_fit_refusals` | a rod thinner than `0.2 r_f`, a picture with under 30 % of its disc on the model, a mesh edge at the centre: `base_ok == false`; cube edge and corner: either value, recorded | - |
| `steady_equals_legacy_without_a_feature` | plane, cylinder (WA1's), cube edge and corner (WA5's), flat grid, `uv_sphere(64, 32)` before levelling exists: fingerprints **bit-equal** flag on / off (pictures outside the aspect band of 3.7); WA1's truth 99.9 % within 2/255 with the flag on | - |
| `steady_separate_antenna_still_paints_the_dome` (Jump off; centre on the tip and on the side) | dome coverage >= 0.95 of dome-only; `steady_anchor` | legacy: dome coverage <= 0.05 |
| `steady_ring_is_round_separate_jump_off` | roundness at 0.5 and 0.8 <= dome-only + 0.02; mean within 2 % of dome-only; no `None`; seams 0 | legacy: no ring on the dome at all (`None` >= 60 of 64) |
| `steady_hole_under_the_centre` (`SeparateInHole`, Jump off) | ring centre within 0.02 hw of the axis; roundness <= dome-only + 0.03; `anchor_shift` within 10 % of the hole's radius | with the offset disabled by a test knob the centre is >= 0.08 hw off |
| `steady_plain_hole_is_legacy` | a dome with a hole and no antenna: bit-equal to the flag off | - |
| `steady_near_square_keeps_the_spine_axis` | `hh / hw` in {1, 1.01, 1.2}: x axis; 1.3: y; a cylinder picture at 1.2 is still exact (WA1's limits); ring samples move <= 0.02 hw between 1 and 1.01 on the dome | legacy: the axis flips at 1.01 |
| `steady_reuse_equals_fresh_within_the_bucket` | w1's pattern (`wst:234`) with the flag on, on the dome with a separate antenna and on the hole fixture: fingerprints bit-equal for 5 sizes in one bucket | - |
| `steady_serial_equals_parallel` | WA9 / WA26's pattern with the flag on, 1 and 8 threads, every fixture of this table | - |
| `steady_never_sees_a_hidden_object` | the antenna hidden: the result equals dome-only bit for bit; the dome hidden: no parameterization on it | - |
| `steady_old_side_normal_falls_back` | flag on with `out` = an antenna side normal: case A, legacy fingerprint | - |
| `perf_steady_overhead_within_10_percent`, `perf_steady_parameterizations_within_200_ms` (ignored) | 4.2 | - |

- **Checker.** Derives the normal equations independently and compares the fit on three random quadrics. Tries to break
  the case decision: a picture exactly on a bucket boundary; an origin 1e-7 above the surface; a two-material model; a
  mesh with duplicated (unwelded) faces; NO_UV triangles in the capsule; a 3,000,000-triangle limit case is not run but
  the query radius is compared with the legacy collect radius (the count must not exceed 2 x). Runs the whole WA28
  comparison (sphere path against graph path) to confirm it is untouched. Confirms case B is entered on the 17-model
  sweep wherever no island exists (log line "steady: case B") and that those models' metrics equal the flag-off run.

### S3 - Islands pressed onto the base (highest risk)

- **Precondition.** E0's spike verdict is "go", or the main session has answered its findings.
- **The main session's answer (2026-11-30 / 2026-12-01; DESIGN.md section 8; binding for S3 and recorded by its
  builder).** The user chose *full smoothing*: every steady build on a curved surface relaxes to convergence (a
  relative-change stop with an iteration / CG cap; legacy keeps its 12 iterations; exact seeds still early-out); about
  2 x the wrap time on curved surfaces accepted, the worst case capped at 2.5 x the legacy relax time; measured and
  recorded on the dome, WA7 / check:A, ABeautifulGame (Final within its 1.0 s line) and the drag preview cadence. A
  plain dome's pole ring must be round too (new test `steady_dome_alone_ring_is_round`: <= 0.05 on 48 / 64 / 96
  segments, both frames; legacy fails on 48 at 0.31). The anchor is the base triangle nearest O*, never a pressed one,
  with S2's hole-style offset. Pressed triangles skip the owner test. Limits replacing e0.md section 5: ring roundness
  <= the converged same-mesh dome alone + 0.02 (48 / 64 / 96 segments, both frames, h / r 7.5 and 25);
  `steady_dome_layout_equals_the_dome_alone` p95 <= 0.05 hw, max <= 0.10 hw against the converged dome alone (old path
  >= 2 x). The hole case: the hole the axis runs through is filled for S5 in a steady build with a steady anchor;
  `steady_hole_under_the_centre` with centre <= 0.04 hw, roundness <= converged dome alone + 0.05, `anchor_shift` within
  10 %, the old side >= 2 x; un-ignored. Every comparison uses the same-mesh dome with the antenna hidden, relaxed the
  same way. Item 8 of 3.5 reads "the part's triangles inside the capsule's feature set". S3's build note
  (`docs/notes/wraplock/build-S3.md`) lists what was built against each line and its deviations (uniform embedding
  weights instead of mean-value ones, the base fit's robust start, the hole offset without a grown reach).
- **Files.** `wrap_base.rs` (3.5 items 4-8), `wrap_param.rs` (apply the embedding after the collect, the projected
  parts after the relaxation, `pressed` into the layer, NaN stretch, the jump pre-mark), `wrap_relax.rs` (only if the
  projected parts need the laid base triangles exposed: read-only accessor), `wrap_bake.rs` (the `pressed` exemption:
  one branch, taken only when `pressed` is not empty), `panels/tool_options.rs` (the "Pressed over ..." line),
  `wrap_steady_tests.rs`.
- **Content.** 3.5, case C of 3.4.
- **Tests.**

| Test | Limit (proposed; E0 fixes) | Old path must fail |
|---|---|---|
| `steady_ring_is_round_over_an_antenna`: Welded, Separate x Jump off / on x centre on the tip, the side, beside; 64 samples at 0.5 and 0.8 | roundness <= dome-only + 0.02; mean within 2 % of dome-only; no `None`; seams 0 | legacy roundness >= 0.2 on the tip and side cases (>= 2 L after E0) |
| `steady_dome_layout_equals_the_dome_alone` | dome vertices beyond the antenna + 10 %: difference <= 0.01 hw at p95, <= 0.03 hw max | legacy >= 0.06 hw at p95 with the centre on the tip |
| `steady_centre_moves_do_not_reshape` (9 origins on and round the antenna, each through the probe) | ring centre within 0.02 hw of the probe's origin; ring angle within 2 degrees | - |
| `steady_the_antenna_shows_the_middle_of_the_picture` | Welded and Separate + Jump on, `h / r` 7.5 and 25: >= 0.98 of the antenna's texels under the picture carry ink; their picture points lie within `1.5 r` of the centre; no fragment dropped by the owner test | legacy with the centre beside: a bare slit (`lost_cut` > 0) |
| `steady_cone_tip_and_cube_corner_keep_legacy_layout` | `islands == 0`; fingerprint equal to the flag off (before levelling) / stats equal after it; WA23's limits hold with the flag on | - |
| `steady_riveted_plate` (`riveted_plate`, centre on a rivet's tip) | ink 0.95-1.10; rows within +-2 degrees; seams 0 | - |
| `steady_ledge_wall_and_big_cone_are_not_islands` | a step (`step_corner`), a wall at the picture's edge, a cone covering 40 % of the picture: `islands == 0`, `refused >= 1` where flagged | - |
| `steady_a_folding_rim_is_refused` (a star-shaped rod, 5 deep notches) | no flipped pressed triangle is ever stored: either pressed without flips or `refused` and legacy | - |
| `steady_sunken_island` (a dimple: the antenna's profile mirrored inward) | as the ring test | - |
| `steady_island_size_limit` | an island at 19 % of the picture is pressed, at 21 % refused; **no flicker**: over 48 drag positions the island is pressed in all or in none within one reach bucket | - |
| `steady_text_and_sticker_stamps_over_an_antenna` | a text stamp (baseline straight: row angle spread <= 2 degrees) and a sticker stamp with a 12-px stroke: ring / row limits as above; reach from the bake placement | - |
| `steady_overlap_and_closed_spines_with_an_island` | a rod with a rivet, picture longer than the way round, Ends meet and Overlap: no panic, WA16 / WA18-style coverage within 2 % of the flag off, island pressed | - |
| reuse, serial = parallel, hidden objects | the S2 tests extended to the Welded fixture and Jump on | - |
| `perf_steady_*` | 4.2, now with the Welded fixture in the perf list | - |

- **Checker.** Reads 3.5 against the code line by line; confirms `Patch.tris`, `tv`, CSR, `rank`, `part_box` are not
  written after the collect. Confirms by test that a layer without islands is byte-equal to the same layer built with
  the flag off (case B) and that `pressed` is empty there. Tries to break it: two antennas under one picture; an
  antenna on the picture's border (half inside the capsule); an antenna at a UV seam; an antenna whose rim lies on a
  mesh boundary; a non-manifold fin; a mushroom (undercut); a rivet field of 100 rivets under one picture (time!); the
  island exactly on a reach-bucket change during a scale; hiding the antenna object between a Preview and its Final (the
  job's cache rule, 6.5a first paragraph); Jump on with the antenna 0.9 x and 1.1 x the jump gap away. Looks at baked
  pictures of the Welded tip case at 1024 and 4096 texture sides for blur or speckle on the rod and writes what it saw.

### S4 - Levelling

- **Files.** `wrap_base.rs` (`level`), `wrap_param.rs` (the call, `level_deg`), `wrap_steady_tests.rs`.
- **Content.** 3.6. From this package on a steady stamp on a curved surface without any feature differs from legacy by
  the levelling turn.
- **Tests.**

| Test | Limit (proposed; E0 fixes) | Old path must fail |
|---|---|---|
| `steady_levelling_zeroes_the_mean_angle` | a relaxed layout turned by hand by 1, 5, 14 degrees: after `level` the measured `phibar` < 0.01 degree; by 20 degrees: turned by exactly 15 | - |
| `steady_levelling_is_rigid` | edge lengths, areas, `g`, `flipped`, `seams`, `covered` equal before and after within 1e-9 relative; seam edges turned with the triangles | - |
| `steady_exact_seeds_are_never_levelled` | plane, cylinder, cone, fold, cube edge, flat grid, Jump across coplanar parts: `level_deg == 0`, fingerprints bit-equal to the flag off | - |
| `steady_drag_is_smooth_on_a_faceted_ball` (`faceted(uv_sphere(8, 6))`, `rough_field`; 48 positions on a diagonal screen line; the whole new path: probe, lock, layout) | on-surface picture angle against the screen, at the centre: step <= 2 degrees, drift <= 3 (rough: 3 / 4); at +-0.8 hw: the same limits (the S5 line, below); smooth control <= 1 | the old path (`moved_to` + legacy layout) steps >= 8 degrees at the centre (>= 2 L after E0) |
| `steady_drag_across_a_cube_edge_and_corner` (`seam_cube(1.5)`) | centre angle step <= 2 degrees; WA5's exactness on each face; WA23's cut at the corner | old path >= 2 L on the corner path |
| `steady_centre_on_a_coarse_vertex` (icosphere vertex, 8 x 6 ball vertex) | rows left of the centre against right of it <= 2 degrees | reported for the old path |
| `steady_levelling_is_continuous` | 200 positions 1e-3 hw apart across facet edges and a vertex: `level_deg` changes by <= 0.2 degree per step | - |
| reuse, serial = parallel | the S2 / S3 tests again, now with levelling | - |
| `steady_closed_spines_and_overlap_are_not_levelled` | WA16 / WA18 / WA32 fixtures with the flag on: `level_deg == 0`, results equal the flag off | - |

- **Checker.** Derives the sign of the turn independently (3.6 step 4) and confirms with a 10-degree hand-turned plane
  patch. Tries: a picture 8 : 1 (the clamp from `asin(0.5 across / along)`), a layout with one laid triangle in the
  window, a mirrored (`flip_x`) stamp, a layout whose anchor component has `orient < 0`. Reports the far-point numbers of
  `steady_drag_is_smooth_on_a_faceted_ball` and `steady_centre_on_a_coarse_vertex` in a table: they decide S5.

### S5 - B4 free solve: **NOT BUILT** (decision point after S4)

B4 = footprint's Part F: ARAP with the exact-region pins flooded from the anchor triangle only, then the windowed
shortest-arc angle fit; guard: back to the strip pins when more than 0.5 % of the area is flipped or the p95 strain
exceeds `EXACT_STRAIN`. Never for text stamps (it bows the baseline), never with a closed spine or Overlap. Cost: 1.2-2 x
relaxation time on curved surfaces, a second solve on fallback.

Go / no-go, from the S4 checker's table (limits as frozen by E0; the proposals are shown):

| Result after S4 | Action |
|---|---|
| Far points (+-0.8 hw) step <= 2 degrees and drift <= 3 (rough 3 / 4), coarse vertex <= 2 | **No-go.** S5 is not built. |
| Any of those over its limit but within 2 x (step <= 4, drift <= 6, rough 6 / 8, vertex <= 4) | **No-go by default.** The far-point limits of the two tests are set to the measured values + 20 % (the centre limits stay), the leftover is written into HANDOFF and the gate report as a known limit, and the main session tells the user. |
| Any of those over 2 x its limit | **Stop.** The main session asks the user (D10): build B4 at up to about 1.5-2 x wrap time on curved models, or ship with the leftover wobble. Only a yes starts S5; the plan for it is footprint's Part F (`design-footprint.md` section 4) plus tests EV2, EV5, EV6, EV8, EV9 of that note, under every hard rule of 0.3. |

The centre limits and every "old path must fail" assertion are never loosened by this table.

### S6 - Scenario, sweeps, documents

**(a) Scenario `wrap_steady`** (`crates/wte_app/src/selftest/scenarios/wrap_steady.rs`, registered in `NAMES`; the count
test moves from 82 to 83; a line in `tools/sticker/jobs_gate.txt`). Off-screen, no focus, 1280x800. The models are
written into the scenario's output folder with `samples::to_obj` and opened like `export_flow`'s (`scenarios.rs:1882`):
`faceted(uv_sphere(8, 6, 1.0))`, `dome_antenna(Welded)`; the Cube sample is opened as a sample. The checker confirms the
imported ball's shading normals equal its face normals (`vn` lines, `samples.rs:462`). Input goes through the app's own
pointer path (`ToolController`), never the OS.

| Step | Shots (`expect` text in quotes) | JSON asserts |
|---|---|---|
| 1 Faceted ball: Stamp tool in Wrap, place `arrow_picture`; zigzag body drag over 5 facets in 24 frames | `steady_ball_start`, `steady_ball_mid`, `steady_ball_end` ("the arrow points the same way on screen in all three") | frame screen angle per frame within 0.1 degree of the start; on-surface angle step <= the S4 limit; one history entry; no frame over 50 ms; `steady == true` in the saved manifest; panel Rotation logged (not asserted, D9) |
| 2 Cube sample: place the arrow turned by 30 degrees; drag across an edge, then round a corner | `steady_cube_edge`, `steady_cube_corner` ("the arrow keeps its 30-degree tilt; a clean cut at the corner") | screen angle within 0.1 degree; exact layout on the faces (`relaxed == false` on the edge); one entry per drag |
| 3 Dome + antenna: place `ring_picture` with the cursor on the rod's tip; then drag to its side; then beside it | `steady_ring_tip`, `steady_ring_side`, `steady_ring_beside` ("an even round ring on the dome round the rod; the rod shows the picture's middle") | roundness <= 0.03 at 0.8; `islands == 1`; panel line "Pressed over 1 small raised part"; one entry per drag |
| 4 The same stamp, "Steady wrap" unticked with the centre on the tip | `legacy_ring_tip` ("the old look: the ring slotted and not round") | roundness >= the E0 legacy figure x 0.5; one history entry for the click; ticked again: step 3's bytes |
| 5 A sticker stamp (ring as a sticker with a 12-px stroke) and a text stamp ("STEADY") on the dome over the rod | `steady_sticker_ring`, `steady_text` | ring limits; text rows within 2 degrees |
| 6 Save, reopen | `steady_reopened` | the composites' hash equal; `min_reader_version` 4; `wrap_steady` present on steps 1-5's stamps and absent after step 4's untick |
| 7 Project stamp on the faceted ball, the same zigzag | `project_ball_end` | the drag's placements equal `moved_to`'s bit for bit (hard rule 1) |

**(b) Identity sweep procedure** (also run by every builder and checker from S1 on; tool
`tools/sticker/compare_baseline.py`, runner `tools/objtabs/sweep.sh`, job list `tools/wraplock/jobs_identity.txt`):
1. Baseline: `target\wraplock\baseline\identity\` from the E0 exe (made in E0).
2. **Legacy run**: the new exe with `WTE_WRAP_LAYOUT=centre`. Every exported file, saved `.wtep`, layer PNG and
   composite hash must be identical to the baseline, except outputs written after a **body drag of a wrapped stamp**
   (the lock is not gated: `wrap_surface` from step 6, `workflow_path` / `fuzz_path` / `stamp` / `text` with
   `WTE_STAMP_MODE=wrap` from their first move). Screenshots may differ only inside the side panel's rectangle (the new
   checkbox row). Every differing file is listed in the build note with its reason; an unlisted difference fails.
3. **Steady run**: the new exe without the variable. Scenarios that place no wrapped stamp must match the baseline as in
   step 2. The others are reviewed on contact sheets (`target\wraplock\sheets\`), the review is written down per shot,
   and the outputs become the new reference in `target\wraplock\steady\`.
4. `export_flow`'s export bytes and `wrap_surface`'s composite hashes are compared explicitly in both runs.

**(c) 17-model wrap sweep** (`tools/wraplock/jobs_sweep17.txt`; `wrap_surface` step 10, Jump off and on): legacy run =
the E0 baseline in every metric field and exit code; steady run: no metric worse beyond noise (the stable rule,
`docs/notes/stable/fix_wrap_2.md:35-36`: ink, dup, scatter, seams, flipped, shown, lost_cut; a fix was once rejected for
+5.7 % seams), except models that report `islands > 0`, which are looked at one by one and described.

**(d) Documents.**
- `ARCHITECTURE.md`: new **1.6e** "Steady wrap" (what, why, the option, the cases, what stays legacy); **5.12**
  (`Projector::steady`, `moved_locked`, the constants of 3.1-3.7, `footprint_probe`, `SteadyInfo`); **5.20**
  (`stamp_wrap_steady`); **6.5a** (a first-paragraph note on hidden objects for the new queries; step 1 the steady axis
  rule; step 2 the steady anchor and the growth seed; new section "Steady wrap (base surface, islands, levelling)" with
  3.3-3.6; the bake's `pressed` rule; the reuse paragraph: the flag is part of the key); **7.2** (`wrap_steady`), **7.3**
  (`required_reader` rule; no version change); **8.6** (Stamp / Text placement and hover with the probe; Transform: the
  wrapped body drag is `moved_locked`, Project unchanged; the checkbox; `WTE_WRAP_LAYOUT`); **9.1 / 9.2** (the new
  tests and the scenario). Each package adds its own part when it lands; S6 checks the whole.
- `HANDOFF.md`: state, the user's decisions D1-D12, the open issues (S5 outcome, leftover wobble if any, the Rotation
  number, features on tubes not handled).
- `dist/HOW_TO_TEST.txt`, new block "Steady wrap" with hand tests (numbers continue after 25):
  - 26 "Drag a sticker over a low-poly model": import a low-poly or jagged model, Stamp tool, On the model: Wrap, place a
    picture with a clear top, drag it across many facets and over a sharp edge; it must keep pointing the same way on
    screen and not twitch; Ctrl+Z takes the whole drag back in one step.
  - 27 "A ring on a domed part with a spike": place a round design with the cursor on the spike's tip, then drag it onto
    the spike's side and next to it; the ring stays round and centred on the spike's foot; the spike shows the middle of
    the picture; note that the frame sits at the spike's foot, not under the cursor. Untick "Steady wrap": the old look;
    tick it again.
  - 28 "An older project": open a project saved before; wrapped stamps look as before and "Steady wrap" is unticked;
    dragging one keeps its angle; ticking the box changes its layout once.
  - 29 "Say what your models are like": are they flat- or smooth-shaded, is the antenna joined to the dome or a separate
    part; send one example model if anything looks wrong (design open point).
- `installer/RELEASE_NOTES.md`, 0.4.0: "Wrapped stickers keep their angle while you drag them over low-poly or jagged
  models, and a new per-stamp option, Steady wrap (on for new wrapped stamps), lays a picture around a small raised part
  under its middle, such as an antenna on a dome, instead of over it."
- `README.md`: one paragraph under the wrap section.

**Checker of S6.** Runs the scenario three times (same JSON numbers, shots equal). Compares each shot with its `expect`
by eye and writes one line per shot. Reads every ARCHITECTURE edit against the code. Confirms the hand tests can be
followed in the built exe without it taking focus (it only reads the steps; it does not drive the GUI with OS input).

---

## 6. Open points of `DESIGN.md` section 7, each assigned

| Open point | Package | How it is closed |
|---|---|---|
| Nothing was run; all sizes are models | E0 | measured tables, limits frozen by 4.1 |
| The user's models are unknown (shading, welded or separate, sizes) | S6 (hand test 29); main session asks | fixtures cover flat and smooth, welded and separate; the user's answer is recorded in HANDOFF |
| Format-4 files from sticker hand-test builds: an older stickers build ignores `wrap_steady` | S1 (test: the key is ignored without error by a reader without the field, simulated with the pre-S1 `PlacementEntry` JSON), main session (8) | documented in HANDOFF and HOW_TO_TEST: only the newest build |
| `required_reader` for a flag kept on a Project stamp; the flag set only for Wrap | S1 | `steady_required_reader`, `new_wrapped_stamps_are_steady_and_projected_ones_are_not` |
| Every size from the bucketed reach | S2, S3, S4 | `steady_reuse_equals_fresh_within_the_bucket` in each |
| The bake on pressed triangles (mip, stretch, `OwnerGrid::keeps`); the 8 `tri_positions` sites | E0 spike, S3 | 1.1, 3.5 items 7 and 9; `steady_the_antenna_shows_the_middle_of_the_picture` |
| Harmonic embed on a non-convex rim; S4 cone rule at a moved rim | E0 spike (cone rule), S3 | `steady_a_folding_rim_is_refused`; seams 0 in the ring tests |
| Circle at `hw == hh` flips its spine axis | S2 | 3.7, `steady_near_square_keeps_the_spine_axis` |
| J5 leftover after levelling | S4, S5 decision | the S4 checker's table |
| Cost of 19 rays on `high_poly_sphere` | E0 (rays), S1 (drag frame) | 4.2 |
| Gizmo position after the origin drop; the 3-px and 0.25-width tests | S1 | C7; `a_drag_over_an_antenna_centres_on_its_foot`; `gizmo.rs:350-351` stays green unedited |
| glam's near-opposite `from_rotation_arc` branch in `wrap_param_from` | S2 | a counter under `#[cfg(test)]`: how often `out . nu < -0.999` over the S2 / S3 fixtures and the WA7 set; reported; steady frames from the probe face the base, so it is expected to be 0 there |
| Text curve-point drag, companion and pen paths, sticker editor not traced | S1 checker | traced and written into `check-S1.md`; a test where a harness exists |
| Hidden objects | S1, S2, S3 | `steady_probe_edge_cases`, `steady_never_sees_a_hidden_object` |
| Round-9 speed lines never decided | Gate | 4.2: ratios to the E0 exe decide; absolute lines reported |
| Identity sweep with `WTE_WRAP_LAYOUT=centre` | S1 onward, S6 (b) | the procedure; differences listed file by file |
| Process (new exes only, no crates, Opus builds, no merge, push) | all | 0.3 rules 10-12 |

---

## 7. Gate (after S6; one agent, Opus; report `docs/reports/STEADY_WRAP_GATE_REPORT.md`, raw outputs `target\wraplock\gate\`)

Pass needs every line:

1. **Tests.** `cargo-gnu.cmd test --workspace`: **1,965 + N passed / 1 failed (WA20) / 71 + M ignored**, where N and M
   are the sums of the new passing and new ignored tests the build notes list by name (the gate recounts them from the
   test names `steady_*`, `perf_steady_*`, `measure_e0_*` and the named app tests; a difference of one is a finding). No
   existing test was edited except the one line of 1.2 C1 (`git diff ef3fab4 -- crates/wte_core/src/wrap_tests.rs
   crates/wte_core/src/wrap_stable_tests.rs` is empty). The GPU app tests pass as at the sticker gate (21 / 21).
2. **Ignored perf tests**, run serially on the idle machine: the two existing 200 ms tests, `perf_steady_*`, the app's
   `perf_steady_drag_frame`: all inside 4.2.
3. **Clippy** 0 warnings (`--workspace --all-targets`). **Release build** OK; exe hash recorded.
4. **Scenarios.** All of `tools/sticker/jobs_gate.txt` and `jobs_gate_ole.txt` as at the sticker gate, plus
   `wrap_steady`: **81 / 83 ok**, the two reds being the known `import_save` on BoxTextured and `companion_host`. Any
   other red fails the gate.
5. **`wrap_steady` shots reviewed**: every shot of S6 (a) matches its `expect`, written per shot; the JSON asserts hold
   in three runs; `legacy_ring_tip` visibly shows the fault next to `steady_ring_tip` (both crops in the report).
6. **Identity sweep** by S6 (b): the legacy run differs from the E0 baseline only in the listed wrapped-drag outputs and
   inside the side panel's rectangle; the steady run's Project-only scenarios likewise; every changed wrap output was
   reviewed and is listed with one line.
7. **17-model sweep** by S6 (c): flag off equals today in every metric field and exit code; flag on has no regression
   beyond noise; models with islands are described one by one.
8. **Timing table**: the lines of 4.2, the E0 exe's numbers next to the new exe's, measured on the same day and machine
   state, three runs each, median. Every ratio inside its limit.
9. **Focus probe**: `tools/stable/focus_probe.ps1` during `wrap_steady` and `wrap_surface`: the app in the foreground in
   0 samples; no new call of `SetForegroundWindow`, `FlashWindow`, `BringWindowToTop`, `SetActiveWindow` or a sound API
   under `crates/wte_app/src`.
10. **Audits.** `git ls-files --eol`: new files LF, no existing file's line endings changed; `Cargo.lock` and every
    `Cargo.toml` unchanged (no new crate, version still 0.4.0); format still 4 (`FORMAT_VERSION`);
    `moved_to` and the Project branch of `dragged` unchanged (diff shown); no `wrap_steady` key in a project saved from a
    session that placed only projected stamps.
11. **Hard rules 0.3** ticked one by one with the evidence line.
12. The report lists: the frozen limits and the measured values, every deviation of every package, the S5 outcome, the
    open issues, and the hand tests 26-29 as owed.

After the gate a critic (Opus) checks the report against the user's request in the user's words: does a sticker dragged
over a low-poly model keep its angle, and does a circle on a dome with an antenna come out round wherever its centre
is; it names anything the tests prove less than they say. No merge and no tag: the stickers rule stands (hand tests, or
the user's "land, tests owed").

---

## 8. For the main session to decide or confirm

1. **C1**: the flag lives on `Projector`, the manifest key is still `wrap_steady`. Taken; say no only if the 32-literal
   edit is preferred.
2. **Project -> Wrap sets "Steady wrap" on** (2.2). So an old wrapped stamp switched to Project and back gets the new
   layout (undo, or unticking, restores it). The alternative (leave the flag alone) would make every stamp placed in
   Project and then wrapped a legacy one, and Project is the tools' start mode in every session.
3. **C10**: a separate antenna with Jump small gaps on is pressed by projection. The design left it bare.
4. **3.7**: steady pictures within 25 % of square always take the x axis. It changes nothing for legacy stamps.
5. **The format-4 point**: a stickers build made before S1 opens a steady file without a warning, with the old layout,
   and drops the flag when it saves. Acceptable only because no such build has been released (D11).
6. **C7**: aiming at a rod's tip shows the frame at the rod's foot. Hand test 27 tells the user.
7. **S5** is the user's call, and only if the table of S5 says "stop".
8. Ask the user for one example model, or for the two facts of hand test 29, before or during S3.

## 9. Risks

- The island limits (20 %, `0.02 r_f`, `4 sigma_h`, 60 degrees) are heuristics. A feature crossing a limit during a drag
  switches between pressed and legacy; `steady_island_size_limit` bounds it inside a bucket, not across buckets.
- The fit is plane-like: a knob on a bottle, a feature on an edge, or a picture wrapping past about 60 degrees keeps
  the legacy layout. Not fixed here.
- Pressed triangles are stretched (a 0.3-high rod's side takes a 0.04-wide piece of picture): blur on the rod is the
  intended look (D5), speckle is a bug (S3 checker looks).
- Levelling removes the average turn only. A few degrees of local wobble may remain on icosahedron-like meshes (S5).
- The screen lock means the on-surface angle changes as the surface turns away from the camera in a long drag. That is
  D1.
- `Projector` gained a field: any future exhaustive literal or hand-written key must include it (the reuse-key test
  guards the one that matters).
