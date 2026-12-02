// Steady wrap S6 (STEADY_WRAP_PLAN 5 S6 (a); ARCHITECTURE.md 8.11, 9.2): the scenario `wrap_steady` in the real window.
// The models are written into the run's assets folder with `samples::to_obj` and imported like `export_flow`'s; the
// Cube sample is opened as a sample. All input goes through the app's own pointer path (injected egui events), never
// the OS. A `Step::Watch` function records every frame of a drag (`Scratch::frames`: the cursor's ray of the frame,
// `ToolProbe::body_drag_ray`, and the stamp's placement), and the asserts after the drag measure the records:
//
// 1. `faceted(uv_sphere(8, 6))`: the arrow picture as a real layered sticker (New Sticker from the picture file, the
//    Stamp tool in Wrap); a zigzag body drag over the facets in 24 frames, as two drags of 12 (a shot between them).
//    Every frame's up on the screen (seen along the frame's ray, as the lock keeps it) within 0.1 degree of the start;
//    the laid picture's up on the screen at its centre and as the mean over half its width (the S4b metrics), next to
//    the old path's (`moved_to` + the legacy layout on the same rays): the mean up within the S4b limits of the faceted
//    ball, the centre no worse than the old path; one history entry per drag; no UI frame over 50 ms; the sticker
//    saved with `wrap_steady`. Then (plan step 7) the same sticker placed in Project and dragged along the same zigzag
//    in one drag of 24 frames: every frame equals `moved_to` on the frame's ray bit for bit (hard rule 1).
// 2. The Cube sample: the arrow image turned (about 25 degrees on the screen), dragged across an edge (an exact layout
//    over it), then round a corner: the frame's screen angle within 0.1 degree in every frame, one entry per drag; the
//    laid picture's screen angles before and after each drag are logged.
// 3. `dome_antenna(Welded)`: the ring picture placed with the cursor on the rod's tip, dragged to the rod's side, then
//    beside it: one island pressed, the panel's "Pressed over 1 small raised part", the ring round (0.03 at 0.8 of the
//    half width), its centre at the rod's foot.
// 4. The same stamp back on the tip (two undos), "Steady wrap" unticked by a click on the real checkbox: the old look
//    (the ring not round); saved without `wrap_steady`; ticked again (no view until its next drag, S4b); the two
//    clicks undone give step 3's composite.
// 5. The ring as a layered sticker with a 12-px stroke (stamp styles) and the text "STEADY", each over the rod.
// 6. Save, reopen: the same composites, reader 4, `wrap_steady` on the dome's three stamps.
// The per-frame numbers go into `OUT.json` ("data").

use glam::{DVec3, Quat};
use wte_core::wrap_param::{WrapParam, wrap_param};

use super::*;
use crate::selftest::DragFrame;
use crate::sticker::StickerAction;

/// The generated files in `<out_stem>_assets`.
const BALL_OBJ: &str = "faceted_ball.obj";
const DOME_OBJ: &str = "dome_antenna.obj";
const ARROW_PNG: &str = "arrow.png";
const RING_PNG: &str = "ring.png";
/// Side of the two pictures.
const PICTURE_SIDE: u32 = 256;
/// The rod of `dome_antenna`: radius and height above the dome.
const ROD_R: f32 = 0.04;
const ROD_H: f32 = 0.3;
/// Half sizes (world units) of the pictures: on the ball (radius 1) as S1's app test, on the cube, on the dome as the
/// S3 ring tests; the text's half height as S3's text test.
const BALL_HALF: f32 = 0.25;
const CUBE_HALF: f32 = 0.2;
/// The Stamp tool's Rotation for the arrow on the cube (plan step 2: "turned by 30 degrees" on the screen).
const CUBE_TURN_DEG: f32 = 50.0;
const DOME_HALF: f32 = 0.35;
/// The frame's screen angle may differ from the start's by this much in any frame (plan S6 (a) steps 1, 2).
const FRAME_DEG: f32 = 0.1;
/// The faceted 8 x 6 ball's S4b limits (build-S4b.md "Final limits"): the laid picture's mean up, step / drift.
const BALL_MEAN_STEP: f32 = 6.4;
const BALL_MEAN_DRIFT: f32 = 8.8;
/// No-regression margin of the rows S4b records against the old path (S4b <= old + 10 %).
const NO_REGRESSION: f32 = 1.10;
/// The longest UI frame a drag may cause (plan 4.2, the sticker gate's frame rule).
const DRAG_FRAME_MS: f64 = 50.0;
/// Ring roundness at 0.8 of the half width (plan S6 (a) step 3).
const RING_ROUND: f64 = 0.03;
/// check-S6: the ring's centre (at 0.5 and 0.8 hw) within this many half widths of the stamp's origin, so "centred on
/// the rod's foot" is asserted and not only the origin's place (the S3 decision's centre limit of the hole case; a
/// hole offset turned the wrong way puts the ring about 0.2 hw off).
const RING_CENTRE_HW: f64 = 0.04;
/// E0's legacy figure (row 5, welded tip, 0.8): the unticked ring must show at least half of it (plan step 4).
const E0_LEGACY_TIP: f64 = 1.673;
/// The text's rows (baseline chords) within this spread (degrees, plan step 5).
const TEXT_ROWS_DEG: f64 = 2.0;
/// The zigzag over the ball (`zig`): 24 frames from this point of the ball's screen disc (units of its radius).
const ZIG_FRAMES: usize = 24;
const ZIG_START: [f32; 2] = [-0.6, -0.2];

pub(super) fn wrap_steady() -> Vec<Step> {
    let mut steps = vec![Step::Setup("write the models and the pictures", write_assets)];
    steps.extend(ball_steps());
    steps.extend(project_steps());
    steps.extend(cube_steps());
    steps.extend(dome_steps());
    steps
}

// ---------------------------------------------------------------------------------------------------------------------
// Files, models, camera
// ---------------------------------------------------------------------------------------------------------------------

fn write_assets(_: &mut AppState, sc: &mut Scratch) -> Result<(), String> {
    let dir = fresh_assets_dir(sc)?;
    let ball = samples::faceted(&samples::uv_sphere(8, 6, 1.0));
    let (obj, _) = samples::to_obj(&ball, "", &[]);
    write(&dir.join(BALL_OBJ), obj.as_bytes())?;
    let dome = samples::dome_antenna(samples::Antenna::Welded);
    let (obj, _) = samples::to_obj(&dome, "", &[]);
    write(&dir.join(DOME_OBJ), obj.as_bytes())?;
    write(&dir.join(ARROW_PNG), &png_of(&samples::arrow_picture(PICTURE_SIDE))?)?;
    write(&dir.join(RING_PNG), &png_of(&samples::ring_picture(PICTURE_SIDE))?)?;
    log::info!("wrap_steady: {} triangles of the ball, {} of the dome in {}", ball.triangles.len(), dome.triangles.len(), dir.display());
    Ok(())
}

/// Opens one of the generated models (`dome`: the dome, else the ball) as a new document (the import dialog with its
/// defaults).
fn open_model(dome: bool) -> Vec<Step> {
    let open: fn(&AppState, &Scratch) -> Result<Vec<Step>, String> = if dome {
        |_, sc| Ok(vec![Step::Do(AppAction::ConfirmPending(Pending::NewFromModel(Some(assets_dir(sc).join(DOME_OBJ)))))])
    } else {
        |_, sc| Ok(vec![Step::Do(AppAction::ConfirmPending(Pending::NewFromModel(Some(assets_dir(sc).join(BALL_OBJ)))))])
    };
    vec![
        Step::Dyn("open the generated model as a new document", open),
        Step::WaitIdle,
        Step::Dyn("accept the import dialog with its defaults", accept_import),
        Step::WaitIdle,
        Step::Dyn("close an import warnings message", close_message),
        Step::WaitIdle,
        Step::Do(AppAction::SetViewMode(ViewMode::View3D)),
        Step::WaitIdle,
    ]
}

/// Before a named shot: the timed toasts dismissed (they fade by frame count, which varies with the steps' waits).
fn quiet() -> Step {
    Step::Setup("dismiss the timed toasts", |s, _| {
        s.toasts.dismiss_timed();
        Ok(())
    })
}

/// The 3D view's camera turned to `yaw`, `pitch` (radians) and framed on the model.
fn set_camera(state: &mut AppState, yaw: f32, pitch: f32) -> Result<(), String> {
    let session = state.session.as_mut().ok_or("no document")?;
    session.camera.yaw = yaw;
    session.camera.pitch = pitch;
    let bounds = session.doc.mesh.bounds;
    session.camera.frame(bounds);
    Ok(())
}

