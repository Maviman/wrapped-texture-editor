# Why a wrapped stamp turns by itself while it is dragged (stickers branch, read-only trace)

Worktree `G:\software_projects\texture_wrapper_ap_stk`, branch `stickers` @ ef3fab4. Nothing was edited, built or run. The jump sizes in section 4 come from Python/numpy runs of the code's formulas (inline `python -c`, no files written). They were not measured in the app.

## 0. Short answer
- **No angle is stored.** A 3D placement is just `origin` plus a quaternion `rotation` (`crates/wte_core/src/stamp.rs:21-47`).
- **A body drag rebuilds the frame from the normal under the cursor.** It calls `start.moved_to(hit.position, hit.normal)` (`crates/wte_app/src/tools/transform.rs:361-372`). `moved_to` turns the start frame by the shortest arc from the start's `out` to the new normal (`crates/wte_core/src/stamp_bake.rs:200-211`).
- **The picture's in-plane angle is therefore a function of the single normal under the cursor.**
  - That normal is the interpolated vertex normal of one hit triangle (`crates/wte_core/src/bvh.rs:599-618`). There is no averaging over an area and no fixed reference "up".
  - On a jagged or low-poly mesh the normal jumps from facet to facet, so the angle jumps too.
- **Wrap mode adds two more steps that depend on the centre point:**
  - The frame is turned a second time, by the shortest arc from `out` onto the anchor triangle's face normal (`crates/wte_core/src/wrap_param.rs:2363-2387`).
  - The whole layout is grown from a spine traced through the centre point (`trace_spine`, `wrap_param.rs:1762` ff.).
- **The second complaint (wrap depends on where the centre is) is built in.** The picture's (0,0) is the anchor (`crates/wte_core/src/wrap_bake.rs:124-125, 348-349`). All its coordinates are surface distances along and across a spine that starts there.

## 1. What is stored (stored vs bake placement)
- **`Placement::Projected(Projector)`** (`stamp.rs:21-47`) holds:
  - `origin` (on the surface), `rotation: Quat` (local to world), `half_size`, depth front/back, angles, cull, occlusion, flips.
  - `mode` (Project | Wrap) and `wrap` options.
  - There are no separate normal, up or angle fields. Axes are `q*X`, `q*Y`, `q*Z` = right, up, out (`stamp_bake.rs:185-189`).
- **Bake placement = stored placement**, except styled pictures, where `half_size` is scaled for the style margin. Centre, rotation and mode are untouched (`crates/wte_core/src/sticker/pipeline.rs:52-68`; used at `crates/wte_core/src/doc_stamps.rs:1203, 1695`).
- **Text anchor shifts:**
  - `place_anchor_at_centre` moves `origin` in the tangent plane once, at placement (`crates/wte_core/src/text/frame.rs:76-93`).
  - That can leave `origin` off a curved surface. The wrap then anchors at the closest surface point (`wrap_param.rs:2364-2366`, sphere growth at `2741-2745`).
- **`set_stamp_placement`** stores exactly what the tool hands it (`doc_stamps.rs:432-464`).
- **`fit_stamp_depth`** changes depth only (`crates/wte_core/src/stamp_bake.rs:1118` ff.; it reads `origin`, right, up and out but does not write rotation).
- **The panel's Rotation number is derived, not stored.** `projector_angle` measures it against world +Y projected onto the plane (`crates/wte_app/src/panels/tool_options.rs:643-650`), and `rotate_placement_to` writes it the same way (`:660-669`).

## 2. Placing (Stamp, Text and sticker tools)
- **One path for everything:** `StampTool::projector` (`crates/wte_app/src/tools/stamp_place.rs:315-339`) does `Projector::from_surface(hit.position, hit.normal, camera_up, …).rotated(rotation_deg)`.
- **`from_surface`** (`stamp_bake.rs:150-176`):
  - Z = normal; Y = the hint projected onto the tangent plane; X = Y×Z.
  - If the projection is nearly zero (length² ≤ 1e-8) it falls back to `any_orthonormal_vector`.