/// The Stamp tool's size for a picture of half size `half` (world units) on the open model.
fn size_for(state: &mut AppState, half: f32) -> Result<(), String> {
    let diag = doc_of(state)?.mesh.bounds.diagonal();
    state.tools.stamp.size_frac = 2.0 * half / diag;
    Ok(())
}

/// A click in the 3D view at the screen point of world point `p`.
fn world_click(state: &AppState, p: Vec3) -> Result<Vec<Step>, String> {
    let xf = view_xf(state, ViewId::Main3D)?;
    let pos = world_screen(&xf, p)?;
    if !xf.rect.contains(pos) {
        return Err(format!("the point {p:?} is outside the view ({pos:?})"));
    }
    Ok(vec![click(ViewId::Main3D, norm(&xf, pos))])
}

/// A drag through `points` (screen) with one point per frame: the press at the first, one move per frame through the
/// others, the release at the last.
fn frame_drag(xf: &ViewXform, points: &[egui::Pos2]) -> Step {
    Step::Pointer {
        view: xf.view.into(),
        path: points.iter().map(|p| norm(xf, *p)).collect(),
        button: egui::PointerButton::Primary,
        mods: egui::Modifiers::NONE,
        points_per_frame: 1,
    }
}

/// `n + 1` points along the polyline `points` (screen), equally spaced by length: the press point and `n` moves.
fn resample(points: &[egui::Pos2], n: usize) -> Vec<egui::Pos2> {
    let lens: Vec<f32> = points.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f32 = lens.iter().sum();
    (0..=n)
        .map(|k| {
            let mut d = total * k as f32 / n as f32;
            for (i, len) in lens.iter().enumerate() {
                if d <= *len || i + 1 == lens.len() {
                    return points[i].lerp(points[i + 1], if *len > 0.0 { (d / len).min(1.0) } else { 1.0 });
                }
                d -= len;
            }
            points[0]
        })
        .collect()
}

/// The selected stamp's id and its 3D placement.
fn selected_projector(state: &AppState) -> Result<(StampId, Projector), String> {
    let session = session_of(state)?;
    let id = session.selected_stamp.ok_or("no stamp is selected")?;
    match session.doc.stamp(id).ok_or("the selected stamp is gone")?.placement {
        Placement::Projected(p) => Ok((id, p)),
        Placement::Uv(_) => Err("the selected stamp is a 2D stamp".to_owned()),
    }
}

/// The stamp remembered under `key` and its 3D placement.
fn stamp_at(state: &AppState, sc: &Scratch, key: &str) -> Result<(StampId, Projector), String> {
    let id = StampId(remembered(sc, key)?);
    match doc_of(state)?.stamp(id).ok_or_else(|| format!("the stamp \"{key}\" is gone"))?.placement {
        Placement::Projected(p) => Ok((id, p)),
        Placement::Uv(_) => Err(format!("the stamp \"{key}\" is a 2D stamp")),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The drag records and the angles
// ---------------------------------------------------------------------------------------------------------------------

/// `Step::Watch` function: one record per frame in which the selected stamp's placement changed (the first is the
/// placement before the drag, without a ray).
fn watch_drag(state: &AppState, sc: &mut Scratch) {
    let Some(session) = state.session.as_ref() else { return };
    let Some(stamp) = session.selected_stamp.and_then(|id| session.doc.stamp(id)) else { return };
    if sc.frames.last().is_some_and(|f| f.placement == stamp.placement) {
        return;
    }
    sc.frames.push(DragFrame { ray: state.tool_probe.body_drag_ray, placement: stamp.placement });
}

/// The steps that record one drag: clear the records (unless `more`: a drag that continues the last one's records),
/// the frame clock and the ray probe, watch, `drag` (a `Dyn`), stop watching.
fn watched(label: &'static str, more: bool, drag: fn(&AppState, &Scratch) -> Result<Vec<Step>, String>) -> Vec<Step> {
    let clear: fn(&mut AppState, &mut Scratch) -> Result<(), String> = if more {
        |s, sc| {
            s.frame_work.reset();
            remember_undo(s, sc)
        }
    } else {
        |s, sc| {
            sc.frames.clear();
            s.tool_probe.body_drag_ray = None;
            s.frame_work.reset();
            remember_undo(s, sc)
        }
    };
    vec![
        Step::Setup("clear the drag records, the frame clock and the ray probe; remember the history", clear),
        Step::Watch(Some(watch_drag)),
        Step::WaitFrames(1),
        Step::Dyn(label, drag),
        Step::WaitIdle,
        Step::Watch(None),
        Step::Setup("the drag's longest UI frame", |s, sc| {
            let ms = s.frame_work.max.as_secs_f64() * 1000.0;
            log::info!("wrap_steady: the drag's longest UI frame {ms:.1} ms over {} frames, {} records", s.frame_work.frames, sc.frames.len());
            let worst = sc.values.get("ws_worst_frame_us").copied().unwrap_or(0).max((ms * 1000.0) as u64);
            sc.values.insert("ws_worst_frame_us", worst);
            Ok(())
        }),
    ]
}

/// The drag's projected placements after the start, each with the ray of its frame.
fn moves(sc: &Scratch) -> Result<Vec<(wte_core::Ray, Projector)>, String> {
    sc.frames
        .iter()
        .skip(1)
        .map(|f| match (f.ray, f.placement) {
            (Some(ray), Placement::Projected(p)) => Ok((ray, p)),
            _ => Err(format!("a drag frame without a ray or a 3D placement: {f:?}")),
        })
        .collect()
}

/// The start placement of the recorded drag.
fn start_of(sc: &Scratch) -> Result<Projector, String> {
    match sc.frames.first().map(|f| f.placement) {
        Some(Placement::Projected(p)) => Ok(p),
        other => Err(format!("no projected start was recorded ({other:?})")),
    }
}

/// The up direction of frame `p` on the screen (degrees clockwise from screen up) seen along `v`: the image-plane
/// motion of a point moved along the frame's up, which the screen lock keeps (plan 3.1).
fn frame_deg(xf: &ViewXform, p: &Projector, v: Vec3) -> f32 {
    let (cr, cu, f) = xf.camera.basis();
    let (_, up, _) = p.axes();
    let img = up - v * (up.dot(f) / v.dot(f));
    img.dot(cr).atan2(img.dot(cu)).to_degrees()
}

/// Degrees from `a` to `b`, in -180..180.
fn turn(a: f32, b: f32) -> f32 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

/// Largest step between neighbours and largest turn from the first value (degrees).
fn step_drift(a: &[f32]) -> (f32, f32) {
    let step = a.windows(2).map(|w| turn(w[0], w[1]).abs()).fold(0.0, f32::max);
    let drift = a.iter().map(|x| turn(a[0], *x).abs()).fold(0.0, f32::max);
    (step, drift)
}

/// The laid picture of parameterization `w` as seen in `xf` (the S4b metrics): the screen direction (degrees clockwise
/// from up) from the surface point of a picture point to that of the point 0.05 hh above it, at the centre, and the
/// circular mean of it over a grid 0.05 hw apart within 0.5 hw of the centre.
fn picture_look(mesh: &wte_core::MeshData, w: &WrapParam, xf: &ViewXform, hw: f32, hh: f32) -> Option<(f32, f32)> {
    look_of(&|q| w.surface_of(mesh, q).map(|sp| sp.position), xf, hw, hh)
}

/// `picture_look` of a layout given by its picture -> surface map.
fn look_of(surface: &dyn Fn(Vec2) -> Option<Vec3>, xf: &ViewXform, hw: f32, hh: f32) -> Option<(f32, f32)> {
    let dir = |s: Vec2| -> Option<f32> {
        let a = xf.world_to_screen(surface(s)?)?;
        let b = xf.world_to_screen(surface(s + Vec2::new(0.0, 0.05 * hh))?)?;
        let d = b - a;
        (d.length() > 1e-4).then(|| d.x.atan2(-d.y).to_degrees())
    };
    let centre = dir(Vec2::ZERO)?;
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for j in -10..=10 {
        for i in -10..=10 {
            let q = Vec2::new(i as f32, j as f32) * (0.05 * hw);
            if q.length() <= 0.5 * hw
                && let Some(a) = dir(q)
            {
                s += f64::from(a.to_radians()).sin();
                c += f64::from(a.to_radians()).cos();
            }
        }
    }
    Some((centre, s.atan2(c).to_degrees() as f32))
}

/// The parameterization of placement `p` of a stamp whose bake placement is its stored one scaled by `grow` and whose
/// picture has `src` pixels, on the open document (as the cache would make it).
fn param_of(doc: &Document, p: &Projector, grow: Vec2, src: [u32; 2]) -> Option<WrapParam> {
    let bake = Projector { half_size: p.half_size * grow, ..*p };
    wrap_param(&doc.mesh, &doc.bvh, &doc.texel_maps(), src, &bake)
}

/// The factor from stamp `id`'s stored half size to its bake placement's (1 without styles) and its picture's size.
fn bake_of(state: &mut AppState, id: StampId) -> Result<(Vec2, [u32; 2]), String> {
    let doc = state.doc_mut().ok_or("no document")?;
    let stamp = doc.stamp(id).ok_or("no such stamp")?;
    let (Placement::Projected(stored), source) = (stamp.placement, stamp.source.clone()) else { return Err("not a 3D stamp".to_owned()) };
    let Some(Placement::Projected(bake)) = doc.bake_placement(id) else { return Err("no bake placement".to_owned()) };
    let src = doc.stamp_source_size(&source).map_err(|e| format!("{e:?}"))?;
    Ok((bake.half_size / stored.half_size, src))
}

/// The view direction of the press (the ray through the start placement's gizmo centre).
fn press_view(xf: &ViewXform, start: &Projector) -> Result<Vec3, String> {
    let shape = gizmo::gizmo_shape(&Placement::Projected(*start), xf).ok_or("the start's gizmo is not visible")?;
    Ok(xf.camera.ray(shape.center, xf.rect, xf.scene_radius).dir)
}

/// The frame's screen angle in every frame of the recorded drag against the start's (seen along each frame's ray and
/// the press ray): the largest difference, and the list (start first, 0).
fn frame_turns(state: &AppState, sc: &Scratch) -> Result<(f32, Vec<f32>), String> {
    let xf = view_xf(state, ViewId::Main3D)?;
    let start = start_of(sc)?;
    let a0 = frame_deg(&xf, &start, press_view(&xf, &start)?);
    let mut list = vec![0.0f32];
    for (ray, p) in moves(sc)? {
        list.push(turn(a0, frame_deg(&xf, &p, ray.dir)));
    }
    Ok((list.iter().fold(0.0f32, |m, x| m.max(x.abs())), list))
}

fn round3(v: &[f32]) -> Vec<f64> {
    v.iter().map(|x| (f64::from(*x) * 1000.0).round() / 1000.0).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// 1 + 7: the faceted ball
// ---------------------------------------------------------------------------------------------------------------------

/// The zigzag from the press point, in units of the ball's screen radius, for `t` in 0..1.
fn zig(t: f32) -> egui::Vec2 {
    egui::vec2(1.35 * t, 0.4 * t + 0.4 * (5.0 * std::f32::consts::PI * t).sin())
}

/// The zigzag's points from `t0` to `t1` in `n` frames, starting at the selected stamp's gizmo centre.
fn zig_drag(state: &AppState, t0: f32, t1: f32, n: usize) -> Result<Vec<Step>, String> {
    let (xf, shape) = selected_gizmo(state)?;
    let (_, _, r) = model_disc(state, ViewId::Main3D)?;
    let points: Vec<egui::Pos2> =
        (0..=n).map(|k| shape.center + (zig(t0 + (t1 - t0) * k as f32 / n as f32) - zig(t0)) * r).collect();
    Ok(vec![frame_drag(&xf, &points)])
}

fn ball_steps() -> Vec<Step> {
    let mut steps = open_model(false);
    steps.extend([
        Step::Assert("the imported ball is flat-shaded: every shading normal is its triangle's face normal", |s, _| {
            let mesh = &doc_of(s)?.mesh;
            let mut worst = 0.0f32;
            for t in 0..mesh.tri_count() {
                let [a, b, c] = mesh.tri_positions(t);
                let n = (b - a).cross(c - a).normalize();
                for m in mesh.tri_normals(t) {
                    worst = worst.max(m.angle_between(n).to_degrees());
                }
            }
            log::info!("wrap_steady (1): {} triangles, shading normals at most {worst:.5} degrees from the face normals", mesh.tri_count());
            if mesh.tri_count() != 80 || worst > 0.05 {
                return Err(format!("{} triangles, a shading normal {worst} degrees off its face", mesh.tri_count()));
            }
            Ok(())
        }),
        Step::Setup("(1) camera, the Stamp tool in Wrap (Steady wrap on), the arrow's size", |s, _| {
            set_camera(s, 0.2, 0.15)?;
            s.tools.stamp.mode = SurfaceMode::Wrap;
            s.tools.stamp.wrap = WrapOptions::default();
            s.tools.stamp.rotation_deg = 0.0;
            if !s.tools.stamp.steady {
                return Err("the tools' Steady wrap is off (WTE_WRAP_LAYOUT=centre?)".to_owned());
            }
            size_for(s, BALL_HALF)
        }),
        Step::WaitIdle,
        Step::Dyn("(1) New Sticker from the arrow picture", |_, sc| {
            Ok(vec![Step::Do(AppAction::Sticker(StickerAction::NewStickerFromPicture(Some(assets_dir(sc).join(ARROW_PNG)))))])
        }),
        Step::WaitIdle,
        Step::Assert("(1) the arrow sticker is the Stamp tool's source", |s, _| match s.tools.stamp.source {
            crate::state::StampToolSource::Sticker(_) => Ok(()),
            other => Err(format!("the Stamp tool's source is {other:?}")),
        }),
        Step::Do(AppAction::SetTool(ToolKind::Stamp)),
        Step::WaitIdle,
        Step::Dyn("(1) place the arrow sticker on the ball", |s, _| model_click(s, ViewId::Main3D, ZIG_START)),
        Step::WaitIdle,
        Step::Setup("(1) a steady wrapped sticker stamp with the click's view", |s, sc| {
            let (id, p) = selected_projector(s)?;
            let doc = doc_of(s)?;
            let source = &doc.stamp(id).ok_or("no stamp")?.source;
            log::info!("wrap_steady (1): stamp {} {source:?}, {p:?}", id.0);
            if !matches!(source, StampSource::Sticker { .. }) {
                return Err(format!("the arrow is not a layered sticker: {source:?}"));
            }
            if p.mode != SurfaceMode::Wrap || !p.steady || p.lock_view.is_none() {
                return Err(format!("mode {:?}, steady {}, view {:?}", p.mode, p.steady, p.lock_view));
            }
            sc.values.insert("ws_ball", id.0);
            sc.values.insert("ws_ball_undo", doc.history.undo_len() as u64);
            Ok(())
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ball_start", expect: "the faceted 8 x 6 ball (flat facets): the red arrow sticker on a facet left of the centre, pointing straight up on the screen, the Transform gizmo on it; the panel shows Steady wrap ticked" },
    ]);
    steps.extend(watched("(1) first half of the zigzag: 12 frames", false, |s, _| zig_drag(s, 0.0, 0.5, ZIG_FRAMES / 2)));
    steps.extend([
        Step::Assert("(1) one history entry, 12 frames", |s, sc| {
            undo_since(s, sc, 1)?;
            let n = moves(sc)?.len();
            if n == ZIG_FRAMES / 2 { Ok(()) } else { Err(format!("{n} frames made a placement")) }
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ball_mid", expect: "the arrow half way along the zigzag, on the front facet below the middle, pointing straight up on the screen as in steady_ball_start" },
    ]);
    steps.extend(watched("(1) second half of the zigzag: 12 frames", true, |s, _| zig_drag(s, 0.5, 1.0, ZIG_FRAMES / 2)));
    steps.extend([
        Step::Assert("(1) one history entry", |s, sc| undo_since(s, sc, 1)),
        Step::Setup("(1) the 24 frames: screen lock, facets, the laid picture's angles against the old path", ball_measure),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ball_end", expect: "the arrow at the end of the zigzag on the ball's right side, seen at a slant (narrower), still pointing up on the screen as in steady_ball_start and steady_ball_mid" },
        Step::Setup("(1) the panel's Rotation (logged, not asserted: D9)", |s, sc| {
            let (_, p) = stamp_at(s, sc, "ws_ball")?;
            let (right, _, out) = p.axes();
            log::info!(
                "wrap_steady (1): the stamp's frame after the drag: right {right:?}, out {out:?}; panel Rotation {:.2} degrees",
                crate::panels::tool_options::placement_rotation_deg(&Placement::Projected(p))
            );
            Ok(())
        }),
        Step::Dyn("(1) Save As", |_, sc| Ok(vec![Step::Do(AppAction::SaveAs(Some(with_suffix(&sc.out_stem, "_ball.wtep"))))])),
        Step::WaitIdle,
        Step::Assert("(1) saved with wrap_steady (reader 4)", |_, sc| {
            let m = wte_core::project::read_manifest(&with_suffix(&sc.out_stem, "_ball.wtep")).map_err(|e| e.to_string())?;
            let id = StampId(remembered(sc, "ws_ball")?);
            let e = m.stamps.iter().find(|e| e.id == id).ok_or("the sticker is not in the manifest")?;
            let wte_core::project::PlacementEntry::Projected { wrap_steady, wrap_view, .. } = &e.placement else { return Err("saved as a 2D stamp".to_owned()) };
            log::info!("wrap_steady (1): saved: min_reader_version {}, wrap_steady {wrap_steady}, wrap_view {wrap_view:?}", m.min_reader_version);
            if !*wrap_steady || wrap_view.is_none() || m.min_reader_version != 4 {
                return Err(format!("wrap_steady {wrap_steady}, wrap_view {wrap_view:?}, reader {}", m.min_reader_version));
            }
            Ok(())
        }),
    ]);
    steps
}

/// Step 1's measurement over both halves of the zigzag (24 frames): every frame's up on the screen against the
/// start's, the facets under the cursor, the laid picture's centre and mean up (steady path) against the old path's
/// (`moved_to` + the legacy layout on the same rays).
fn ball_measure(state: &mut AppState, sc: &mut Scratch) -> Result<(), String> {
    let id = StampId(remembered(sc, "ws_ball")?);
    let (grow, src) = bake_of(state, id)?;
    let xf = view_xf(state, ViewId::Main3D)?;
    let (frame_max, frame_list) = frame_turns(state, sc)?;
    let start = start_of(sc)?;
    let moves = moves(sc)?;
    let doc = doc_of(state)?;
    // The second drag's press: its lock is re-based on the laid picture only when that differs from the frame's up
    // (`LOOK_SNAP`, fixer of S4); under the same camera it keeps the frame's up, so the 24 frames share one screen angle.
    let mut facets: Vec<Vec3> = Vec::new();
    let v0 = press_view(&xf, &start)?;
    let mut rays = vec![wte_core::Ray { origin: xf.camera.eye(), dir: v0 }];
    rays.extend(moves.iter().map(|(r, _)| *r));
    for ray in &rays {
        let hit = doc.raycast(ray).ok_or("a drag ray misses the ball")?;
        let [a, b, c] = doc.mesh.tri_positions(hit.tri);
        let n = (b - a).cross(c - a).normalize();
        if !facets.iter().any(|f| f.angle_between(n) < 0.01) {
            facets.push(n);
        }
    }
    let (hw, hh) = (start.half_size.x.abs(), start.half_size.y.abs());
    let look = |p: &Projector| -> Result<(f32, f32), String> {
        let w = param_of(doc, p, grow, src).ok_or("no parameterization")?;
        picture_look(&doc.mesh, &w, &xf, hw, hh).ok_or_else(|| "the picture's centre is off the surface".to_owned())
    };
    // The steady path: the recorded placements.
    let mut centre = Vec::new();
    let mut mean = Vec::new();
    for p in std::iter::once(&start).chain(moves.iter().map(|(_, p)| p)) {
        let (c, m) = look(p)?;
        centre.push(c);
        mean.push(m);
    }
    // The check of the method: the last placement's own parameterization equals the document's.
    let last = moves.last().map(|(_, p)| *p).ok_or("no move")?;
    let mine = param_of(doc, &last, grow, src).ok_or("no parameterization")?.stats_for(&last);
    // The old path: the start without the flag, `moved_to` the hit of every frame's ray, the legacy layout.
    let old_start = Projector { steady: false, lock_view: None, ..start };
    let mut old_frame = vec![0.0f32];
    let (mut old_centre, mut old_mean) = (Vec::new(), Vec::new());
    let a0 = frame_deg(&xf, &start, v0);
    for (k, p) in std::iter::once(old_start).chain(moves.iter().map(|(ray, _)| {
        let hit = doc.raycast(ray).expect("checked above");
        old_start.moved_to(hit.position, hit.normal)
    })).enumerate() {
        if k > 0 {
            old_frame.push(turn(a0, frame_deg(&xf, &p, rays[k].dir)));
        }
        let (c, m) = look(&p)?;
        old_centre.push(c);
        old_mean.push(m);
    }
    let ((cs, cd), (ms, md)) = (step_drift(&centre), step_drift(&mean));
    let ((ocs, ocd), (oms, omd)) = (step_drift(&old_centre), step_drift(&old_mean));
    let old_frame_max = old_frame.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let frame_ms = sc.values.get("ws_worst_frame_us").copied().unwrap_or(0) as f64 / 1000.0;
    log::info!(
        "wrap_steady (1): {} frames over {} facets; frame turned at most {frame_max:.4} deg (old rule {old_frame_max:.2}); laid picture: centre step / drift {cs:.2} / {cd:.2} (old {ocs:.2} / {ocd:.2}), mean up {ms:.2} / {md:.2} (old {oms:.2} / {omd:.2}); longest UI frame {frame_ms:.1} ms",
        moves.len(),
        facets.len()
    );
    sc.data.insert(
        "ball".to_owned(),
        serde_json::json!({
            "frames": moves.len(),
            "facets": facets.len(),
            "frame_deg": round3(&frame_list),
            "old_frame_deg": round3(&old_frame),
            "centre_deg": round3(&centre),
            "mean_up_deg": round3(&mean),
            "old_centre_deg": round3(&old_centre),
            "old_mean_up_deg": round3(&old_mean),
            "centre_step_drift": [cs, cd],
            "mean_up_step_drift": [ms, md],
            "old_centre_step_drift": [ocs, ocd],
            "old_mean_up_step_drift": [oms, omd],
            "longest_frame_ms": frame_ms,
        }),
    );
    let theirs = state.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization of the sticker")?;
    if (mine.tris, mine.verts, mine.relaxed, mine.seams) != (theirs.tris, theirs.verts, theirs.relaxed, theirs.seams) {
        return Err(format!("the measured layout is not the document's: {mine:?} against {theirs:?}"));
    }
    if moves.len() != ZIG_FRAMES {
        return Err(format!("{} drag frames made a placement (expected {ZIG_FRAMES})", moves.len()));
    }
    if frame_max > FRAME_DEG {
        return Err(format!("the frame turned {frame_max} degrees on the screen"));
    }
    if facets.len() < 5 {
        return Err(format!("the cursor crossed {} facets", facets.len()));
    }
    if ms > BALL_MEAN_STEP || md > BALL_MEAN_DRIFT {
        return Err(format!("the laid picture's mean up stepped {ms} / drifted {md} degrees (S4b limits {BALL_MEAN_STEP} / {BALL_MEAN_DRIFT})"));
    }
    if cs > NO_REGRESSION * ocs || cd > NO_REGRESSION * ocd {
        return Err(format!("the laid picture's centre stepped {cs} / drifted {cd}, the old path {ocs} / {ocd}"));
    }
    if frame_ms > DRAG_FRAME_MS {
        return Err(format!("a UI frame of the drag took {frame_ms:.1} ms"));
    }
    Ok(())
}

/// Plan step 7: the arrow sticker placed in Project on the ball and dragged along the same zigzag in one drag of 24
/// frames: every frame is `moved_to` on the frame's ray, bit for bit (the depth range re-fitted as before).
fn project_steps() -> Vec<Step> {
    let mut steps = vec![
        Step::Dyn("(7) hide the steady arrow's layer (it lies at the zigzag's end)", |s, sc| {
            Ok(vec![Step::Do(AppAction::SetLayerVisible(stamp_layer(s, StampId(remembered(sc, "ws_ball")?))?, false))])
        }),
        Step::WaitIdle,
        Step::Setup("(7) the Stamp tool in Project", |s, _| {
            s.tools.stamp.mode = SurfaceMode::Project;
            Ok(())
        }),
        Step::Do(AppAction::SetTool(ToolKind::Stamp)),
        Step::WaitIdle,
        Step::Dyn("(7) place the arrow sticker in Project at the zigzag's start", |s, _| model_click(s, ViewId::Main3D, ZIG_START)),
        Step::WaitIdle,
        Step::Setup("(7) a projected stamp without the flag", |s, sc| {
            let (id, p) = selected_projector(s)?;
            if p.mode != SurfaceMode::Project || p.steady || p.lock_view.is_some() {
                return Err(format!("mode {:?}, steady {}, view {:?}", p.mode, p.steady, p.lock_view));
            }
            sc.values.insert("ws_project", id.0);
            Ok(())
        }),
    ];
    steps.extend(watched("(7) the zigzag in one drag of 24 frames", false, |s, _| zig_drag(s, 0.0, 1.0, ZIG_FRAMES)));
    steps.extend([
        Step::Assert("(7) one entry; every frame equals moved_to on its ray, bit for bit", |s, sc| {
            undo_since(s, sc, 1)?;
            let start = start_of(sc)?;
            let doc = doc_of(s)?;
            let moves = moves(sc)?;
            for (k, (ray, now)) in moves.iter().enumerate() {
                let hit = doc.raycast(ray).ok_or_else(|| format!("frame {k}: the ray misses"))?;
                let mut want = start.moved_to(hit.position, hit.normal);
                if !hit.front_face {
                    want.backface_cull = false;
                }
                let got = Projector { depth_front: want.depth_front, depth_back: want.depth_back, ..*now };
                let bits = |q: Quat| q.to_array().map(f32::to_bits);
                if got.origin.to_array().map(f32::to_bits) != want.origin.to_array().map(f32::to_bits) || bits(got.rotation) != bits(want.rotation) || got != want {
                    return Err(format!("frame {k}: {now:?} is not moved_to's {want:?}"));
                }
            }
            // A Project drag has no "the press position is the start" rule (S1 gave it to wrapped drags only): the press
            // frame re-places the decal by `moved_to` on the press ray as before, so 24 moves and the press.
            log::info!("wrap_steady (7): {} Project drag frames equal moved_to bit for bit", moves.len());
            if moves.len() != ZIG_FRAMES + 1 {
                return Err(format!("{} frames made a placement (expected {})", moves.len(), ZIG_FRAMES + 1));
            }
            Ok(())
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "project_ball_end", expect: "the arrow placed again in Project mode and dragged along the same zigzag: at its end on the ball's right side with the projection's depth box (the steady arrow's layer is hidden)" },
    ]);
    steps
}

// ---------------------------------------------------------------------------------------------------------------------
// 2: the Cube sample
// ---------------------------------------------------------------------------------------------------------------------

/// A drag of the selected stamp from its gizmo centre through the screen points of the world points `via` in 12
/// frames.
fn world_drag(state: &AppState, via: &[Vec3]) -> Result<Vec<Step>, String> {
    let (xf, shape) = selected_gizmo(state)?;
    let mut points = vec![shape.center];
    for p in via {
        points.push(world_screen(&xf, *p)?);
    }
    Ok(vec![frame_drag(&xf, &resample(&points, 12))])
}

/// The frame's screen angle in every frame of the recorded drag within `FRAME_DEG` of the start's; logged under `key`
/// with the laid picture's screen angles (centre, mean up; `cube_look`) before and after the drag.
fn locked_frames(state: &mut AppState, sc: &mut Scratch, key: &str, what: &str) -> Result<(), String> {
    let (frame_max, list) = frame_turns(state, sc)?;
    let n = list.len() - 1;
    let start = start_of(sc)?;
    let id = StampId(remembered(sc, "ws_cube")?);
    let (grow, src) = bake_of(state, id)?;
    let xf = view_xf(state, ViewId::Main3D)?;
    let doc = doc_of(state)?;
    let before = param_of(doc, &start, grow, src).and_then(|w| picture_look(&doc.mesh, &w, &xf, start.half_size.x.abs(), start.half_size.y.abs()));
    let (_, end) = stamp_at(state, sc, "ws_cube")?;
    let after = param_of(doc, &end, grow, src).and_then(|w| picture_look(&doc.mesh, &w, &xf, end.half_size.x.abs(), end.half_size.y.abs()));
    log::info!(
        "wrap_steady {what}: {n} frames, the frame turned at most {frame_max:.4} degrees on the screen; the laid picture (centre, mean up, degrees on the screen) before {before:?}, after {after:?}"
    );
    sc.data.insert(
        key.to_owned(),
        serde_json::json!({ "frames": n, "frame_deg": round3(&list), "picture_before_deg": before.map(|(c, m)| [c, m]), "picture_after_deg": after.map(|(c, m)| [c, m]) }),
    );
    if n < 6 || frame_max > FRAME_DEG {
        return Err(format!("{what}: {n} frames, the frame turned {frame_max} degrees"));
    }
    Ok(())
}

fn cube_steps() -> Vec<Step> {
    let mut steps = vec![
        Step::Do(AppAction::ConfirmPending(Pending::OpenSample(SampleKind::Cube))),
        Step::WaitIdle,
        Step::Do(AppAction::SetViewMode(ViewMode::View3D)),
        Step::WaitIdle,
        Step::Setup("(2) camera; the arrow image as the Stamp tool's source, Wrap, turned to show about 30 degrees", |s, sc| {
            set_camera(s, std::f32::consts::FRAC_PI_4, 0.55)?;
            let png = std::fs::read(assets_dir(sc).join(ARROW_PNG)).map_err(|e| e.to_string())?;
            let blob = s.doc_mut().ok_or("no document")?.add_image_blob(ARROW_PNG, Arc::from(png)).map_err(|e| e.to_string())?;
            s.tools.stamp.source = crate::state::StampToolSource::Blob(blob);
            s.tools.stamp.source_name = "arrow".to_owned();
            s.tools.stamp.mode = SurfaceMode::Wrap;
            // The tool's Rotation turns the frame from the camera's up projected onto the face, which on this view of
            // the +Z face is itself turned against the screen's up: 50 shows the arrow about 25 degrees turned (measured: 25.2).
            s.tools.stamp.rotation_deg = CUBE_TURN_DEG;
            size_for(s, CUBE_HALF)
        }),
        Step::Do(AppAction::SetTool(ToolKind::Stamp)),
        Step::WaitIdle,
        Step::Dyn("(2) place the arrow on the +Z face", |s, _| world_click(s, Vec3::new(0.3, 0.05, 0.75))),
        Step::WaitIdle,
        Step::Setup("(2) a steady wrapped stamp on the +Z face", |s, sc| {
            let (id, p) = selected_projector(s)?;
            log::info!("wrap_steady (2): stamp {} {p:?}", id.0);
            if p.mode != SurfaceMode::Wrap || !p.steady || p.axes().2.angle_between(Vec3::Z).to_degrees() > 0.01 {
                return Err(format!("mode {:?}, steady {}, out {:?}", p.mode, p.steady, p.axes().2));
            }
            sc.values.insert("ws_cube", id.0);
            Ok(())
        }),
    ];
    steps.extend(watched("(2) across the edge, the picture over it", false, |s, _| world_drag(s, &[Vec3::new(0.75, 0.05, 0.75), Vec3::new(0.75, 0.05, 0.71)])));
    steps.extend([
        Step::Setup("(2) the edge: the screen lock, one entry, an exact layout on the faces", |s, sc| {
            undo_since(s, sc, 1)?;
            locked_frames(s, sc, "cube_edge", "(2) edge")?;
            let (id, p) = stamp_at(s, sc, "ws_cube")?;
            let st = s.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization")?;
            log::info!("wrap_steady (2): after the edge drag {p:?}; {st:?}");
            if st.relaxed {
                return Err(format!("the layout across the edge is relaxed: {st:?}"));
            }
            Ok(())
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_cube_edge", expect: "the Cube sample from above a front corner: the red arrow, turned about 25 degrees on the screen as it was placed, folded over the vertical edge between the two front faces, unbroken and straight on both" },
    ]);
    steps.extend(watched("(2) up round the top corner, the picture over it", false, |s, _| world_drag(s, &[Vec3::new(0.75, 0.55, 0.71), Vec3::new(0.66, 0.75, 0.66)])));
    steps.extend([
        Step::Setup("(2) the corner: the screen lock, one entry", |s, sc| {
            undo_since(s, sc, 1)?;
            locked_frames(s, sc, "cube_corner", "(2) corner")?;
            let (id, p) = stamp_at(s, sc, "ws_cube")?;
            let st = s.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization")?;
            log::info!("wrap_steady (2): after the corner drag {p:?}; {st:?}");
            Ok(())
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_cube_corner", expect: "the arrow dragged up round the top corner: centred on the top face next to the corner, still turned about 25 degrees on the screen; over the corner a clean cut (a notch), no smear or stretched texels" },
        Step::Dyn("(2) Save As", |_, sc| Ok(vec![Step::Do(AppAction::SaveAs(Some(with_suffix(&sc.out_stem, "_cube.wtep"))))])),
        Step::WaitIdle,
        Step::Assert("(2) saved with wrap_steady", |_, sc| {
            let m = wte_core::project::read_manifest(&with_suffix(&sc.out_stem, "_cube.wtep")).map_err(|e| e.to_string())?;
            let steady: Vec<bool> = m.stamps.iter().map(|e| matches!(&e.placement, wte_core::project::PlacementEntry::Projected { wrap_steady: true, .. })).collect();
            log::info!("wrap_steady (2): saved: min_reader_version {}, wrap_steady {steady:?}", m.min_reader_version);
            if steady != [true] || m.min_reader_version != 4 {
                return Err(format!("wrap_steady {steady:?}, reader {}", m.min_reader_version));
            }
            Ok(())
        }),
    ]);
    steps
}

// ---------------------------------------------------------------------------------------------------------------------
// 3-6: the dome with the welded rod
// ---------------------------------------------------------------------------------------------------------------------

/// The dome's height where the rod stands.
fn foot() -> f32 {
    (1.0 - ROD_R * ROD_R).sqrt()
}

/// True for a triangle of the rod (every corner within its radius of the axis).
fn on_rod(mesh: &wte_core::MeshData, tri: u32) -> bool {
    mesh.tri_positions(tri).iter().all(|p| Vec2::new(p.x, p.z).length() <= ROD_R * 1.001 + 1e-5)
}

/// A ring of the picture through the document's layout: 64 samples at `rho` x `hw` from the centre, as directions from
/// the dome's centre (the origin); the ring's own centre (their mean) and the angular radius of every sample about it.
#[derive(Debug, Default)]
struct RingM {
    roundness: f64,
    mean: f64,
    none: u32,
    on_rod: u32,
    centre: DVec3,
}

fn ring_m(doc: &Document, id: StampId, hw: f32, rho: f32) -> RingM {
    let mut out = RingM::default();
    let mut dirs = Vec::new();
    for k in 0..64 {
        let a = std::f32::consts::TAU * k as f32 / 64.0;
        match doc.stamp_wrap_surface(id, Vec2::new(a.cos(), a.sin()) * rho * hw) {
            Some(sp) => {
                if on_rod(&doc.mesh, sp.tri) {
                    out.on_rod += 1;
                }
                dirs.push(sp.position.as_dvec3().normalize());
            }
            None => out.none += 1,
        }
    }
    if dirs.is_empty() {
        return out;
    }
    let c = dirs.iter().copied().sum::<DVec3>().normalize();
    let d: Vec<f64> = dirs.iter().map(|q| q.dot(c).clamp(-1.0, 1.0).acos()).collect();
    let (lo, hi) = d.iter().fold((f64::INFINITY, 0.0f64), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    out.mean = d.iter().sum::<f64>() / d.len() as f64;
    out.roundness = (hi - lo) / out.mean.max(1e-12);
    out.centre = c;
    out
}

/// The ring of the stamp under `key` (cached parameterization made first), its centre's distance from the rod's axis
/// and from the stamp's origin (in half widths), the steady info and the panel's line; asserts the step-3 limits.
fn ring_check(state: &mut AppState, sc: &mut Scratch, key: &'static str, what: &'static str, at_axis: bool) -> Result<(), String> {
    let (id, p) = stamp_at(state, sc, key)?;
    let st = state.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization")?;
    let doc = doc_of(state)?;
    let info = doc.stamp_wrap_steady(id).ok_or("no steady info")?;
    let hw = p.half_size.x.abs();
    let (r5, r8) = (ring_m(doc, id, hw, 0.5), ring_m(doc, id, hw, 0.8));
    let axis_off = r8.centre.angle_between(DVec3::Y) / f64::from(hw);
    let origin_dir = p.origin.as_dvec3().normalize();
    let origin_off = r8.centre.angle_between(origin_dir) / f64::from(hw);
    let origin_off5 = r5.centre.angle_between(origin_dir) / f64::from(hw);
    let origin_axis = Vec2::new(p.origin.x, p.origin.z).length();
    log::info!(
        "wrap_steady {what}: origin {:?} ({:.2} r off the axis), {info:?}, {st:?}; ring 0.5: {r5:?}; ring 0.8: {r8:?}; ring centre {axis_off:.4} hw off the axis, {origin_off:.4} hw off the origin",
        p.origin,
        origin_axis / ROD_R
    );
    let key: String = what.chars().filter_map(|c| if c.is_ascii_alphanumeric() { Some(c) } else if c == ' ' { Some('_') } else { None }).collect();
    sc.data.insert(
        format!("ring{key}"),
        serde_json::json!({
            "roundness": [r5.roundness, r8.roundness],
            "mean_rad": [r5.mean, r8.mean],
            "none": [r5.none, r8.none],
            "on_rod": [r5.on_rod, r8.on_rod],
            "centre_off_axis_hw": axis_off,
            "centre_off_origin_hw": origin_off,
            "centre_off_origin_hw_05": origin_off5,
            "origin_off_axis_r": origin_axis / ROD_R,
            "islands": info.islands,
            "steady_anchor": info.steady_anchor,
            "level_deg": info.level_deg,
            "seams": st.seams,
        }),
    );
    if !p.steady || info.islands != 1 {
        return Err(format!("{what}: steady {}, {info:?}", p.steady));
    }
    if r8.roundness > RING_ROUND || r8.none > 0 || r8.on_rod > 0 || r5.none > 0 || r5.on_rod > 0 {
        return Err(format!("{what}: ring 0.8 {r8:?}, ring 0.5 {r5:?} (roundness limit {RING_ROUND})"));
    }
    if at_axis && origin_axis > 1.5 * ROD_R {
        return Err(format!("{what}: the centre lies {} r from the rod's axis", origin_axis / ROD_R));
    }
    if origin_off > RING_CENTRE_HW || origin_off5 > RING_CENTRE_HW {
        return Err(format!("{what}: the ring's centre lies {origin_off} hw (0.8) / {origin_off5} hw (0.5) from the stamp's origin (limit {RING_CENTRE_HW})"));
    }
    Ok(())
}

/// The selected stamp's panel line about pressed raised parts, as drawn in the last frames.
fn pressed_line_is_one(state: &AppState) -> Result<(), String> {
    match state.tool_probe.pressed_line.as_deref() {
        Some("Pressed over 1 small raised part") => Ok(()),
        other => Err(format!("the panel's line is {other:?}")),
    }
}

/// The panel of the selected stamp shown afresh (Tool tab, the probe's line cleared).
fn show_panel() -> Vec<Step> {
    vec![
        Step::Setup("the Tool tab; clear the panel probe", |s, _| {
            s.upper_tab = UpperTab::Tool;
            s.tool_probe.pressed_line = None;
            Ok(())
        }),
        Step::WaitIdle,
        Step::WaitFrames(3),
    ]
}

/// A drag of the selected stamp from its gizmo centre to the screen point of `target`, 12 frames.
fn drag_to(state: &AppState, target: Vec3) -> Result<Vec<Step>, String> {
    world_drag(state, &[target])
}

/// The rod's side point facing the camera, 0.15 above the dome.
fn side_point(state: &AppState) -> Result<Vec3, String> {
    let eye = view_xf(state, ViewId::Main3D)?.camera.eye();
    let towards = Vec2::new(eye.x, eye.z).normalize();
    Ok(Vec3::new(towards.x * ROD_R, foot() + 0.15, towards.y * ROD_R))
}

/// A dome point 0.25 hw from the rod's axis, to the side as seen from the camera.
fn beside_point(state: &AppState) -> Result<Vec3, String> {
    let eye = view_xf(state, ViewId::Main3D)?.camera.eye();
    let towards = Vec2::new(eye.x, eye.z).normalize();
    let side = Vec2::new(-towards.y, towards.x);
    let theta = 0.25 * DOME_HALF;
    Ok(Vec3::new(side.x * theta.sin(), theta.cos(), side.y * theta.sin()))
}

/// The layer of stamp `id` in its home set.
fn stamp_layer(state: &AppState, id: StampId) -> Result<LayerId, String> {
    let doc = doc_of(state)?;
    let home = doc.stamp(id).ok_or("no stamp")?.home_set;
    doc.stamp_layers(id).into_iter().find(|(s, _)| *s == home).map(|(_, l)| l).ok_or_else(|| "the stamp has no layer".to_owned())
}

fn dome_steps() -> Vec<Step> {
    let mut steps = open_model(true);
    steps.extend([
        Step::Setup("(3) camera from 57 degrees above the horizon; the ring image, Wrap, its size", |s, sc| {
            let b = doc_of(s)?.mesh.bounds;
            log::info!("wrap_steady (3): dome bounds {b:?}");
            if (b.max.y - (foot() + ROD_H)).abs() > 1e-4 || (b.max.x - 0.866).abs() > 0.01 {
                return Err(format!("the imported dome's bounds {b:?} are not the generated ones"));
            }
            set_camera(s, 0.3, 1.0)?;
            let png = std::fs::read(assets_dir(sc).join(RING_PNG)).map_err(|e| e.to_string())?;
            let blob = s.doc_mut().ok_or("no document")?.add_image_blob(RING_PNG, Arc::from(png)).map_err(|e| e.to_string())?;
            s.tools.stamp.source = crate::state::StampToolSource::Blob(blob);
            s.tools.stamp.source_name = "ring".to_owned();
            s.tools.stamp.mode = SurfaceMode::Wrap;
            s.tools.stamp.rotation_deg = 0.0;
            size_for(s, DOME_HALF)
        }),
        Step::Do(AppAction::SetTool(ToolKind::Stamp)),
        Step::WaitIdle,
        Step::Setup("(3) remember the history", remember_undo),
        Step::Dyn("(3) place the ring with the cursor on the rod's tip", |s, _| world_click(s, Vec3::new(0.0, foot() + ROD_H, 0.0))),
        Step::WaitIdle,
        Step::Setup("(3) remember the ring (the placement one entry)", |s, sc| {
            undo_since(s, sc, 1)?;
            let (id, p) = selected_projector(s)?;
            log::info!("wrap_steady (3): ring stamp {} {p:?}", id.0);
            sc.values.insert("ws_ring", id.0);
            Ok(())
        }),
    ]);
    steps.extend(show_panel());
    steps.extend([
        Step::Setup("(3) tip: one island pressed, round, at the rod's foot", |s, sc| ring_check(s, sc, "ws_ring", "(3) tip", true)),
        Step::Assert("(3) tip: the panel says Pressed over 1 small raised part", |s, _| pressed_line_is_one(s)),
        Step::Setup("(3) remember the tip's composite and the history", |s, sc| {
            remember_composite(s, sc, "ws_tip")?;
            remember_undo(s, sc)
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ring_tip", expect: "the dome with the thin rod in its middle: the blue ring (tick at the top) even and round on the dome, centred on the rod's foot; the rod stands in the ring's clear middle; the panel says Pressed over 1 small raised part" },
        Step::Dyn("(3) drag the ring to the rod's side", |s, _| drag_to(s, side_point(s)?)),
        Step::WaitIdle,
        Step::Assert("(3) side: one entry", |s, sc| undo_since(s, sc, 1)),
    ]);
    steps.extend(show_panel());
    steps.extend([
        Step::Setup("(3) side: one island pressed, round, at the rod's foot", |s, sc| ring_check(s, sc, "ws_ring", "(3) side", true)),
        Step::Assert("(3) side: the panel line", |s, _| pressed_line_is_one(s)),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ring_side", expect: "after a drag with the cursor on the rod's side: the same round ring, still centred on the rod's foot (the frame sits at the foot, not under the cursor)" },
        Step::Setup("(3) remember the history", remember_undo),
        Step::Dyn("(3) drag the ring beside the rod", |s, _| drag_to(s, beside_point(s)?)),
        Step::WaitIdle,
        Step::Assert("(3) beside: one entry", |s, sc| undo_since(s, sc, 1)),
    ]);
    steps.extend(show_panel());
    steps.extend([
        Step::Setup("(3) beside: one island pressed, round", |s, sc| ring_check(s, sc, "ws_ring", "(3) beside", false)),
        Step::Assert("(3) beside: the panel line", |s, _| pressed_line_is_one(s)),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_ring_beside", expect: "after a drag beside the rod: the ring moved a little to the side, still even and round on the dome; the rod inside it, off its centre" },
        // (4)
        Step::Do(AppAction::Undo),
        Step::Do(AppAction::Undo),
        Step::WaitIdle,
        Step::Dyn("(4) select the ring", |_, sc| Ok(vec![Step::Do(AppAction::SelectStamp(Some(StampId(remembered(sc, "ws_ring")?))))])),
        Step::WaitIdle,
        Step::Assert("(4) two undos: the tip's composite", |s, sc| ws_hash_is_key(s, sc, "ws_tip")),
        Step::Setup("(4) remember the history", remember_undo),
    ]);
    steps.extend(show_panel());
    steps.extend([
        Step::Dyn("(4) bring the Steady wrap checkbox into view", |s, _| super::sticker_tab::reveal(s, PanelHit::StampSteadyWrap)),
        Step::WaitFrames(3),
        Step::Dyn("(4) untick Steady wrap", |s, _| super::sticker_tab::hit_click(s, PanelHit::StampSteadyWrap)),
        Step::WaitIdle,
        Step::Setup("(4) unticked: one entry, the legacy layout, not round", |s, sc| {
            undo_since(s, sc, 1)?;
            let (id, p) = stamp_at(s, sc, "ws_ring")?;
            s.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization")?;
            let doc = doc_of(s)?;
            let hw = p.half_size.x.abs();
            let (r5, r8) = (ring_m(doc, id, hw, 0.5), ring_m(doc, id, hw, 0.8));
            log::info!("wrap_steady (4): unticked: steady {}, view {:?}, {:?}; ring 0.5 {r5:?}; ring 0.8 {r8:?}", p.steady, p.lock_view, doc.stamp_wrap_stats(id));
            sc.data.insert("legacy_ring_tip".to_owned(), serde_json::json!({ "roundness": [r5.roundness, r8.roundness], "none": [r5.none, r8.none], "on_rod": [r5.on_rod, r8.on_rod] }));
            if p.steady || p.lock_view.is_some() || p.mode != SurfaceMode::Wrap {
                return Err(format!("steady {}, view {:?}, mode {:?}", p.steady, p.lock_view, p.mode));
            }
            if r8.roundness < 0.5 * E0_LEGACY_TIP {
                return Err(format!("the legacy ring's roundness {} is under half of E0's {E0_LEGACY_TIP}", r8.roundness));
            }
            remember_undo(s, sc)
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "legacy_ring_tip", expect: "Steady wrap unticked (the old look): the ring laid over the rod, torn and not round, pieces of it off the ring; the panel warns about the laid picture" },
        Step::Dyn("(4) Save As (unticked)", |_, sc| Ok(vec![Step::Do(AppAction::SaveAs(Some(with_suffix(&sc.out_stem, "_legacy.wtep"))))])),
        Step::WaitIdle,
        Step::Assert("(4) saved without wrap_steady and wrap_view (reader 3)", |_, sc| {
            let m = wte_core::project::read_manifest(&with_suffix(&sc.out_stem, "_legacy.wtep")).map_err(|e| e.to_string())?;
            let e = m.stamps.first().ok_or("no stamp saved")?;
            let wte_core::project::PlacementEntry::Projected { wrap_steady, wrap_view, mode, .. } = &e.placement else { return Err("a 2D stamp".to_owned()) };
            log::info!("wrap_steady (4): saved unticked: reader {}, mode {mode:?}, wrap_steady {wrap_steady}, wrap_view {wrap_view:?}", m.min_reader_version);
            if *wrap_steady || wrap_view.is_some() || m.min_reader_version != 3 || mode != "wrap" {
                return Err(format!("wrap_steady {wrap_steady}, wrap_view {wrap_view:?}, reader {}", m.min_reader_version));
            }
            Ok(())
        }),
        Step::Dyn("(4) tick Steady wrap again", |s, _| super::sticker_tab::hit_click(s, PanelHit::StampSteadyWrap)),
        Step::WaitIdle,
        Step::Setup("(4) ticked again: one entry, steady without a view (S4b), round", |s, sc| {
            undo_since(s, sc, 1)?;
            let (_, p) = stamp_at(s, sc, "ws_ring")?;
            if !p.steady || p.lock_view.is_some() {
                return Err(format!("steady {}, view {:?}", p.steady, p.lock_view));
            }
            ring_check(s, sc, "ws_ring", "(4) ticked again", true)?;
            let same = composite_hash(doc_of(s)?) == remembered(sc, "ws_tip")?;
            log::info!("wrap_steady (4): ticked again: the tip's composite {same} (a stamp ticked again lays without a view until its next drag, S4b)");
            Ok(())
        }),
        Step::Do(AppAction::Undo),
        Step::Do(AppAction::Undo),
        Step::WaitIdle,
        Step::Assert("(4) the two clicks undone: step 3's composite", |s, sc| {
            let (_, p) = stamp_at(s, sc, "ws_ring")?;
            if !p.steady || p.lock_view.is_none() {
                return Err(format!("steady {}, view {:?}", p.steady, p.lock_view));
            }
            ws_hash_is_key(s, sc, "ws_tip")
        }),
    ]);
    steps.extend(sticker_and_text_steps());
    steps
}

/// `ws_hash_is` for any remembered key.
fn ws_hash_is_key(state: &AppState, sc: &Scratch, key: &str) -> Result<(), String> {
    let now = composite_hash(doc_of(state)?);
    if now == remembered(sc, key)? { Ok(()) } else { Err(format!("the composite differs from \"{key}\"")) }
}

/// Steps 5 and 6: the ring as a layered sticker with a 12-px stroke and the text "STEADY" over the rod; save, reopen.
fn sticker_and_text_steps() -> Vec<Step> {
    let mut steps = vec![
        Step::Dyn("(5) hide the ring image's layer", |s, sc| {
            Ok(vec![Step::Do(AppAction::SetLayerVisible(stamp_layer(s, StampId(remembered(sc, "ws_ring")?))?, false))])
        }),
        Step::WaitIdle,
        Step::Dyn("(5) New Sticker from the ring picture", |_, sc| {
            Ok(vec![Step::Do(AppAction::Sticker(StickerAction::NewStickerFromPicture(Some(assets_dir(sc).join(RING_PNG)))))])
        }),
        Step::WaitIdle,
        Step::Do(AppAction::SetTool(ToolKind::Stamp)),
        Step::WaitIdle,
        Step::Dyn("(5) place the ring sticker with the cursor on the rod's tip", |s, _| world_click(s, Vec3::new(0.0, foot() + ROD_H, 0.0))),
        Step::WaitIdle,
        Step::Setup("(5) remember the sticker", |s, sc| {
            let (id, _) = selected_projector(s)?;
            let source = &doc_of(s)?.stamp(id).ok_or("no stamp")?.source;
            if !matches!(source, StampSource::Sticker { .. }) {
                return Err(format!("the ring is not a layered sticker: {source:?}"));
            }
            sc.values.insert("ws_sticker", id.0);
            remember_undo(s, sc)
        }),
        Step::Dyn("(5) a 12-px black stroke (stamp styles)", |_, sc| {
            let styles = wte_core::StyleStack {
                stroke: Some(wte_core::Stroke { on: true, width: 12.0, position: wte_core::StrokePos::Outside, color: [0, 0, 0, 255], opacity: 1.0 }),
                ..wte_core::StyleStack::default()
            };
            Ok(vec![Step::Do(AppAction::Sticker(StickerAction::SetStampStyles(vec![StampId(remembered(sc, "ws_sticker")?)], Box::new(styles), Commit::Final)))])
        }),
        Step::WaitIdle,
        Step::Setup("(5) the sticker: one entry, the bake grown by the stroke, one island, round", |s, sc| {
            undo_since(s, sc, 1)?;
            let id = StampId(remembered(sc, "ws_sticker")?);
            let (grow, src) = bake_of(s, id)?;
            log::info!("wrap_steady (5): the sticker's bake placement grows by {grow:?}, picture {src:?}");
            if grow.x <= 1.0 {
                return Err(format!("the stroke did not grow the bake placement: {grow:?}"));
            }
            ring_check(s, sc, "ws_sticker", "(5) sticker", true)
        }),
    ];
    steps.extend(show_panel());
    steps.extend([
        Step::Assert("(5) sticker: the panel line", |s, _| pressed_line_is_one(s)),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_sticker_ring", expect: "the ring as a layered sticker with a black 12-px stroke round both its edges, even and round on the dome, centred on the rod (the ring image's layer hidden)" },
        Step::Dyn("(5) hide the sticker's layer", |s, sc| {
            Ok(vec![Step::Do(AppAction::SetLayerVisible(stamp_layer(s, StampId(remembered(sc, "ws_sticker")?))?, false))])
        }),
        Step::WaitIdle,
        Step::Setup("(5) Text tool: \"STEADY\" in Wrap", |s, _| {
            s.tools.text.content = "STEADY".to_owned();
            s.tools.text.em_frac = 0.2;
            s.tools.text.color = [20, 20, 20, 255];
            s.tools.stamp.mode = SurfaceMode::Wrap;
            Ok(())
        }),
        Step::Do(AppAction::SetTool(ToolKind::Text)),
        Step::WaitIdle,
        Step::Dyn("(5) place the text with the cursor on the rod's tip", |s, _| world_click(s, Vec3::new(0.0, foot() + ROD_H, 0.0))),
        Step::WaitIdle,
        Step::Setup("(5) the text: steady, its rows straight over the rod", text_check),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_text", expect: "the text STEADY wrapped over the dome, centred on the rod, its letters upright in one line (the rod pressed into it, standing in the A); both rings hidden" },
        // (6)
        Step::Dyn("(6) show the ring image again, hide the text", |s, sc| {
            let (text, _) = text_stamp(s)?;
            Ok(vec![
                Step::Do(AppAction::SetLayerVisible(stamp_layer(s, StampId(remembered(sc, "ws_ring")?))?, true)),
                Step::Do(AppAction::SetLayerVisible(stamp_layer(s, text)?, false)),
            ])
        }),
        Step::WaitIdle,
        Step::Do(AppAction::SelectStamp(None)),
        Step::WaitIdle,
        Step::Setup("(6) remember the composites", |s, sc| remember_composite(s, sc, "ws_saved")),
        Step::Dyn("(6) Save As", |_, sc| Ok(vec![Step::Do(AppAction::SaveAs(Some(with_suffix(&sc.out_stem, "_dome.wtep"))))])),
        Step::WaitIdle,
        Step::Dyn("(6) reopen", |_, sc| Ok(vec![Step::Do(AppAction::OpenProject(Some(with_suffix(&sc.out_stem, "_dome.wtep"))))])),
        Step::WaitIdle,
        Step::Assert("(6) reopened: the same composites, reader 4, wrap_steady on the three stamps", |s, sc| {
            let path = with_suffix(&sc.out_stem, "_dome.wtep");
            if session_of(s)?.path.as_deref() != Some(path.as_path()) {
                return Err(format!("the open document is {:?}", session_of(s)?.path));
            }
            ws_hash_is_key(s, sc, "ws_saved")?;
            let m = wte_core::project::read_manifest(&path).map_err(|e| e.to_string())?;
            let steady: Vec<(String, bool, bool)> = m
                .stamps
                .iter()
                .map(|e| match &e.placement {
                    wte_core::project::PlacementEntry::Projected { wrap_steady, wrap_view, .. } => (e.name.clone(), *wrap_steady, wrap_view.is_some()),
                    _ => (e.name.clone(), false, false),
                })
                .collect();
            log::info!("wrap_steady (6): reopened: reader {}, stamps (name, wrap_steady, wrap_view) {steady:?}", m.min_reader_version);
            if m.min_reader_version != 4 || steady.len() != 3 || steady.iter().any(|(_, st, view)| !st || !view) {
                return Err(format!("reader {}, {steady:?}", m.min_reader_version));
            }
            Ok(())
        }),
        quiet(),
        Step::WaitFrames(2),
        Step::Shot { name: "steady_reopened", expect: "the reopened dome project: the ring image even and round round the rod, as saved (the sticker's and the text's layers hidden)" },
    ]);
    steps
}

/// Step 5's text: steady, one island pressed, and its baseline straight: the chords from the centre to the baseline
/// at -+0.2 .. 0.8 hw, in the dome's tangent plane at the rod's foot, keep the frame's right axis within
/// `TEXT_ROWS_DEG` (S3's measure; samples on the rod are left out).
fn text_check(state: &mut AppState, sc: &mut Scratch) -> Result<(), String> {
    let (id, _) = text_stamp(state)?;
    let st = state.doc_mut().ok_or("no document")?.ensure_wrap_param(id).ok_or("no parameterization of the text")?;
    let doc = doc_of(state)?;
    let Some(Placement::Projected(p)) = doc.stamp(id).map(|s| s.placement) else { return Err("the text is not 3D".to_owned()) };
    let info = doc.stamp_wrap_steady(id).ok_or("no steady info")?;
    let hw = p.half_size.x.abs();
    let c = DVec3::Y;
    let right = p.axes().0.as_dvec3();
    let rx = (right - c * right.dot(c)).normalize();
    let ry = c.cross(rx);
    let angles: Vec<f64> = [-0.8f32, -0.6, -0.4, -0.2, 0.2, 0.4, 0.6, 0.8]
        .iter()
        .filter_map(|&x| {
            let sp = doc.stamp_wrap_surface(id, Vec2::new(x * hw, 0.0))?;
            if on_rod(&doc.mesh, sp.tri) {
                return None;
            }
            let v = (sp.position.as_dvec3() - c) * f64::from(x.signum());
            let v = v - c * v.dot(c);
            (v.length() > 1e-9).then(|| v.dot(ry).atan2(v.dot(rx)).to_degrees())
        })
        .collect();
    let spread = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max) - angles.iter().copied().fold(f64::INFINITY, f64::min);
    log::info!("wrap_steady (5): text {p:?}, {info:?}, {st:?}; baseline angles {angles:.3?}, spread {spread:.3} degrees");
    sc.data.insert("text".to_owned(), serde_json::json!({ "half_size": [p.half_size.x, p.half_size.y], "islands": info.islands, "rows_deg": angles, "spread_deg": spread }));
    // check-S6: the rod is pressed into the text (one island), as ARCHITECTURE 8.11 says this step asserts.
    if !p.steady || p.mode != SurfaceMode::Wrap || info.islands != 1 || angles.len() < 6 || spread > TEXT_ROWS_DEG {
        return Err(format!("steady {}, mode {:?}, {info:?}, {} row angles, spread {spread}", p.steady, p.mode, angles.len()));
    }
    Ok(())
}