- **Reference up at placement = camera up** (`crates/wte_app/src/view/camera.rs:36-44`).
- **The reference does not match the panel's.** Placement uses camera up, but the panel's Rotation field uses world +Y (tool_options.rs:644-648). A stamp placed at "0°" with a tilted camera reads non-zero.
- **Hover outline** uses the same `projector()` (`stamp_place.rs:441-457`). While hovering, the outline is locked to camera-up projected onto the plane; that is a different rule from the drag (section 3).
- **Sticker stamps** are placed by the same Stamp tool (`StampToolSource::Sticker`, `stamp_place.rs:47-48, 213-217`) and moved by the same Transform tool. I found no separate sticker-on-model placement or move path.
- **Text** uses the same `projector()`, then `anchored` (`stamp_place.rs:115-120, 499-506`).

## 3. Moving (Transform tool body drag), and rotate and scale
- **Press:** `start()` records `start = placement` and `grab = gizmo centre - cursor` (`transform.rs:327-357`).
- **Every drag frame** (`dragged`, `transform.rs:358-405`):
  - It casts a ray at `cursor + grab`, calls `doc.raycast` (`crates/wte_core/src/document.rs:280-284`; Cull::None, nearest hit), then `start.moved_to(hit.position, hit.normal)`.
- **`moved_to`** (`stamp_bake.rs:200-211`): `rotation = from_rotation_arc(old_out, n) * rotation`.
- **Which normal:** `hit.normal` is the barycentric blend of the hit triangle's three vertex normals, flipped to face the viewer. On a flat-shaded or hard-edged mesh it is the face normal (`bvh.rs:31-37, 599-618`).
- **Which reference up:** none. The new up is the old up carried by the shortest arc between the drag-start normal and the current normal. It does not use world, camera, previous frame or UV tangent.
- **Path behaviour:**
  - Within one drag the result depends only on the start frame and the current normal. Wandering and coming back restores the angle.
  - Across drags it accumulates: the next drag starts from the stored result. A loop of drags leaves a net turn equal to the solid angle the normals enclosed.
- **Rotate knob and wheel:** `rotated(start, angle_total·view_sign)` turns about local Z (`transform.rs:165-174, 395-403, 523-548`).
- **Corner drag:** scales `half_size` only (`transform.rs:138-155`). In Wrap this can flip the spine axis (`spine_y = hh > hw`, `wrap_param.rs:405-421`). A circle design sits exactly at hw == hh, so the spine runs along x; a non-uniform Shift-scale that makes hh slightly larger moves the spine to y and changes the curved layout. The picture's direction at the anchor is kept, since `e` and `dir3` switch together.
- **The design chose this on purpose.** ROUND6_PLAN line 155: "Unchanged code: body drag raycasts and `moved_to` … frame carried along". The binding spec is ARCHITECTURE 5.12 line 1756 ("rotated by the shortest arc from the old to the new normal") and 8.6 line 7498.
- **The only test is axis-aligned.** `rotated_and_moved_to` (`stamp_bake.rs:1764-1795`) checks only cases where shortest arc and projection agree. There is no test of drift under diagonal normals.
- **Near-opposite normals:** glam 0.34.3 `from_rotation_arc` uses an arbitrary orthonormal axis when dot < -1+2ε (`glam-0.34.3/src/f32/sse2/quat.rs:344-361`). So a drag whose normal flips to nearly opposite the start `out` gets an arbitrary in-plane turn. Example: a back-facing hit, since `hit.normal` is viewer-facing. I did not establish how often this happens in practice.

## 4. Every place a small change in hit position changes the on-surface angle, with sizes
- **(J1) `moved_to` with a face-normal jump (Project and Wrap):**
  - Crossing an edge from facet A to B, the picture already lying on B (developed across the edge) is replaced by `R(out0→nB)·r0`. Development across an edge equals `R(nA→nB)`, because the hinge axis is parallel to nA×nB.
  - The in-place jump therefore equals the spherical excess of the triangle (out0, nA, nB) on the normal sphere. out0 is the normal under the drag start.
  - Ring of low-poly facets (computed):

    | Tilt from drag start | Azimuth step | Jump |
    |---|---|---|
    | 20° | 30° | 1.7° |
    | 45° | 30° | 8.5° |
    | 45° | 45° | 12.4° |
    | 60° | 45° | 21.6° |
    | 80° | 45° | 36.8° |

  - Purely radial steps give 0°.
  - Random jagged facets with ±30° jitter (adjacent-facet jump):

    | Mean tilt from drag start | Median | 90th percentile | Max |
    |---|---|---|---|
    | 0° | 0.8° | 3.4° | 7.5° |
    | 40° | 4.2° | 11.3° | 26° |
    | 60° | 6.7° | 16.8° | 39° |

  - The jumps grow the further the cursor is from where the drag started, and they are zero only along a line through the start normal.
- **(J2) Drift against a fixed up, even on smooth surfaces:**
  - Compared with world-up projected onto the plane (the panel's reference), the shortest-arc frame drifts. Computed for a start facing +Z: normal at azimuth/elevation (30°, 30°) gives 8.2°; (45°, 45°) gives 19.5°; (-45°, 45°) gives -19.5°.
  - So two adjacent facets facing up-left and up-right differ by about 39° in the panel angle.
  - This is the "rotates on its own" the user sees against the screen or world, continuous on smooth meshes and stepwise on faceted ones.
- **(J3) Wrap second turn, `out` onto the anchor face** (`wrap_param.rs:2371-2386`):
  - nu = the anchor triangle's face normal, oriented by the shading normal; then `d = R(out→nu)·right`, projected.
  - Flat shading: out == nu, so no extra turn.
  - Smooth-shaded low-poly: an extra excess of (out0, out, nu), with out within about half a dihedral of nu. It is small, and continuous inside a face.
- **(J4) Wrap anchor triangle choice:**
  - Among triangles within `ANCHOR_TIE` = 1e-4·diag of the nearest, the one with the largest `unit_geo·out` wins (`wrap_param.rs:63-64, 2749-2766`).
  - Only matters when the centre sits on an edge or vertex. There, nu switches between the neighbouring faces' normals, which is a J1-sized jump.
- **(J5) Spine route past a vertex** (`trace_spine`, `wrap_param.rs:1944-1975`):
  - Inside a triangle the spine runs straight. Across an edge it continues "keeping its angle to the edge" into the most nearly coplanar neighbour. An exit within `SPINE_NUDGE` = 1e-6 of a vertex is moved onto the edge (`:46`).
  - When the centre slides so the spine passes a vertex on the other side, the far half of the spine (and the layout pinned to it: "the strip seeds are pinned (the centre line stays…)", `crates/wte_core/src/wrap_relax.rs:12`) swings by that vertex's angle deficit.
  - Estimated swing (not measured): about 6° on a 16×8 UV sphere (720°/114 vertices), 60° at an icosahedron corner, 90° at a cube corner, roughly ±20-60° at saddles and spikes of a jagged mesh.
  - Cone cuts happen only above `CONE_CUT_DEG` = 45° net (`wrap_relax.rs:27-28`).
  - The centre stays put; the ends rotate.
- **(J6) Ray hits a raised feature:**
  - The ray at `cursor+grab` takes the nearest hit (`document.rs:281-284`).
  - Passing over an antenna puts `origin` on the antenna, with out ≈ horizontal (about 90° tilt). J1, J3 and J5 then apply at their largest. It reverts when the cursor leaves, within the same drag.
- **(J7) Panel reference near the pole:**
  - `projector_angle` and `rotate_placement_to` project world +Y. On a Y-up model's dome top the normal is nearly parallel to +Y, so the projection is near-degenerate (`stamp_bake.rs:156-159`). The displayed or typed angle spins with tiny normal changes.
  - That is exactly the user's dome case. Any "lock to world up" fix must handle this pole.

## 5. Wrap layout and its dependence on the centre (second complaint)
- **Picture coordinates are measured from the anchor.** They are stamp-local world units along right and up, origin at the anchor (6.5a, ARCHITECTURE 4690-4694). The bake maps them with `u = 0.5 + x/(2hw)` (`wrap_bake.rs:124-125, 348-349`).
- **Step 2:** anchor = the surface point nearest `origin`, frame from that triangle (ARCH 4706-4710).
- **Step 3:** the spine is traced both ways from that point (`trace_spine`, `wrap_param.rs:1762-1990`).
- **Step 4:** the front is keyed by |across| plus the distance outside the spine's range (ARCH 4720 ff.).
- **Candidates:** a sphere of radius `along_r+stop` around `origin` (`collect_grown`, `wrap_param.rs:2722-2745`).
- **Consequence for a centre on an antenna tip** (reasoned from the code, not run):
  - The anchor frame is the antenna face's. The spine runs over and down the antenna before reaching the dome.
  - Distances are geodesic, so about the antenna's height h of the picture along the spine is used up on the antenna. Across-spine distances are measured from that bent spine.
  - A circular design therefore lands asymmetrically: pushed out by about h along the spine axis, not across it, and cut where the net curvature exceeds 45° (antenna base or tip).
  - Its orientation on the dome is whatever the spine's development over the antenna edge gives (J5).
- **No option exists to anchor the layout elsewhere.** I found no averaged or best-fit base plane and no anchor separate from the picture centre: `origin` is both the picture centre and the parameterization seed.

## 6. Project mode vs Wrap mode
- **Both use the same `Projector` and the same `moved_to`,** so J1, J2 and J6 apply to both.
- **Project only:**
  - The projection direction is `-out` = the normal under the centre.
  - A facet change re-aims the whole projection, causing stretch and shear jumps on top of the twist.
  - The back-face setting is cleared on a back-facing hit (`transform.rs:366-369`).
- **Wrap only:** J3, J4 and J5, plus the centre dependence in section 5. Wrap ignores depth, angle, cull and occlusion (`stamp.rs:42-46`).
- **Gizmo:** for both modes the handles sit on the flat projector frame; Wrap draws the surface outline faintly from the cached parameterization (`crates/wte_app/src/view/gizmo.rs:38-44, 87-100`).

## 7. Text and sticker stamps
- **Text and sticker stamps** go through the same place and move code: `projector()`; `dragged` → `moved_to`.
- **Text extras:**
  - The anchor offset (`anchored`, `stamp_place.rs:115-120`; `frame.rs:76-93`).
  - A body drag puts the gizmo centre, i.e. `origin` / picture centre, on the surface, not the text's anchor point (`gizmo.rs:91-93`; `transform.rs:363`).
  - The curve-point drag (`text_path`, `transform.rs:183-200`) was not traced.

## 8. Undo and one entry per drag
- **Drag:** every frame is `set_stamp_placement(…, Commit::Preview)`, and release sends one `Commit::Final` (`transform.rs:474-520`; ARCH 7498).
- **Finish** (Save or Export during a drag): commits Final (`transform.rs:550-565`). Esc cancels the pending edit.
- **Wheel:** one gesture = one entry, flushed after 0.3 s idle (`transform.rs:310-325, 523-548`).
- **Undo** restores the exact earlier quaternion.
- **Drift accumulates across drags:** because each drag starts from the stored quaternion, a series of separate drags carries the shortest-arc drift forward, and only undo removes it.
- **Preview bakes during a drag:**
  - They are throttled (`crates/wte_app/src/view/mod.rs:320-329`).
  - A parameterization is reused only when `origin` and `rotation` are bit-equal (`WrapParam::serves`, `wrap_param.rs:3720-3757`), so each landed Preview carries a fresh wrap. The visible jumps arrive as bakes land.

## 9. What I could not establish
- I did not run the app or tests. All angle figures come from my numpy model of the formulas: excess of (out0, nA, nB) for the wrap jump; the panel-angle formula for drift.
- I don't know if the user's model is flat- or smooth-shaded. Flat shading gives J1 without J3; smooth gives continuous J2/J3 with smaller facet steps.
- I did not trace the front, halo, ARAP and owner steps line by line under a spine re-route; the J5 sizes are inferred.
- I did not check Jump small gaps or Overlap behaviour on an antenna that is a separate part.
- I did not check how often the near-180° `from_rotation_arc` branch fires.
- I did not trace the text curve-point drag, or companion and pen input (I assume they use the same pointer path).