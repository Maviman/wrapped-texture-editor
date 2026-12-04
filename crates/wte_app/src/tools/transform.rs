//! Transform (ARCHITECTURE.md 8.6): selects stamps and moves, scales and rotates the selected one with its gizmo, in
//! the view that matches its placement kind. Drags are live `Commit::Preview` edits finished by one `Commit::Final`.

use eframe::egui;
use glam::{Vec2, Vec3};
use wte_core::{Commit, Placement, Projector, StampId, StampSource, SurfaceMode};

use crate::state::{AppState, ViewId};
use crate::tools::text_path::{self, PathDrag, PathPoints};
use crate::tools::{Surface, Tool, ViewPointer, ViewXform, error_text};
use crate::view::gizmo::{self, GizmoHandle, GizmoShape};

/// Wheel step of the scale (x1.1 per notch) and the rotation (5 degrees per notch).
const SCALE_STEP: f32 = 1.1;
const ROTATE_STEP: f32 = 5.0 * std::f32::consts::PI / 180.0;
/// Limits of one drag's scale ratio.
const MIN_RATIO: f32 = 0.01;
const MAX_RATIO: f32 = 100.0;
/// Below this cursor distance (points) from the centre a corner drag does not scale along that axis.
const MIN_LEVER: f32 = 2.0;

/// A gizmo drag in progress.
#[derive(Copy, Clone, Debug)]
struct Drag {
    id: StampId,
    handle: GizmoHandle,
    view: ViewId,
    start: Placement,
    shape: GizmoShape,
    press: egui::Pos2,
    /// Body drag: offset from the cursor to the decal centre on screen.
    grab: egui::Vec2,
    current: Placement,
    moved: bool,
    /// Rotate drag: cursor angle of the last frame and the accumulated turn (radians, clockwise on screen).
    angle_last: f32,
    angle_total: f32,
    /// +1 when the viewer sees the projected decal from its front (+Z) side, else -1.
    view_sign: f32,
    /// The projected decal's depth range was automatic when the drag started: it is re-fitted to the surface under
    /// the new footprint (6.5); a depth typed in by the user is kept (and scaled along).
    auto_depth: bool,
    /// Steady wrap (STEADY_WRAP_PLAN 3.1): the screen lock of a wrapped stamp's body drag (every wrapped stamp,
    /// steady or not); `None` for every other drag.
    lock: Option<Lock>,
}

/// Steady wrap (STEADY_WRAP_PLAN 3.1): what a wrapped stamp's body drag keeps from its press. Drag state only.
#[derive(Copy, Clone, Debug)]
struct Lock {
    /// The start frame's up (`from_right`: its right) as seen along the press ray, as a unit direction in the camera's
    /// (right, up) plane; for a steady stamp whose layout the cache holds, the up that keeps the laid picture as it lies
    /// (fixer of S4, `lock_of`).
    s: egui::Vec2,
    from_right: bool,
    /// The smaller half size of the stamp's bake placement (the footprint probe's `m`; steady stamps).
    m: f32,
}

/// Steady wrap (STEADY_WRAP_PLAN 3.1): the screen lock of a wrapped stamp's body drag pressed in a 3D view: with
/// `(cr, cu, f)` the camera's basis and `v0` the ray through the gizmo's centre, the start frame's up `a` seen along
/// `v0` is `w0 = a - v0 (a . f) / (v0 . f)` (a vector in the camera plane), `s = (w0 . cr, w0 . cu)` normalised; when
/// the up points along the view (`|s| < 1e-4`) the right is locked instead. `None` for any other placement or view.
///
/// Fixer of S4 (check-S4 finding 1; D1: "turning the camera between drags does not turn it"): a steady stamp's layout
/// depends on the view its lock was made along (S4b: carried and levelled along `lock_view`), and the drag's first frame
/// stores `v0`'s successor as the new view. Pressed under another camera, the frame's up would re-level the picture along
/// the new view and turn it on the screen at that frame. So for a steady stamp whose parameterization the cache holds
/// the lock takes `a` = the direction under which the laid picture lies again as it lies now
/// (`Document::stamp_wrap_look`, the laid picture's look along `v0`); the frame turns at the first frame, the picture
/// does not, and both then keep that screen angle for the rest of the drag. Within `LOOK_SNAP` of the frame's own up
/// (pressed along the view it was laid along, e.g. a drag after a drag) the frame's up is kept bit for bit; without a
/// cached layout (a pending bake) the frame's up as before.
fn lock_of(state: &AppState, xf: &ViewXform, id: StampId, placement: &Placement, center: egui::Pos2) -> Option<Lock> {
    let Placement::Projected(p) = placement else { return None };
    if !xf.is_3d || p.mode != SurfaceMode::Wrap {
        return None;
    }
    let (cr, cu, f) = xf.camera.basis();
    let v0 = xf.camera.ray(center, xf.rect, xf.scene_radius).dir;
    let vf = v0.dot(f);
    if !vf.is_finite() || vf.abs() < 1e-6 {
        return None;
    }
    let on_screen = |a: Vec3| {
        let w0 = a - v0 * (a.dot(f) / vf);
        egui::vec2(w0.dot(cr), w0.dot(cu))
    };
    let (right, up, _) = p.axes();
    let (s, from_right) = match on_screen(up) {
        s if s.length() >= 1e-4 => (s, false),
        _ => (on_screen(right), true),
    };
    let len = s.length();
    if !len.is_finite() || len < 1e-4 {
        return None;
    }
    let (mut s, mut from_right) = (s.normalized(), from_right);
    if p.steady
        && let Some(a) = state.doc().and_then(|d| d.stamp_wrap_look(id, v0))
    {
        let t = on_screen(a);
        let tl = t.length();
        if tl.is_finite() && tl >= 1e-4 {
            let t = t / tl;
            let same = !from_right && s.dot(t) > 0.0 && (s.x * t.y - s.y * t.x).abs() <= LOOK_SNAP;
            if !same {
                (s, from_right) = (t, false);
            }
        }
    }
    let bake = match state.doc().and_then(|d| d.bake_placement(id)) {
        Some(Placement::Projected(b)) => b,
        _ => *p,
    };
    Some(Lock { s, from_right, m: bake.half_size.x.abs().min(bake.half_size.y.abs()) })
}

/// Fixer of S4 (`lock_of`): the laid picture's look along the press ray within this (the sine of the angle) of the
/// frame's own up keeps the frame's up (about 6e-4 degree: rounding of the same view).
const LOOK_SNAP: f32 = 1e-5;

/// Steady wrap (STEADY_WRAP_PLAN 3.1): a wrapped stamp's body drag frame under the screen lock: the surface point and
/// normal under the ray (a steady stamp: the footprint probe's, `steady_frame`; else the hit's), the frame
/// `Projector::moved_locked` makes there. `None` when the ray hits nothing (no move, as before); `Some(None)` when the
/// surface is seen edge-on there (the stamp stays where the last good frame put it). S4b: a steady stamp stores the
/// frame's ray (to the gizmo's centre) as its lock's view (`Projector::lock_view`): every Preview frame's own, the drag's
/// last one in the Final.
fn locked_move(state: &AppState, xf: &ViewXform, start: &Projector, lock: &Lock, ray: &wte_core::Ray) -> Option<Option<Projector>> {
    let doc = state.doc()?;
    let (position, normal) = if start.steady {
        crate::tools::steady_frame(doc, xf, ray, lock.m)?
    } else {
        let hit = doc.raycast(ray)?;
        (hit.position, hit.normal)
    };
    let (cr, cu, _) = xf.camera.basis();
    let w = cr * lock.s.x + cu * lock.s.y;
    let moved = if lock.from_right { start.moved_locked_right(position, normal, w, ray.dir) } else { start.moved_locked(position, normal, w, ray.dir) };
    Some(moved.map(|mut p| {
        if p.steady {
            p.lock_view = Some(ray.dir);
        }
        p
    }))
}

/// True when `placement` is projected and its depth range is the automatic one (`Document::stamp_depth_is_auto`).
fn depth_is_auto(state: &AppState, placement: &Placement) -> bool {
    match placement {
        Placement::Projected(p) => state.doc().is_some_and(|d| d.stamp_depth_is_auto(p)),
        Placement::Uv(_) => false,
    }
}

/// `placement` with its depth range re-fitted to the surface when `auto` (6.5).
fn refit_depth(state: &AppState, placement: Placement, auto: bool) -> Placement {
    match (placement, state.doc()) {
        (Placement::Projected(p), Some(doc)) if auto => Placement::Projected(doc.fit_stamp_depth(&p)),
        _ => placement,
    }
}

/// Transform: selects stamps and moves, scales and rotates the selected one with its gizmo.
#[derive(Default)]
pub struct TransformTool {
    drag: Option<Drag>,
    /// A curve point drag of a text on a Curve (FEATURE_TEXT 6.5), next to the gizmo drag.
    path_drag: Option<PathDrag>,
    /// The handle under the cursor.
    hot: Option<(ViewId, GizmoHandle)>,
    /// The curve point under the cursor.
    point_hot: Option<(ViewId, u8)>,
    /// An open wheel gesture: input time of its last notch. Its notches are `Commit::Preview` edits of one pending
    /// edit, finished by `end_wheel` once the wheel has been idle for `WHEEL_IDLE` seconds (one history entry per
    /// gesture, and no full-quality bake per notch).
    wheel_last: Option<f64>,
    /// Input time of the current frame (`ToolController::set_clock`).
    now: f64,
    /// Round 6: the selected wrapped stamp and placement whose parameterization `ensure_wrap_param` could not make
    /// (no surface within reach): not tried again every frame. Objects-tabs: with the document's visibility generation
    /// of the try (showing or hiding objects changes what the stamp can wrap onto, so it is tried again).
    wrap_failed: Option<(StampId, Placement, u64)>,
}

/// Seconds without a wheel event after which a wheel gesture is committed.
pub(crate) const WHEEL_IDLE: f64 = 0.3;

/// The selected stamp and its placement; a stale selection counts as none.
fn selected(state: &AppState) -> Option<(StampId, Placement)> {
    let session = state.session.as_ref()?;
    let id = session.selected_stamp?;
    session.doc.stamp(id).map(|s| (id, s.placement))
}

/// True when a locked linked layer protects the stamp (it can be selected, not moved).
fn locked(state: &AppState, id: StampId) -> bool {
    state.doc().is_some_and(|d| d.stamp_locked(id))
}

/// Warns that a locked stamp cannot be moved, scaled or turned, naming the set that holds the lock (the Layers list
/// shows one set at a time, and the lock may sit on the stamp's layer in another set).
fn warn_locked(state: &mut AppState, id: StampId) {
    let text = state.doc().map(|d| crate::panels::layers::stamp_lock_message(d, id)).unwrap_or_default();
    state.toasts.warn(text);
}

/// The gizmo of a placement in this view (a UV placement only in the 2D view that shows its set).
fn shape_for(state: &AppState, xf: &ViewXform, placement: &Placement) -> Option<GizmoShape> {
    if let Placement::Uv(u) = placement
        && state.session.as_ref().is_none_or(|s| s.active_set != u.set)
    {
        return None;
    }
    gizmo::gizmo_shape(placement, xf)
}

/// Selects a stamp: its home-set layer becomes the active layer (the rule of `SelectStamp`, 8.2).
fn select(state: &mut AppState, id: Option<StampId>) {
    let Some(session) = state.session.as_mut() else { return };
    session.selected_stamp = id;
    let Some(id) = id else { return };
    let Some(home) = session.doc.stamp(id).map(|s| s.home_set) else { return };
    if let Some((_, layer)) = session.doc.stamp_layers(id).into_iter().find(|(set, _)| *set == home) {
        session.active_set = home;
        if let Err(e) = session.doc.set_active_layer(home, Some(layer)) {
            state.toasts.warn(error_text(&e));
        }
    }
}

/// +1 when the camera of a 3D view looks at the front of the decal, -1 from behind (rotation sense, 4.1).
fn view_sign(xf: &ViewXform, placement: &Placement) -> f32 {
    match placement {
        Placement::Projected(p) if xf.is_3d => {
            let (_, _, out) = p.axes();
            if out.dot(xf.camera.eye() - p.origin) < 0.0 { -1.0 } else { 1.0 }
        }
        _ => 1.0,
    }
}

/// Wraps an angle difference into (-pi, pi].
fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let w = (a + PI).rem_euclid(TAU) - PI;
    if w <= -PI { w + TAU } else { w }
}

/// The placement scaled by `(sx, sy)` along its own axes (projected decals also scale their depth).
fn scaled(placement: &Placement, sx: f32, sy: f32) -> Placement {
    match *placement {
        Placement::Projected(mut p) => {
            p.half_size = Vec2::new(p.half_size.x * sx, p.half_size.y * sy);
            let s = sx.max(sy);
            p.depth_front *= s;
            p.depth_back *= s;
            Placement::Projected(p)
        }
        Placement::Uv(mut u) => {
            u.size_px = Vec2::new((u.size_px.x * sx).max(1.0), (u.size_px.y * sy).max(1.0));
            Placement::Uv(u)
        }
    }
}

/// The placement turned by `radians` clockwise as seen by the viewer (`sign` from `view_sign`).
fn rotated(placement: &Placement, radians: f32, sign: f32) -> Placement {
    match *placement {
        Placement::Projected(p) => Placement::Projected(p.rotated(radians * sign)),
        Placement::Uv(mut u) => {
            // Kept in (-pi, pi]: the Rotation field of the tool options shows -180..=180 degrees.
            u.rotation = wrap_angle(u.rotation + radians);
            Placement::Uv(u)
        }
    }
}

impl TransformTool {
    /// Start of a frame: clears the hover highlight.
    pub(crate) fn begin_frame(&mut self) {
        self.hot = None;
        self.point_hot = None;
    }

    /// The curve points of the selected text on a Curve in this view, with the frame taken (and cached) from the
    /// document (FEATURE_TEXT 6.5: `stamp_text_frame` in `hover`, `press` and `drag`).
    fn points_now(state: &mut AppState, xf: &ViewXform, id: StampId) -> Option<PathPoints> {
        let doc = state.doc_mut()?;
        let (placement, spec) = text_path::curve_stamp(doc, id)?;
        let frame = doc.stamp_text_frame(id).ok()?;
        // Round 6: a wrapped text's points lie on the surface.
        let points = text_path::path_points_on(doc, id, &placement, &frame, spec.fx.path.as_ref()?, xf)?;
        // A UV text only in the 2D view that shows its set (as the gizmo).
        shape_for(state, xf, &placement)?;
        Some(points)
    }

    /// The curve point under the pointer, unless the rotate knob is there (hit order of FEATURE_TEXT 6.5: the knob,
    /// then the curve points, then the corners, then the body).
    fn point_under(state: &mut AppState, xf: &ViewXform, id: StampId, placement: &Placement, pos: egui::Pos2) -> Option<(u8, egui::Pos2)> {
        if shape_for(state, xf, placement).and_then(|shape| gizmo::hit_test(&shape, pos)) == Some(GizmoHandle::Rotate) {
            return None;
        }
        let points = Self::points_now(state, xf, id)?;
        let i = text_path::hit(&points, pos)?;
        Some((i, points.points[i as usize]))
    }

    /// One frame of a curve point drag: the point under the pointer (clamped to the coordinate range) as a `Preview`.
    /// A refused `Preview` keeps the last accepted point; its reason is shown once per drag.
    fn drag_point(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer) {
        let Some(mut d) = self.path_drag.take() else { return };
        if d.view == xf.view
            && let Some(doc) = state.doc_mut()
            && let Some((placement, spec)) = text_path::curve_stamp(doc, d.id)
            && let Ok(frame) = doc.stamp_text_frame(d.id)
            && let Some(em) = text_path::screen_to_em_on(doc, d.id, &placement, &frame, xf, p.pos + d.grab)
            && let Some(next) = text_path::with_point(&spec, d.point, em)
            && next != spec
        {
            match doc.set_stamp_source(d.id, StampSource::Text(next), Commit::Preview) {
                Ok(()) => d.moved = true,
                Err(e) => {
                    if !d.refused_said {
                        d.refused_said = true;
                        state.status_hint = error_text(&e);
                    }
                }
            }
        }
        self.point_hot = Some((d.view, d.point));
        self.path_drag = Some(d);
    }

    /// Commits a curve point drag that moved: the last accepted point, one history entry.
    fn commit_point(state: &mut AppState, d: &PathDrag) {
        if !d.moved {
            return;
        }
        let Some(doc) = state.doc_mut() else { return };
        let Some(StampSource::Text(spec)) = doc.stamp(d.id).map(|s| s.source.clone()) else { return };
        if let Err(e) = doc.set_stamp_source(d.id, StampSource::Text(spec), Commit::Final) {
            state.toasts.warn(error_text(&e));
        }
    }

    /// The input time of the current frame (seconds).
    pub(crate) fn set_clock(&mut self, now: f64) {
        self.now = now;
    }

    /// Round 6 (R6-2): makes the parameterization of the selected wrapped stamp on the UI thread when the cache holds
    /// none that serves its placement (after opening a project, an undo or a redo the caches come back, the
    /// parameterizations do not), so that its outline, its curve handles and its stats line can be drawn. Not while
    /// its bake is pending (the bake brings one), not during a pending edit (check:B: its throttled Preview bakes bring
    /// one) and not again for a placement that had no surface within reach.
    /// Logged with its time. Returns true when it made one.
    ///
    /// Round 8 (R8-2): while the document's wrapped Previews go to jobs (the asynchronous mode), it makes nothing here:
    /// it asks `stamp_bakes` for a param-only job (`WrapJobs::request_param`) and the stats line says "Wrapping..." until
    /// that lands; a placement for which that job found no surface is not asked for again.
    pub(crate) fn ensure_wrap_param(&mut self, state: &mut AppState) -> bool {
        // check:B (round 9, plan T8: "when Wrap is chosen"): the Stamp or Text tool set to Wrap warms up the mesh graph
        // (and the shared texels) before the first wrapped stamp is placed, so its first Final does not pay the build.
        if matches!(state.tool, crate::state::ToolKind::Stamp | crate::state::ToolKind::Text)
            && state.tools.stamp.mode == SurfaceMode::Wrap
            && state.session.is_some()
        {
            state.wrap_jobs.request_warmup(true);
        }
        let Some((id, placement)) = selected(state) else { return false };
        let Placement::Projected(p) = placement else { return false };
        // Round 9 (package B, T8 / T9): a selected 3D stamp has the mesh's shared texels found, a wrapped one also the
        // mesh graph built, off the UI thread.
        state.wrap_jobs.request_warmup(p.mode == SurfaceMode::Wrap);
        let visibility = state.doc().map_or(0, |d| d.visibility_generation());
        if p.mode != SurfaceMode::Wrap
            || self.wrap_failed == Some((id, placement, visibility))
            || state.wrap_jobs.param_failed == Some((id, placement, visibility))
        {
            return false;
        }
        let Some(doc) = state.doc_mut() else { return false };
        // Check:B: not during a pending edit either (a drag, a wheel gesture, typing): its throttled Preview bakes
        // (`view::bake_stale_previews`) bring the parameterization; making it here in every frame of a drag would put
        // the parameterization of each new placement on the UI thread past the throttle.
        if doc.stamp_wrap_stats(id).is_some() || doc.stamp_is_unbaked(id) || doc.has_pending_edit() {
            return false;
        }
        if doc.defers_wrap_previews() {
            state.wrap_jobs.request_param(id);
            return false;
        }
        let start = std::time::Instant::now();
        let stats = doc.ensure_wrap_param(id);
        state.wrap_jobs.counters.ui_params += 1;
        let ms = start.elapsed().as_secs_f64() * 1e3;
        match stats {
            Some(s) => {
                self.wrap_failed = None;
                log::info!("wrap: selected stamp {} got its parameterization in {ms:.1} ms ({} tris, covered {:.3})", id.0, s.tris, s.covered);
                true
            }
            None => {
                self.wrap_failed = Some((id, placement, visibility));
                log::info!("wrap: selected stamp {} has no surface to wrap onto ({ms:.1} ms)", id.0);
                false
            }
        }
    }

    /// Commits an open wheel gesture once the wheel has been idle for `WHEEL_IDLE` seconds at `now` (or at once with
    /// `force`). Returns the seconds still to wait while the gesture stays open.
    pub(crate) fn end_wheel(&mut self, state: &mut AppState, now: f64, force: bool) -> Option<f64> {
        let last = self.wheel_last?;
        let still_open = state.doc().is_some_and(|d| d.has_pending_edit());
        let wait = last + WHEEL_IDLE - now;
        if still_open && !force && wait > 0.0 {
            return Some(wait);
        }
        self.wheel_last = None;
        if still_open && let Some(doc) = state.doc_mut() {
            doc.flush_pending_edit();
        }
        None
    }

    /// Starts a drag of `handle` on the stamp `id`.
    #[expect(clippy::too_many_arguments, reason = "the drag's whole starting state")]
    fn start(
        &mut self,
        state: &AppState,
        xf: &ViewXform,
        p: &ViewPointer,
        id: StampId,
        placement: Placement,
        shape: GizmoShape,
        handle: GizmoHandle,
    ) {
        let angle = (p.pos - shape.center).angle();
        let lock = if handle == GizmoHandle::Body { lock_of(state, xf, id, &placement, shape.center) } else { None };
        self.drag = Some(Drag {
            lock,
            auto_depth: depth_is_auto(state, &placement),
            id,
            handle,
            view: xf.view,
            start: placement,
            shape,
            press: p.pos,
            grab: shape.center - p.pos,
            current: placement,
            moved: false,
            angle_last: angle,
            angle_total: 0.0,
            view_sign: view_sign(xf, &placement),
        });
        self.hot = Some((xf.view, handle));
    }

    /// The placement for the cursor at `pos` during drag `d`.
    fn dragged(d: &mut Drag, state: &AppState, xf: &ViewXform, p: &ViewPointer) -> Option<Placement> {
        let doc = state.doc()?;
        match d.handle {
            GizmoHandle::Body => match d.start {
                // Steady wrap (STEADY_WRAP_PLAN 3.1): a wrapped stamp keeps its angle as seen on the screen. The press
                // position itself is the start placement (a click without motion changes nothing).
                Placement::Projected(start) if start.mode == SurfaceMode::Wrap && d.lock.is_some() => {
                    if p.pos == d.press {
                        return Some(d.start);
                    }
                    let lock = d.lock?;
                    let ray = xf.camera.ray(p.pos + d.grab, xf.rect, xf.scene_radius);
                    match locked_move(state, xf, &start, &lock, &ray)? {
                        Some(moved) => Some(Placement::Projected(moved)),
                        None => Some(d.current),
                    }
                }
                Placement::Projected(start) => {
                    let ray = xf.camera.ray(p.pos + d.grab, xf.rect, xf.scene_radius);
                    let hit = doc.raycast(&ray)?;
                    let mut moved = start.moved_to(hit.position, hit.normal);
                    // Round 6: a wrapped decal lies on the surface; the back-face setting is a Project setting.
                    if !hit.front_face && moved.mode == SurfaceMode::Project {
                        moved.backface_cull = false;
                    }
                    Some(Placement::Projected(moved))
                }
                Placement::Uv(mut u) => {
                    u.center_px += xf.screen_to_px(p.pos) - xf.screen_to_px(d.press);
                    Some(Placement::Uv(u))
                }
            },
            GizmoHandle::Corner(_) => {
                let v0 = d.press - d.shape.center;
                let v1 = p.pos - d.shape.center;
                let uniform = if v0.length() < MIN_LEVER { 1.0 } else { v1.length() / v0.length() };
                let (sx, sy) = if p.mods.shift {
                    let axis_x = (d.shape.corners[1] - d.shape.corners[0]).normalized();
                    let axis_y = (d.shape.corners[0] - d.shape.corners[3]).normalized();
                    let along = |axis: egui::Vec2| {
                        let a0 = v0.dot(axis).abs();
                        if a0 < MIN_LEVER || !axis.is_finite() { 1.0 } else { v1.dot(axis).abs() / a0 }
                    };
                    (along(axis_x), along(axis_y))
                } else {
                    (uniform, uniform)
                };
                Some(scaled(&d.start, sx.clamp(MIN_RATIO, MAX_RATIO), sy.clamp(MIN_RATIO, MAX_RATIO)))
            }
            GizmoHandle::Rotate => {
                let v = p.pos - d.shape.center;
                if v.length() < MIN_LEVER {
                    return Some(d.current);
                }
                let angle = v.angle();
                d.angle_total += wrap_angle(angle - d.angle_last);
                d.angle_last = angle;
                Some(rotated(&d.start, d.angle_total, d.view_sign))
            }
        }
    }
}

impl Tool for TransformTool {
    fn hover(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer) {
        self.point_hot = selected(state)
            .and_then(|(id, placement)| Self::point_under(state, xf, id, &placement, p.pos))
            .map(|(i, _)| (xf.view, i));
        self.hot = if self.point_hot.is_some() {
            None
        } else {
            selected(state)
                .and_then(|(_, placement)| shape_for(state, xf, &placement))
                .and_then(|shape| gizmo::hit_test(&shape, p.pos))
                .map(|h| (xf.view, h))
        };
    }

    fn press(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer) -> bool {
        self.drag = None;
        self.path_drag = None;
        // A wheel gesture still open is its own history entry.
        self.end_wheel(state, self.now, true);
        // A curve point of the selected text (after the knob, before the corners and the body).
        if let Some((id, placement)) = selected(state)
            && let Some((point, at)) = Self::point_under(state, xf, id, &placement, p.pos)
        {
            if locked(state, id) {
                warn_locked(state, id);
                return false;
            }
            self.path_drag =
                Some(PathDrag { id, view: xf.view, point, grab: at - p.pos, moved: false, refused_said: false });
            self.point_hot = Some((xf.view, point));
            return true;
        }
        // A handle of the selected stamp's gizmo.
        if let Some((id, placement)) = selected(state)
            && let Some(shape) = shape_for(state, xf, &placement)
            && let Some(handle) = gizmo::hit_test(&shape, p.pos)
        {
            if locked(state, id) {
                warn_locked(state, id);
                return false;
            }
            self.start(state, xf, p, id, placement, shape, handle);
            return true;
        }
        // Otherwise pick the stamp under the cursor (a body drag starts right away), or deselect.
        let picked = match (p.surface, state.doc()) {
            (Surface::Model(hit), Some(doc)) => hit.texture_set.zip(hit.uv).and_then(|(set, uv)| doc.stamp_at(set, uv)),
            (Surface::Uv { set, uv, .. }, Some(doc)) => doc.stamp_at(set, uv),
            _ => None,
        };
        select(state, picked);
        // The "drag the handles" hint of a placed stamp is stale once the selection is gone.
        if picked.is_none() {
            state.status_hint.clear();
        }
        if let Some((id, placement)) = selected(state)
            && !locked(state, id)
            && let Some(shape) = shape_for(state, xf, &placement)
        {
            self.start(state, xf, p, id, placement, shape, GizmoHandle::Body);
            return true;
        }
        false
    }

    fn drag(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer) {
        if self.path_drag.is_some() {
            self.drag_point(state, xf, p);
            return;
        }
        let Some(mut d) = self.drag else { return };
        if d.view != xf.view {
            return;
        }
        // Steady wrap S6 (scenario `wrap_steady`): the ray this body-drag frame is made along, for the self-test.
        if d.handle == GizmoHandle::Body && xf.is_3d {
            state.tool_probe.body_drag_ray = Some(xf.camera.ray(p.pos + d.grab, xf.rect, xf.scene_radius));
        }
        // A placement the drag did not change (a click without motion) is not re-fitted either: no edit.
        let start = d.start;
        if let Some(next) =
            Self::dragged(&mut d, state, xf, p).map(|next| if next == start { next } else { refit_depth(state, next, d.auto_depth) })
            && next != d.current
        {
            let Some(doc) = state.doc_mut() else { return };
            match doc.set_stamp_placement(d.id, next, Commit::Preview) {
                Ok(()) => {
                    d.current = next;
                    d.moved = true;
                }
                Err(e) => state.toasts.warn(error_text(&e)),
            }
        }
        self.hot = Some((d.view, d.handle));
        self.drag = Some(d);
    }

    fn release(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer) {
        if self.path_drag.as_ref().is_some_and(|d| d.view == xf.view) {
            self.drag_point(state, xf, p);
        }
        if let Some(d) = self.path_drag.take() {
            Self::commit_point(state, &d);
            return;
        }
        if self.drag.is_some_and(|d| d.view == xf.view) {
            self.drag(state, xf, p);
        }
        let Some(d) = self.drag.take() else { return };
        if !d.moved {
            return;
        }
        let Some(doc) = state.doc_mut() else { return };
        if let Err(e) = doc.set_stamp_placement(d.id, d.current, Commit::Final) {
            state.toasts.warn(error_text(&e));
        }
    }

    fn scroll(&mut self, state: &mut AppState, xf: &ViewXform, p: &ViewPointer, notches: f32) -> bool {
        let Some((id, placement)) = selected(state) else { return false };
        let scale = p.mods.ctrl || p.mods.command;
        if !scale && !p.mods.shift {
            return false;
        }
        if locked(state, id) {
            warn_locked(state, id);
            return true;
        }
        // One wheel gesture = one pending Preview edit (8.6): every event (whole notches and a touchpad's fractions
        // alike) is applied at once and only Preview-baked; `end_wheel` commits the gesture with one Final bake and
        // one history entry after the wheel has been idle for a moment.
        let sign = view_sign(xf, &placement);
        let next = if scale {
            scaled(&placement, SCALE_STEP.powf(notches), SCALE_STEP.powf(notches))
        } else {
            rotated(&placement, ROTATE_STEP * notches, sign)
        };
        let next = refit_depth(state, next, depth_is_auto(state, &placement));
        let Some(doc) = state.doc_mut() else { return true };
        match doc.set_stamp_placement(id, next, Commit::Preview) {
            Ok(()) => self.wheel_last = Some(self.now),
            Err(e) => state.toasts.warn(error_text(&e)),
        }
        true
    }

    fn finish(&mut self, state: &mut AppState) {
        // As `release`, at the point or placement reached so far.
        if let Some(d) = self.path_drag.take() {
            Self::commit_point(state, &d);
            return;
        }
        let Some(d) = self.drag.take() else { return };
        if !d.moved {
            return;
        }
        let Some(doc) = state.doc_mut() else { return };
        if let Err(e) = doc.set_stamp_placement(d.id, d.current, Commit::Final) {
            state.toasts.warn(error_text(&e));
        }
    }

    fn cancel(&mut self, state: &mut AppState) {
        // Esc during a curve point drag restores the curve (no history entry).
        if let Some(d) = self.path_drag.take()
            && d.moved
            && let Some(doc) = state.doc_mut()
        {
            doc.cancel_pending_edit();
        }
        if let Some(d) = self.drag.take()
            && d.moved
            && let Some(doc) = state.doc_mut()
        {
            doc.cancel_pending_edit();
        }
    }

    fn overlay(&self, state: &AppState, xf: &ViewXform, painter: &egui::Painter) {
        let Some((id, placement)) = selected(state) else { return };
        let Some(shape) = shape_for(state, xf, &placement) else { return };
        let hot = self.hot.filter(|(v, _)| *v == xf.view).map(|(_, h)| h);
        // Round 6: a wrapped decal's edge is its outline on the surface; the gizmo draws its flat frame faintly.
        if shape.wrapped
            && let Some(doc) = state.doc()
        {
            crate::view::draw_polylines(painter, &gizmo::wrapped_outline(doc, id, xf), egui::Color32::WHITE, 1.5);
        }
        gizmo::draw(painter, &shape, hot);
        // The curve of a text on a Curve, from the cached frame (`hover` / `press` / `drag` fill it).
        let point_hot = self.point_hot.filter(|(v, _)| *v == xf.view).map(|(_, i)| i);
        if let Some(doc) = state.doc()
            && let Some((placement, spec)) = text_path::curve_stamp(doc, id)
            && let Some(frame) = doc.cached_text_frame(id)
            && let Some(path) = spec.fx.path.as_ref()
            && let Some(points) = text_path::path_points_on(doc, id, &placement, &frame, path, xf)
        {
            text_path::draw(painter, &points, point_hot);
        }
        if point_hot.is_some() {
            painter.ctx().set_cursor_icon(egui::CursorIcon::Move);
            return;
        }
        let icon = match hot {
            Some(GizmoHandle::Body) => egui::CursorIcon::Move,
            Some(GizmoHandle::Corner(0 | 2)) => egui::CursorIcon::ResizeNwSe,
            Some(GizmoHandle::Corner(_)) => egui::CursorIcon::ResizeNeSw,
            Some(GizmoHandle::Rotate) => egui::CursorIcon::Alias,
            None => return,
        };
        painter.ctx().set_cursor_icon(icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ToolKind;
    use crate::tools::ToolController;
    use crate::tools::test_support::*;
    use glam::Vec3;
    use std::sync::Arc;
    use wte_core::{Projector, SampleKind, StampSource, TextureSetId, UvPlacement, encode_png, samples};

    /// Sphere with an image stamp projected at the front, selected, Transform tool.
    fn stamped() -> (AppState, StampId) {
        let mut state = state_with(SampleKind::Sphere);
        let img = samples::sample_stamp_image(64);
        let png = encode_png(img.width, img.height, &img.data, wte_core::PngLevel::Fast).unwrap();
        let doc = state.doc_mut().unwrap();
        let blob = doc.add_image_blob("ring.png", Arc::from(png)).unwrap();
        let xf = xf_3d(&mut state);
        let doc = state.doc_mut().unwrap();
        let Surface::Model(hit) = xf.surface_at(doc, TextureSetId(0), xf.rect.center()) else { panic!() };
        let d = doc.mesh.bounds.diagonal();
        let p = Projector::from_surface(hit.position, hit.normal, Vec3::Y, Vec2::splat(d * 0.08), d * 0.08);
        let id = doc.add_stamp("ring", StampSource::Image { blob }, Placement::Projected(p), TextureSetId(0)).unwrap();
        state.session.as_mut().unwrap().selected_stamp = Some(id);
        state.tool = ToolKind::Transform;
        (state, id)
    }

    fn placement(state: &AppState, id: StampId) -> Placement {
        state.doc().unwrap().stamp(id).unwrap().placement
    }

    fn drag(tools: &mut ToolController, state: &mut AppState, xf: &ViewXform, from: egui::Pos2, to: egui::Pos2, mods: egui::Modifiers) {
        let p = pointer(state, xf, from, mods);
        tools.press(state, xf, &p, egui::PointerButton::Primary);
        assert!(tools.is_busy(), "press at {from:?} did not grab");
        for k in 1..=4 {
            let pos = from + (to - from) * (k as f32 / 4.0);
            let p = pointer(state, xf, pos, mods);
            tools.drag(state, xf, &p);
        }
        let p = pointer(state, xf, to, mods);
        tools.release(state, xf, &p);
    }

    #[test]
    fn body_corner_and_knob_drags_make_one_entry_each() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let undo0 = state.doc().unwrap().history.undo_len();

        // Body: the decal follows the cursor across the surface.
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        drag(&mut tools, &mut state, &xf, shape.center, shape.center + egui::vec2(60.0, 20.0), egui::Modifiers::NONE);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 1);
        assert!(!state.doc().unwrap().has_pending_edit());
        let shape2 = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        assert!((shape2.center - (shape.center + egui::vec2(60.0, 20.0))).length() < 3.0, "{:?}", shape2.center);

        // Corner: scale up.
        let Placement::Projected(before) = placement(&state, id) else { panic!() };
        let c = shape2.corners[2];
        drag(&mut tools, &mut state, &xf, c, shape2.center + (c - shape2.center) * 1.5, egui::Modifiers::NONE);
        let Placement::Projected(after) = placement(&state, id) else { panic!() };
        assert!((after.half_size.x / before.half_size.x - 1.5).abs() < 0.05);
        assert!((after.half_size.y / before.half_size.y - 1.5).abs() < 0.05);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 2);

        // Shift+corner: only along x when dragging horizontally.
        let shape3 = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        let c = shape3.corners[1];
        let dx = (shape3.corners[1] - shape3.corners[0]).normalized() * (c - shape3.center).x * 0.5;
        drag(&mut tools, &mut state, &xf, c, c + dx, egui::Modifiers::SHIFT);
        let Placement::Projected(after2) = placement(&state, id) else { panic!() };
        assert!(after2.half_size.x > after.half_size.x * 1.2);
        assert!((after2.half_size.y / after.half_size.y - 1.0).abs() < 0.05);

        // Knob: a quarter turn clockwise on screen turns the decal's up axis to the screen right.
        let shape4 = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        let knob = shape4.rotate_knob;
        let r = (knob - shape4.center).length();
        let p = pointer(&state, &xf, knob, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        for k in 1..=8 {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_2 * (k as f32 / 8.0);
            let pos = shape4.center + egui::vec2(a.cos(), a.sin()) * r;
            let p = pointer(&state, &xf, pos, egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
        }
        let p = pointer(&state, &xf, shape4.center + egui::vec2(r, 0.0), egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
        let Placement::Projected(turned) = placement(&state, id) else { panic!() };
        let (_, up, _) = turned.axes();
        let (cam_right, _, _) = xf.camera.basis();
        assert!(up.dot(cam_right) > 0.9, "up {up:?}");
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 4);
    }

    /// Round 6 (R6-2, ROUND6_PLAN 5.3): a body drag of a wrapped stamp is Previews and one Final (one history
    /// entry), the mode and the Wrap options survive, the gizmo has no projection box; after an undo the controller
    /// makes the parameterization of the selected stamp again, once.
    #[test]
    fn a_wrapped_stamp_drags_like_a_projected_one_and_keeps_its_mode() {
        use wte_core::{SurfaceMode, WrapOptions};
        let (mut state, id) = stamped();
        let opts = WrapOptions { jump_gaps: false, overlap: true };
        let Placement::Projected(start) = placement(&state, id) else { panic!() };
        let wrapped = Placement::Projected(Projector { mode: SurfaceMode::Wrap, wrap: opts, ..start });
        state.doc_mut().unwrap().set_stamp_placement(id, wrapped, Commit::Final).unwrap();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        // As the app runs it (io_flows::install_document): Preview bakes deferred to the views' throttle.
        state.doc_mut().unwrap().set_defer_preview_bakes(true);
        let undo0 = state.doc().unwrap().history.undo_len();
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        assert!(shape.wrapped && shape.depth_box.is_none());
        let target = shape.center + egui::vec2(60.0, 20.0);
        let p0 = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p0, egui::PointerButton::Primary);
        for k in 1..=4 {
            let p = pointer(&state, &xf, shape.center + (target - shape.center) * (k as f32 / 4.0), egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
            assert!(state.doc().unwrap().has_pending_edit(), "frame {k} of the drag is a Preview");
            // Check:B: with the app's deferred Preview bakes the moved placement has no parameterization until its
            // throttled Preview bake runs; none is made on the side in a drag frame.
            assert!(!tools.ensure_wrap_param(&mut state), "frame {k}: no parameterization outside the Preview bakes");
        }
        assert!(state.doc().unwrap().stamp_wrap_stats(id).is_none(), "the moved placement's Preview waits");
        state.doc_mut().unwrap().bake_stale_previews();
        assert!(state.doc().unwrap().stamp_wrap_stats(id).is_some(), "the Preview bake brings the parameterization");
        let p = pointer(&state, &xf, target, egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
        let doc = state.doc().unwrap();
        assert_eq!(doc.history.undo_len(), undo0 + 1);
        assert!(!doc.has_pending_edit());
        let Placement::Projected(moved) = placement(&state, id) else { panic!() };
        assert_eq!((moved.mode, moved.wrap), (SurfaceMode::Wrap, opts));
        assert_ne!(moved.origin, start.origin);
        let shape2 = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        assert!((shape2.center - target).length() < 3.0, "{:?}", shape2.center);
        assert!(doc.stamp_wrap_stats(id).is_some(), "the Final bake cached the parameterization");
        assert!(doc.stamp_ink_area(id) > 0.0);
        // Nothing to make while the cache serves the placement.
        assert!(!tools.ensure_wrap_param(&mut state));

        state.doc_mut().unwrap().undo().expect("the drag");
        assert!(state.doc().unwrap().stamp_wrap_stats(id).is_none(), "undo restores the caches, not the parameterization");
        assert!(tools.ensure_wrap_param(&mut state));
        assert!(state.doc().unwrap().stamp_wrap_stats(id).is_some());
        assert!(!tools.ensure_wrap_param(&mut state));
    }

    #[test]
    fn moving_refits_an_automatic_depth_and_keeps_a_typed_one() {
        // The fixture's depth is the placement default of earlier versions, which counts as automatic.
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        drag(&mut tools, &mut state, &xf, shape.center, shape.center + egui::vec2(70.0, 40.0), egui::Modifiers::NONE);
        let Placement::Projected(moved) = placement(&state, id) else { panic!() };
        let doc = state.doc().unwrap();
        let fitted = doc.fit_stamp_depth(&moved);
        assert_eq!((moved.depth_front, moved.depth_back), (fitted.depth_front, fitted.depth_back));
        assert!(doc.stamp_depth_is_auto(&moved));

        // Corner scaling of an automatic depth: fitted to the larger footprint.
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        let c = shape.corners[2];
        drag(&mut tools, &mut state, &xf, c, shape.center + (c - shape.center) * 1.6, egui::Modifiers::NONE);
        let Placement::Projected(scaled_up) = placement(&state, id) else { panic!() };
        let doc = state.doc().unwrap();
        assert!(doc.stamp_depth_is_auto(&scaled_up));
        assert!(scaled_up.depth_back > moved.depth_back, "{} -> {}", moved.depth_back, scaled_up.depth_back);

        // A depth typed in by hand is kept by a move.
        let mut typed = scaled_up;
        typed.depth_back = scaled_up.depth_back * 3.0;
        typed.depth_front = scaled_up.depth_front * 0.5;
        state.doc_mut().unwrap().set_stamp_placement(id, Placement::Projected(typed), Commit::Final).unwrap();
        assert!(!state.doc().unwrap().stamp_depth_is_auto(&typed));
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        drag(&mut tools, &mut state, &xf, shape.center, shape.center + egui::vec2(-50.0, 0.0), egui::Modifiers::NONE);
        let Placement::Projected(after) = placement(&state, id) else { panic!() };
        assert_ne!(after.origin, typed.origin);
        assert_eq!((after.depth_front, after.depth_back), (typed.depth_front, typed.depth_back));
    }

    #[test]
    fn cancel_restores_and_a_click_without_motion_adds_nothing() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let undo0 = state.doc().unwrap().history.undo_len();
        let start = placement(&state, id);
        let shape = gizmo::gizmo_shape(&start, &xf).unwrap();
        // Click on the body without moving.
        let p = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        tools.release(&mut state, &xf, &p);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0);
        // Drag, then cancel (Esc).
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        let p2 = pointer(&state, &xf, shape.center + egui::vec2(50.0, 0.0), egui::Modifiers::NONE);
        tools.drag(&mut state, &xf, &p2);
        assert_ne!(placement(&state, id), start);
        tools.cancel(&mut state);
        assert_eq!(placement(&state, id), start);
        assert!(!state.doc().unwrap().has_pending_edit());
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0);
    }

    #[test]
    fn finish_commits_a_held_drag_and_a_locked_stamp_does_not_move() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let undo0 = state.doc().unwrap().history.undo_len();
        let start = placement(&state, id);
        let shape = gizmo::gizmo_shape(&start, &xf).unwrap();
        let p = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        let p2 = pointer(&state, &xf, shape.center + egui::vec2(40.0, 0.0), egui::Modifiers::NONE);
        tools.drag(&mut state, &xf, &p2);
        let dragged = placement(&state, id);
        assert_ne!(dragged, start);
        tools.finish(&mut state);
        assert!(!tools.is_busy() && !state.doc().unwrap().has_pending_edit());
        assert_eq!(placement(&state, id), dragged, "the held drag is kept");
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 1);

        // Locked: the handles and the wheel only warn.
        let layer = state.doc().unwrap().stamp_layers(id)[0].1;
        state.doc_mut().unwrap().set_layer_locked(layer, true).unwrap();
        let undo1 = state.doc().unwrap().history.undo_len();
        let shape = gizmo::gizmo_shape(&dragged, &xf).unwrap();
        let p = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(!tools.is_busy(), "no drag starts on a locked stamp");
        let p = pointer(&state, &xf, shape.center, egui::Modifiers::CTRL);
        assert!(tools.scroll(&mut state, &xf, &p, 1.0), "the wheel is consumed (no camera zoom)");
        assert_eq!(placement(&state, id), dragged);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo1);
        assert!(state.toasts.visible_texts().contains(&"The stamp's layer is locked: unlock it in the Layers list first"));
        // Clicking it still selects it.
        state.session.as_mut().unwrap().selected_stamp = None;
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(!tools.is_busy());
        assert_eq!(state.session.as_ref().unwrap().selected_stamp, Some(id));
    }

    #[test]
    fn uv_rotation_stays_within_half_a_turn() {
        let u = UvPlacement {
            set: TextureSetId(0),
            center_px: Vec2::ZERO,
            size_px: Vec2::ONE,
            rotation: 175f32.to_radians(),
            flip_x: false,
            flip_y: false,
            clip_to_islands: false,
        };
        let Placement::Uv(r) = rotated(&Placement::Uv(u), 15f32.to_radians(), 1.0) else { panic!() };
        assert!((r.rotation.to_degrees() + 170.0).abs() < 1e-3, "{}", r.rotation.to_degrees());
        let Placement::Uv(r) = rotated(&Placement::Uv(u), -400f32.to_radians(), 1.0) else { panic!() };
        assert!(r.rotation.abs() <= std::f32::consts::PI);
    }

    #[test]
    fn clicking_elsewhere_deselects_and_clicking_a_stamp_selects_it() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let p = pointer(&state, &xf, at(&xf, 0.5, 0.15), egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(!tools.is_busy());
        assert_eq!(state.session.as_ref().unwrap().selected_stamp, None);
        let p = pointer(&state, &xf, xf.rect.center(), egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        tools.release(&mut state, &xf, &p);
        assert_eq!(state.session.as_ref().unwrap().selected_stamp, Some(id));
        let set = &state.doc().unwrap().sets[0];
        assert_eq!(set.active, state.doc().unwrap().stamp_layers(id).first().map(|(_, l)| *l));
    }

    /// Finding SP-1: a wheel gesture is one pending Preview edit (no full-quality bake per notch), committed as one
    /// history entry once the wheel has been idle for `WHEEL_IDLE` seconds.
    #[test]
    fn a_wheel_gesture_scales_and_rotates_as_one_entry() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let undo0 = state.doc().unwrap().history.undo_len();
        let Placement::Projected(before) = placement(&state, id) else { panic!() };
        tools.set_clock(10.0);
        let p = pointer(&state, &xf, xf.rect.center(), egui::Modifiers::CTRL);
        assert!(tools.scroll(&mut state, &xf, &p, 2.0));
        tools.set_clock(10.1);
        assert!(tools.scroll(&mut state, &xf, &p, 0.5), "a touchpad fraction");
        let Placement::Projected(after) = placement(&state, id) else { panic!() };
        assert!((after.half_size.x / before.half_size.x - 1.1f32.powf(2.5)).abs() < 1e-3);
        assert!(state.doc().unwrap().has_pending_edit(), "the gesture is still open");
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0);
        // Not idle long enough yet: still open, look again later.
        let wait = tools.end_frame(&mut state, 10.2).expect("still open");
        assert!(wait > 0.0 && wait <= WHEEL_IDLE);
        // Idle: one entry for the whole gesture, baked at full quality.
        assert_eq!(tools.end_frame(&mut state, 10.1 + WHEEL_IDLE + 0.01), None);
        assert!(!state.doc().unwrap().has_pending_edit());
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 1);
        // A rotation gesture is the next entry; a press on the gizmo commits an open gesture at once.
        let p = pointer(&state, &xf, xf.rect.center(), egui::Modifiers::SHIFT);
        assert!(tools.scroll(&mut state, &xf, &p, 1.0));
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        let press = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &press, egui::PointerButton::Primary);
        tools.release(&mut state, &xf, &press);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 2);
        assert!(!state.doc().unwrap().has_pending_edit());
        // Undo brings back the size before the first gesture.
        state.doc_mut().unwrap().undo();
        state.doc_mut().unwrap().undo();
        assert_eq!(placement(&state, id), Placement::Projected(before));
        // Without a selection the wheel is not consumed (the camera zooms).
        state.session.as_mut().unwrap().selected_stamp = None;
        assert!(!tools.scroll(&mut state, &xf, &p, 1.0));
    }

    #[test]
    fn uv_stamp_is_edited_in_the_2d_view() {
        let mut state = state_with(SampleKind::Sphere);
        state.tool = ToolKind::Transform;
        let img = samples::sample_stamp_image(32);
        let png = encode_png(img.width, img.height, &img.data, wte_core::PngLevel::Fast).unwrap();
        let doc = state.doc_mut().unwrap();
        let blob = doc.add_image_blob("ring.png", Arc::from(png)).unwrap();
        let [w, h] = [doc.sets[0].width as f32, doc.sets[0].height as f32];
        let u = UvPlacement {
            set: TextureSetId(0),
            center_px: Vec2::new(w * 0.5, h * 0.5),
            size_px: Vec2::splat(w * 0.1),
            rotation: 0.0,
            flip_x: false,
            flip_y: false,
            clip_to_islands: false,
        };
        let id = doc.add_stamp("uv", StampSource::Image { blob }, Placement::Uv(u), TextureSetId(0)).unwrap();
        state.session.as_mut().unwrap().selected_stamp = Some(id);
        let xf3 = xf_3d(&mut state);
        let xf = xf_2d(&mut state);
        assert!(shape_for(&state, &xf3, &placement(&state, id)).is_none());
        let shape = shape_for(&state, &xf, &placement(&state, id)).unwrap();
        let mut tools = ToolController::new();
        drag(&mut tools, &mut state, &xf, shape.center, shape.center + egui::vec2(30.0, -10.0), egui::Modifiers::NONE);
        let Placement::Uv(moved) = placement(&state, id) else { panic!() };
        let expected = u.center_px + Vec2::new(30.0, -10.0) / xf.uv.zoom;
        assert!((moved.center_px - expected).length() < 0.01, "{:?} vs {expected:?}", moved.center_px);
        // Knob: clockwise quarter turn = +90 degrees.
        let shape = shape_for(&state, &xf, &placement(&state, id)).unwrap();
        let r = (shape.rotate_knob - shape.center).length();
        drag(&mut tools, &mut state, &xf, shape.rotate_knob, shape.center + egui::vec2(r, 0.0), egui::Modifiers::NONE);
        let Placement::Uv(turned) = placement(&state, id) else { panic!() };
        // The straight drag from the knob to the right passes the quarter turn in 4 steps.
        assert!((turned.rotation - std::f32::consts::FRAC_PI_2).abs() < 0.05, "{}", turned.rotation);
    }

    // ----- Steady wrap (STEADY_WRAP_PLAN 5 S1): the screen-locked body drag of a wrapped stamp -----

    /// The frame's up direction on the screen (degrees clockwise from screen up) seen along the view ray direction
    /// `v` (perspective: the image-plane motion of a point moved along the up direction).
    fn screen_up_deg(xf: &ViewXform, p: &Projector, v: Vec3) -> f32 {
        let (cr, cu, f) = xf.camera.basis();
        let (_, up, _) = p.axes();
        let img = up - v * (up.dot(f) / v.dot(f));
        img.dot(cr).atan2(img.dot(cu)).to_degrees()
    }

    /// `screen_up_deg` at the frame's origin (seen along the ray from the eye to it).
    fn screen_up_at_origin(xf: &ViewXform, p: &Projector) -> f32 {
        let v = if xf.camera.ortho { xf.camera.basis().2 } else { (p.origin - xf.camera.eye()).normalize() };
        screen_up_deg(xf, p, v)
    }

    /// Degrees between two screen angles.
    fn deg_apart(a: f32, b: f32) -> f32 {
        ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
    }

    /// `doc` open in the 3D view with the camera turned to `yaw`, `pitch` (radians); an arrow picture wrapped at the
    /// surface under the screen point `at` (fractions of the view) with half size `half`, turned by `turn_deg`,
    /// `steady` or not; selected, the Transform tool; Preview bakes deferred as in the app.
    fn wrapped_on(doc: wte_core::Document, yaw: f32, pitch: f32, at_frac: (f32, f32), half: f32, turn_deg: f32, steady: bool) -> (AppState, StampId, ViewXform) {
        let mut state = state_with_doc(doc);
        let session = state.session.as_mut().unwrap();
        session.camera.yaw = yaw;
        session.camera.pitch = pitch;
        session.camera.frame(session.doc.mesh.bounds);
        let xf = xf_3d(&mut state);
        let img = samples::arrow_picture(64);
        let png = encode_png(img.width, img.height, &img.data, wte_core::PngLevel::Fast).unwrap();
        let doc = state.doc_mut().unwrap();
        let blob = doc.add_image_blob("arrow.png", Arc::from(png)).unwrap();
        let Surface::Model(hit) = xf.surface_at(doc, TextureSetId(0), at(&xf, at_frac.0, at_frac.1)) else { panic!("the start point misses") };
        let (_, up, _) = xf.camera.basis();
        let mut p = Projector::from_surface(hit.position, hit.normal, up, Vec2::splat(half), half).rotated(turn_deg.to_radians());
        p.mode = SurfaceMode::Wrap;
        p.steady = steady;
        let id = doc.add_stamp("arrow", StampSource::Image { blob }, Placement::Projected(p), TextureSetId(0)).unwrap();
        doc.set_defer_preview_bakes(true);
        state.session.as_mut().unwrap().selected_stamp = Some(id);
        state.tool = ToolKind::Transform;
        (state, id, xf)
    }

    /// What one locked drag did: the frame's screen angle per frame against the start's (seen along the cursor's ray,
    /// as the lock keeps it, and at the frame's origin), the old rule's on the same rays, the gizmo's distance from the
    /// cursor where the probe kept the centre, and the undo entries it made.
    struct LockedRun {
        frame_max: f32,
        at_origin_max: f32,
        made: usize,
        old_max: f32,
        gizmo_max: f32,
        entries: usize,
        frames: usize,
    }

    /// Presses on the stamp's gizmo centre and drags it through `path(k / n)` (screen offsets from the press) for
    /// `n` frames, then releases at the end; checks every frame against the start's screen angle.
    fn locked_run(state: &mut AppState, id: StampId, xf: &ViewXform, n: usize, path: &dyn Fn(f32) -> egui::Vec2) -> LockedRun {
        let mut tools = ToolController::new();
        let undo0 = state.doc().unwrap().history.undo_len();
        let Placement::Projected(start) = placement(state, id) else { panic!("projected") };
        let a0 = screen_up_at_origin(xf, &start);
        let shape = gizmo::gizmo_shape(&placement(state, id), xf).unwrap();
        let press = pointer(state, xf, shape.center, egui::Modifiers::NONE);
        tools.press(state, xf, &press, egui::PointerButton::Primary);
        assert!(tools.is_busy(), "the press grabs the stamp");
        let mut run = LockedRun { frame_max: 0.0, at_origin_max: 0.0, made: 0, old_max: 0.0, gizmo_max: 0.0, entries: 0, frames: 0 };
        let m = start.half_size.x.abs().min(start.half_size.y.abs());
        let mut last = start;
        for k in 1..=n {
            let pos = shape.center + path(k as f32 / n as f32);
            let p = pointer(state, xf, pos, egui::Modifiers::NONE);
            tools.drag(state, xf, &p);
            assert!(!tools.ensure_wrap_param(state), "frame {k}: no parameterization is made inside a frame");
            let Placement::Projected(now) = placement(state, id) else { panic!("projected") };
            run.frames += 1;
            let doc = state.doc().unwrap();
            let ray = xf.camera.ray(pos, xf.rect, xf.scene_radius);
            // A frame that made no new placement (no hit, or the surface edge-on there) keeps the last one, made along
            // an earlier ray: only new placements are measured along this frame's ray.
            if now != last {
                run.frame_max = run.frame_max.max(deg_apart(screen_up_deg(xf, &now, ray.dir), a0));
                run.made += 1;
            }
            last = now;
            run.at_origin_max = run.at_origin_max.max(deg_apart(screen_up_at_origin(xf, &now), a0));
            if let Some(hit) = doc.raycast(&ray) {
                run.old_max = run.old_max.max(deg_apart(screen_up_deg(xf, &start.moved_to(hit.position, hit.normal), ray.dir), a0));
            }
            let dropped = start.steady && doc.footprint_probe(&ray, xf.camera.basis().0, xf.camera.basis().1, m).is_some_and(|q| q.centre_dropped);
            if !dropped {
                let shape = gizmo::gizmo_shape(&Placement::Projected(now), xf).unwrap();
                run.gizmo_max = run.gizmo_max.max((shape.center - pos).length());
            }
        }
        let end = pointer(state, xf, shape.center + path(1.0), egui::Modifiers::NONE);
        tools.release(state, xf, &end);
        run.entries = state.doc().unwrap().history.undo_len() - undo0;
        assert!(!state.doc().unwrap().has_pending_edit());
        run
    }

    /// Steady wrap S1 (`a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball`, limits frozen by E0): a body drag of
    /// a wrapped stamp through the app's pointer path over 24 frames, a zigzag across the facets of
    /// `faceted(uv_sphere(8, 6))` and a drag across an edge of the Cube sample with the arrow turned 30 degrees, for a
    /// steady and for a legacy stamp (D3: both get the lock): the frame's screen angle stays within 0.1 degree of the
    /// start's, one history entry, no parameterization made inside a frame, the gizmo within 3 px of the cursor where
    /// the centre is kept. The same rays with the old rule (`moved_to`) turn the frame by 0.2 degree or more.
    #[test]
    fn a_wrapped_drag_keeps_its_screen_angle_on_a_faceted_ball() {
        type Path = Box<dyn Fn(f32) -> egui::Vec2>;
        type MakeDoc = Box<dyn Fn() -> wte_core::Document>;
        // (name, document, yaw, pitch, start point, half size, turn, path)
        type Case = (&'static str, MakeDoc, f32, f32, (f32, f32), f32, f32, Path);
        let cases: Vec<Case> = vec![
            (
                "faceted uv_sphere(8, 6), zigzag",
                Box::new(|| wte_core::testutil::doc_from_raw(samples::faceted(&samples::uv_sphere(8, 6, 1.0)), 256)),
                0.2,
                0.15,
                (0.40, 0.38),
                0.25,
                0.0,
                Box::new(|t: f32| egui::vec2(200.0 * t, 140.0 * t + 40.0 * (t * 6.0 * std::f32::consts::PI).sin())),
            ),
            (
                "Cube sample, across an edge, turned 30 degrees",
                Box::new(|| wte_core::Document::sample(SampleKind::Cube)),
                std::f32::consts::FRAC_PI_4,
                0.35,
                (0.42, 0.5),
                0.12,
                30.0,
                Box::new(|t: f32| egui::vec2(130.0 * t, -10.0 * t)),
            ),
        ];
        for (name, doc, yaw, pitch, at_frac, half, turn, path) in cases {
            for steady in [true, false] {
                let (mut state, id, xf) = wrapped_on(doc(), yaw, pitch, at_frac, half, turn, steady);
                // As the Stamp tool places a steady stamp, its lock's view is the ray to its centre. (A steady stamp
                // without a view, ticked Steady wrap later, may turn its frame at the first press so that the picture
                // does not: `lock_of`, the fixer of S4; its laid picture's look along the ray is not its frame's up.)
                if steady {
                    let Placement::Projected(p) = placement(&state, id) else { panic!("projected") };
                    let c = gizmo::gizmo_shape(&Placement::Projected(p), &xf).unwrap().center;
                    let v = xf.camera.ray(c, xf.rect, xf.scene_radius).dir;
                    state.doc_mut().unwrap().set_stamp_placement(id, Placement::Projected(Projector { lock_view: Some(v), ..p }), Commit::Final).unwrap();
                }
                let run = locked_run(&mut state, id, &xf, 24, &*path);
                eprintln!(
                    "S1 drag, {name}, steady {steady}: frame turned {:.4} deg at most ({:.4} at its origin), the old rule {:.2} deg, gizmo {:.2} px from the cursor, {} entries",
                    run.frame_max, run.at_origin_max, run.old_max, run.gizmo_max, run.entries
                );
                assert_eq!((run.frames, run.made), (24, 24), "every frame made a new placement");
                assert!(run.frame_max <= 0.1, "{name}, steady {steady}: the frame turned {} degrees on the screen", run.frame_max);
                assert_eq!(run.entries, 1, "{name}, steady {steady}: one history entry");
                assert!(run.gizmo_max <= 3.0, "{name}, steady {steady}: the gizmo {} px from the cursor", run.gizmo_max);
                assert!(run.old_max >= 0.2, "{name}: the old rule turns only {} degrees", run.old_max);
                let Placement::Projected(end) = placement(&state, id) else { panic!() };
                assert_eq!((end.mode, end.steady), (SurfaceMode::Wrap, steady), "the drag keeps the mode and the flag");
            }
        }
    }

    /// Steady wrap S4b (`a_steady_drag_stores_its_view_and_undo_restores_it`): a steady wrapped stamp's body drag stores
    /// the ray of its last frame (to the gizmo's centre) as the lock's view (`Projector::lock_view`); a legacy one stores
    /// none. One undo puts the start placement back, its view included; redo the dragged one.
    #[test]
    fn a_steady_drag_stores_its_view_and_undo_restores_it() {
        let path = |t: f32| egui::vec2(200.0 * t, 140.0 * t);
        for steady in [true, false] {
            let doc = wte_core::testutil::doc_from_raw(samples::faceted(&samples::uv_sphere(8, 6, 1.0)), 256);
            let (mut state, id, xf) = wrapped_on(doc, 0.2, 0.15, (0.40, 0.38), 0.25, 0.0, steady);
            let Placement::Projected(start) = placement(&state, id) else { panic!("projected") };
            assert_eq!(start.lock_view, None, "placed without a view by the test");
            let shape = gizmo::gizmo_shape(&Placement::Projected(start), &xf).unwrap();
            let run = locked_run(&mut state, id, &xf, 12, &path);
            assert_eq!((run.made, run.entries), (12, 1), "steady {steady}: every frame moved the stamp, one entry");
            let Placement::Projected(end) = placement(&state, id) else { panic!("projected") };
            let ray = xf.camera.ray(shape.center + path(1.0), xf.rect, xf.scene_radius);
            assert_eq!(end.lock_view, steady.then_some(ray.dir), "steady {steady}: the last frame's ray is the view");
            state.doc_mut().unwrap().undo().expect("an entry to undo");
            assert_eq!(placement(&state, id), Placement::Projected(start), "steady {steady}: undo restores the placement and its view");
            state.doc_mut().unwrap().redo().expect("an entry to redo");
            assert_eq!(placement(&state, id), Placement::Projected(end), "steady {steady}: redo the dragged one");
        }
    }

    /// The laid picture of wrapped stamp `id` as seen in `xf` (its parameterization made first when the cache has none):
    /// the screen direction (degrees clockwise from up) from the surface point of a picture point to that of the point
    /// 0.05 hh above it, at the centre and as the circular mean over a grid (0.05 hw apart) within 0.5 hw of it; and
    /// (smooth over facets) the whole picture's turn on the screen: the rotation (degrees) of the least-squares affine
    /// map from a 9 x 5 grid of picture points within 0.8 of the half extents to their screen points.
    fn picture_look(state: &mut AppState, id: StampId, xf: &ViewXform) -> (f32, f32, f32) {
        state.doc_mut().unwrap().ensure_wrap_param(id).expect("a parameterization");
        let doc = state.doc().unwrap();
        let Placement::Projected(p) = doc.stamp(id).unwrap().placement else { panic!("projected") };
        let (hw, hh) = (p.half_size.x.abs(), p.half_size.y.abs());
        let dir = |s: Vec2| -> Option<f32> {
            let a = xf.world_to_screen(doc.stamp_wrap_surface(id, s)?.position)?;
            let b = xf.world_to_screen(doc.stamp_wrap_surface(id, s + Vec2::new(0.0, 0.05 * hh))?.position)?;
            let d = b - a;
            (d.length() > 1e-4).then(|| d.x.atan2(-d.y).to_degrees())
        };
        let centre = dir(Vec2::ZERO).expect("the centre is on the surface");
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
        let mut pts: Vec<(glam::DVec2, glam::DVec2)> = Vec::new();
        for j in -2..=2 {
            for i in -4..=4 {
                let q = Vec2::new(i as f32 / 4.0 * 0.8 * hw, j as f32 / 2.0 * 0.8 * hh);
                if let Some(sp) = doc.stamp_wrap_surface(id, q)
                    && let Some(a) = xf.world_to_screen(sp.position)
                {
                    pts.push((q.as_dvec2(), glam::DVec2::new(f64::from(a.x), f64::from(a.y))));
                }
            }
        }
        assert!(pts.len() >= 30, "the picture is on the surface: {} of 45 points", pts.len());
        let n = pts.len() as f64;
        let (qm, sm) = pts.iter().fold((glam::DVec2::ZERO, glam::DVec2::ZERO), |a, e| (a.0 + e.0 / n, a.1 + e.1 / n));
        let (mut qq, mut sq) = (glam::DMat2::ZERO, glam::DMat2::ZERO);
        for (q, s) in &pts {
            let (dq, ds) = (*q - qm, *s - sm);
            qq += glam::DMat2::from_cols(dq * dq.x, dq * dq.y);
            sq += glam::DMat2::from_cols(ds * dq.x, ds * dq.y);
        }
        let a = sq * qq.inverse();
        // Screen y points down: the picture's up maps to -y, so the turn is measured against (x, -y).
        let whole = (-a.x_axis.y - a.y_axis.x).atan2(a.x_axis.x - a.y_axis.y).to_degrees() as f32;
        (centre, s.atan2(c).to_degrees() as f32, whole)
    }

    /// Fixer of S4 (check-S4 finding 1; D1: "turning the camera between drags does not turn it"): a steady stamp dragged
    /// once under camera A (so it has a view) and then dragged by one frame of 2 px under the camera orbited by 0.6 rad
    /// (and 0.3 up): with its layout in the cache at the press (as in the app, where the selected stamp's bake brings it)
    /// the lock takes the laid picture's look along the press ray (`Document::stamp_wrap_look`): the frame turns on the
    /// screen, the picture does not (within `limit`); without it (the frame's up, S4b as checked) the picture turns by
    /// more. Under camera A again, with the cache, the press keeps the frame's up exactly (a drag after a drag).
    #[test]
    fn a_steady_drag_after_an_orbit_keeps_the_picture() {
        let mut turns = Vec::new();
        for (orbit, cached) in [(0.0f32, true), (0.6, true), (0.6, false)] {
            let doc = wte_core::testutil::doc_from_raw(samples::faceted(&samples::uv_sphere(8, 6, 1.0)), 256);
            let (mut state, id, xf_a) = wrapped_on(doc, 0.2, 0.15, (0.40, 0.38), 0.25, 0.0, true);
            let first = locked_run(&mut state, id, &xf_a, 6, &|t: f32| egui::vec2(40.0 * t, 25.0 * t));
            assert_eq!(first.entries, 1);
            let session = state.session.as_mut().unwrap();
            session.camera.yaw += orbit;
            session.camera.pitch += 0.5 * orbit;
            let xf = xf_3d(&mut state);
            let Placement::Projected(start) = placement(&state, id) else { panic!("projected") };
            assert!(start.lock_view.is_some(), "the first drag stored a view");
            let shape = gizmo::gizmo_shape(&Placement::Projected(start), &xf).expect("the gizmo in view");
            let v0 = xf.camera.ray(shape.center, xf.rect, xf.scene_radius).dir;
            if !cached {
                // The first drag's Final left its layout in the cache: hiding and showing the model drops it.
                let doc = state.doc_mut().unwrap();
                doc.set_hidden_objects(&[true]).unwrap();
                doc.set_hidden_objects(&[false]).unwrap();
            }
            let before = cached.then(|| picture_look(&mut state, id, &xf));
            assert_eq!(state.doc().unwrap().stamp_wrap_look(id, v0).is_some(), cached, "orbit {orbit}: the cache holds the layout: {cached}");
            let frame0 = screen_up_deg(&xf, &start, v0);
            let mut tools = ToolController::new();
            let press = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
            tools.press(&mut state, &xf, &press, egui::PointerButton::Primary);
            let to = shape.center + egui::vec2(2.0, 0.0);
            let p = pointer(&state, &xf, to, egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
            tools.release(&mut state, &xf, &p);
            let Placement::Projected(end) = placement(&state, id) else { panic!("projected") };
            assert_ne!(end, start, "orbit {orbit}: the frame moved the stamp");
            let frame = deg_apart(screen_up_deg(&xf, &end, xf.camera.ray(to, xf.rect, xf.scene_radius).dir), frame0);
            let after = picture_look(&mut state, id, &xf);
            let before = before.unwrap_or_else(|| {
                state.doc_mut().unwrap().undo().expect("the drag's entry");
                let b = picture_look(&mut state, id, &xf);
                state.doc_mut().unwrap().redo().expect("the drag's entry");
                b
            });
            let (centre, mean, whole) = (deg_apart(after.0, before.0), deg_apart(after.1, before.1), deg_apart(after.2, before.2));
            eprintln!("fixer S4: orbit {orbit} rad, layout cached {cached}: the frame turned {frame:.4} deg, the picture's centre {centre:.3}, mean up {mean:.3}, whole picture {whole:.3}");
            turns.push((frame, centre, mean, whole));
        }
        let (same, fixed, old) = (turns[0], turns[1], turns[2]);
        assert!(same.0 <= 1e-3, "under the laid view the press keeps the frame's up: the frame turned {}", same.0);
        let (lc, lm, lw) = FIX_S4_APP_LIMITS;
        assert!(fixed.1 <= lc && fixed.2 <= lm && fixed.3 <= lw, "after the orbit the picture turned {} / {} / {} with the re-based lock (limits {lc} / {lm} / {lw})", fixed.1, fixed.2, fixed.3);
        assert!(fixed.0 >= 1.0, "the re-based lock turns the frame: {}", fixed.0);
        assert!(old.2 >= 1.5 * lm, "without the layout the frame's up turns the picture by only {} / {}", old.2, old.3);
    }

    /// Fixer of S4: the limits of `a_steady_drag_after_an_orbit_keeps_the_picture` (degrees: centre, mean up, whole
    /// picture), measured x 1.15 rounded up to 0.1 (at least 0.1). Smooth over facets (2026-12-03) measured with the
    /// re-based lock: centre 2.766, mean up 0.045, whole picture 8.026 (the frame's-up lock: 0.268 / 4.721 / 0.073). The
    /// whole picture's turn is recorded, not compared with the frame's up: this orbit (0.6 rad and 0.3 up) shows the
    /// picture strongly foreshortened (its right and up 127 degrees apart on the screen), where holding the up on the
    /// screen (as the levelling measures it, `Look::turn_for`) leaves the turn in the surface loose (the right turns by
    /// 14 degrees, the up by 2.5): the first frame after a large orbit is a known limit (S4c2: no trial build at the
    /// press). `measure_proxy_first_frames` (core) measured the re-based lock's whole picture within 0.65 degree at
    /// orbits up to 30 degrees on every E0 row (the frame's up: 0.2-37).
    const FIX_S4_APP_LIMITS: (f32, f32, f32) = (3.2, 0.1, 9.3);

    /// Steady wrap S1 (`a_projected_drag_is_unchanged`, hard rule 1): 24 frames of a Project stamp's body drag give
    /// `start.moved_to(hit.position, hit.normal)` bit for bit (origin, rotation and every flag; the depth is re-fitted
    /// as before).
    #[test]
    fn a_projected_drag_is_unchanged() {
        let (mut state, id) = stamped();
        let xf = xf_3d(&mut state);
        let mut tools = ToolController::new();
        let Placement::Projected(start) = placement(&state, id) else { panic!() };
        let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
        let p0 = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p0, egui::PointerButton::Primary);
        for k in 1..=24 {
            let t = k as f32 / 24.0;
            let pos = shape.center + egui::vec2(90.0 * t, 60.0 * t + 20.0 * (t * 9.0).sin());
            let p = pointer(&state, &xf, pos, egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
            let hit = state.doc().unwrap().raycast(&xf.camera.ray(pos, xf.rect, xf.scene_radius)).expect("a hit");
            let mut want = start.moved_to(hit.position, hit.normal);
            if !hit.front_face {
                want.backface_cull = false;
            }
            let Placement::Projected(now) = placement(&state, id) else { panic!() };
            let got = Projector { depth_front: want.depth_front, depth_back: want.depth_back, ..now };
            assert_eq!(got.origin.to_array().map(f32::to_bits), want.origin.to_array().map(f32::to_bits), "frame {k}");
            assert_eq!(got.rotation.to_array().map(f32::to_bits), want.rotation.to_array().map(f32::to_bits), "frame {k}");
            assert_eq!(got, want, "frame {k}");
        }
        let p = pointer(&state, &xf, shape.center + egui::vec2(90.0, 60.0 + 20.0 * 9.0f32.sin()), egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
    }

    /// The dome with a welded rod (r 0.04, h 0.3) seen from 57 degrees above the horizon (from 33 degrees off the rod;
    /// from lower down much of the picture's footprint lies beyond the dome's rim and the probe keeps the hit), a steady
    /// arrow (half 0.35) on the dome beside the rod.
    fn on_the_dome() -> (AppState, StampId, ViewXform) {
        on_the_dome_at(0.35)
    }

    /// `on_the_dome` with the arrow's half size `half`.
    fn on_the_dome_at(half: f32) -> (AppState, StampId, ViewXform) {
        wrapped_on(wte_core::testutil::doc_from_raw(samples::dome_antenna(samples::Antenna::Welded), 512), 0.3, 1.0, (0.62, 0.55), half, 0.0, true)
    }

    /// Steady wrap S1 (`a_drag_over_an_antenna_centres_on_its_foot`, C7): a steady stamp dragged with the cursor onto
    /// the rod's tip and then onto its side ends with its centre at the rod's foot on the dome (within 1.5 r of the
    /// axis); the gizmo's distance from the cursor is reported (it sits at the foot, not under the cursor).
    #[test]
    fn a_drag_over_an_antenna_centres_on_its_foot() {
        let (r, h) = (0.04f32, 0.3f32);
        let foot = (1.0 - r * r).sqrt();
        let (mut state, id, xf) = on_the_dome();
        let eye = xf.camera.eye();
        let towards = Vec2::new(eye.x, eye.z).normalize();
        let tip = Vec3::new(0.0, foot + h, 0.0);
        let side = Vec3::new(towards.x * r, foot + 0.15, towards.y * r);
        for (what, aim) in [("tip", tip), ("side", side)] {
            let target = xf.world_to_screen(aim).unwrap();
            let hit = state.doc().unwrap().raycast(&xf.camera.ray(target, xf.rect, xf.scene_radius)).unwrap();
            assert!(hit.position.distance(aim) < 0.01, "{what}: the cursor is on the rod ({:?})", hit.position);
            let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
            let run = locked_run(&mut state, id, &xf, 12, &|t| (target - shape.center) * t);
            let Placement::Projected(end) = placement(&state, id) else { panic!() };
            let off_axis = Vec2::new(end.origin.x, end.origin.z).length();
            let gizmo = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap().center;
            eprintln!(
                "S1 antenna, cursor on the {what}: origin {:?}, {:.2} r off the axis, {:.4} from the unit sphere; gizmo {:.1} px from the cursor (C7); frame turned {:.4} deg along the cursor's ray, {:.4} at its origin",
                end.origin,
                off_axis / r,
                (end.origin.length() - 1.0).abs(),
                (gizmo - target).length(),
                run.frame_max,
                run.at_origin_max
            );
            assert!(off_axis <= 1.5 * r, "{what}: the centre is {} r off the rod's axis", off_axis / r);
            assert!((end.origin.length() - 1.0).abs() < 0.01, "{what}: the centre lies on the dome");
            assert!(end.axes().2.angle_between(Vec3::Y).to_degrees() <= 4.5, "{what}: the frame faces the dome's normal at the foot");
            assert!(run.frame_max <= 0.1 && run.entries == 1);
        }
    }

    /// Hand test 27 (2026-12-03, `a_small_picture_over_an_antenna_presses_it`): the same drags onto the rod's tip and
    /// side with the user's size (half 0.19, "Size 15 %" of this dome; the test above uses 0.35). The base fit was
    /// refused on its RMS (the rod's top counted, `wte_core::wrap_param::base::analyse`): case A, the picture laid up the
    /// rod and torn. Now: the base is usable, the rod pressed as one island, no seam, and the centre at the rod's foot.
    #[test]
    fn a_small_picture_over_an_antenna_presses_it() {
        let (r, h) = (0.04f32, 0.3f32);
        let foot = (1.0 - r * r).sqrt();
        let (mut state, id, xf) = on_the_dome_at(0.19);
        let eye = xf.camera.eye();
        let towards = Vec2::new(eye.x, eye.z).normalize();
        let tip = Vec3::new(0.0, foot + h, 0.0);
        let side = Vec3::new(towards.x * r, foot + 0.15, towards.y * r);
        for (what, aim) in [("tip", tip), ("side", side)] {
            let target = xf.world_to_screen(aim).unwrap();
            let hit = state.doc().unwrap().raycast(&xf.camera.ray(target, xf.rect, xf.scene_radius)).unwrap();
            assert!(hit.position.distance(aim) < 0.01, "{what}: the cursor is on the rod ({:?})", hit.position);
            let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
            let run = locked_run(&mut state, id, &xf, 12, &|t| (target - shape.center) * t);
            let Placement::Projected(end) = placement(&state, id) else { panic!() };
            let off_axis = Vec2::new(end.origin.x, end.origin.z).length();
            let doc = state.doc_mut().unwrap();
            doc.ensure_wrap_param(id).expect("a wrap");
            let info = doc.stamp_wrap_steady(id).expect("steady info");
            let stats = doc.stamp_wrap_stats(id).expect("wrap stats");
            eprintln!("hand test 27, cursor on the {what}: {info:?}; seams {}, flipped {}; {:.2} r off the axis", stats.seams, stats.flipped, off_axis / r);
            assert!(info.base_ok && info.islands == 1, "{what}: the rod is pressed ({info:?})");
            assert_eq!(stats.seams, 0, "{what}: no seam");
            assert!(off_axis <= 1.5 * r, "{what}: the centre is {} r off the rod's axis", off_axis / r);
            assert!(run.frame_max <= 0.1 && run.entries == 1);
        }
    }

    /// Steady wrap S1 (`perf_steady_drag_frame`, plan 4.2 line 1): the UI thread's time per drag frame of a steady
    /// wrapped stamp against the same drag of a Project stamp (Preview bakes deferred, as in the app), on the Sphere
    /// sample and, when present (`WTE_HIGH_POLY_SPHERE` or `test-assets/shapes/high_poly_sphere.obj`), on the
    /// 1,000,000-triangle ball. Limit: max(steady) <= max(Project) + max(30 ms, 25 %).
    #[test]
    #[ignore = "perf: run with --release-like care, serially"]
    fn perf_steady_drag_frame() {
        let mut docs: Vec<(String, Box<dyn Fn() -> wte_core::Document>)> = vec![("Sphere sample".to_owned(), Box::new(|| wte_core::Document::sample(SampleKind::Sphere)))];
        let hps = std::env::var("WTE_HIGH_POLY_SPHERE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-assets/shapes/high_poly_sphere.obj"));
        if hps.exists() {
            let path = hps.clone();
            docs.push((
                format!("high_poly_sphere.obj ({})", hps.display()),
                Box::new(move || {
                    let model = wte_core::import::import_from_path(&path, &wte_core::ImportOptions::default(), &wte_core::NoProgress).unwrap();
                    let choices = vec![wte_core::TextureChoice::Blank { width: 1024, height: 1024, fill: [255; 4] }; model.mesh.sets.len()];
                    wte_core::Document::from_import(model, choices, &wte_core::NoProgress).unwrap()
                }),
            ));
        } else {
            eprintln!("high_poly_sphere.obj not present at {} (set WTE_HIGH_POLY_SPHERE)", hps.display());
        }
        for (name, doc) in docs {
            let mut worst = [0.0f64; 2];
            for (i, mode) in [SurfaceMode::Project, SurfaceMode::Wrap].into_iter().enumerate() {
                // The size of a placed stamp (15 % of the model) and the mode under test.
                let doc = doc();
                let half = 0.075 * doc.mesh.bounds.diagonal();
                let (mut state, id, xf) = wrapped_on(doc, 0.2, 0.15, (0.45, 0.45), half, 0.0, true);
                let Placement::Projected(p) = placement(&state, id) else { panic!() };
                let p = Projector { mode, steady: mode == SurfaceMode::Wrap, ..p };
                state.doc_mut().unwrap().set_stamp_placement(id, Placement::Projected(p), Commit::Final).unwrap();
                state.doc_mut().unwrap().settle_final_bakes();
                let mut tools = ToolController::new();
                let shape = gizmo::gizmo_shape(&placement(&state, id), &xf).unwrap();
                let p0 = pointer(&state, &xf, shape.center, egui::Modifiers::NONE);
                tools.press(&mut state, &xf, &p0, egui::PointerButton::Primary);
                let mut times = Vec::new();
                for k in 1..=24 {
                    let p = pointer(&state, &xf, shape.center + egui::vec2(5.0 * k as f32, 2.5 * k as f32), egui::Modifiers::NONE);
                    let t = std::time::Instant::now();
                    tools.drag(&mut state, &xf, &p);
                    times.push(t.elapsed().as_secs_f64() * 1e3);
                }
                tools.cancel(&mut state);
                times.sort_by(f64::total_cmp);
                worst[i] = times[times.len() - 1];
                eprintln!("perf_steady_drag_frame: {name}, {mode:?}: drag frame median {:.2} ms, max {:.2} ms", times[times.len() / 2], worst[i]);
            }
            let limit = worst[0] + (30.0f64).max(0.25 * worst[0]);
            eprintln!("perf_steady_drag_frame: {name}: steady max {:.2} ms against the limit {limit:.2} ms", worst[1]);
            assert!(worst[1] <= limit, "{name}: a steady drag frame took {} ms (limit {limit})", worst[1]);
        }
    }

    // ----- round 4: curve points of a text on a Curve (FEATURE_TEXT 6.5, 8.2 "text_path.rs") -----

    /// Sphere, 2D view, a selected UV text with a Curve through `points` (em), one em about 100 texels; Transform.
    fn curved(content: &str, points: &[[f32; 2]], align: wte_core::TextAlign) -> (AppState, StampId, ViewXform) {
        let mut state = state_with(SampleKind::Sphere);
        let xf = xf_2d(&mut state);
        let doc = state.doc_mut().unwrap();
        let mut spec = wte_core::TextSpec::new(content, doc.default_font());
        spec.align = align;
        spec.fx.path = Some(wte_core::TextPath {
            shape: wte_core::PathShape::Curve { points: points.to_vec() },
            start: 0.0,
            flip: false,
        });
        let source = StampSource::Text(spec);
        let frame = doc.stamp_source_frame(&source).unwrap();
        let k = 100.0 / frame.em_px;
        let [w, h] = [doc.sets[0].width as f32, doc.sets[0].height as f32];
        let u = UvPlacement {
            set: TextureSetId(0),
            center_px: Vec2::new(w * 0.5, h * 0.45),
            size_px: Vec2::new(frame.size[0] as f32 * k, frame.size[1] as f32 * k),
            rotation: 0.0,
            flip_x: false,
            flip_y: false,
            clip_to_islands: false,
        };
        let id = doc.add_stamp("curve", source, Placement::Uv(u), TextureSetId(0)).unwrap();
        state.session.as_mut().unwrap().selected_stamp = Some(id);
        state.tool = ToolKind::Transform;
        (state, id, xf)
    }

    fn curve_of(state: &AppState, id: StampId) -> Vec<[f32; 2]> {
        let (_, spec) = text_path::curve_stamp(state.doc().unwrap(), id).expect("a text on a Curve");
        text_path::curve_points(spec.fx.path.as_ref().unwrap()).unwrap().to_vec()
    }

    fn screen_points(state: &mut AppState, xf: &ViewXform, id: StampId) -> Vec<egui::Pos2> {
        TransformTool::points_now(state, xf, id).expect("curve points in this view").points
    }

    /// Sets curve point `i` of stamp `id` to the em point under `pos` (one Final).
    fn put_point(state: &mut AppState, xf: &ViewXform, id: StampId, i: u8, pos: egui::Pos2) {
        let doc = state.doc_mut().unwrap();
        let (placement, spec) = text_path::curve_stamp(doc, id).unwrap();
        let frame = doc.stamp_text_frame(id).unwrap();
        let em = text_path::screen_to_em(&placement, &frame, xf, pos).unwrap();
        let next = text_path::with_point(&spec, i, em).unwrap();
        doc.set_stamp_source(id, StampSource::Text(next), Commit::Final).unwrap();
    }

    const FIVE: [[f32; 2]; 5] = [[0.0, 0.0], [2.0, 0.0], [6.0, 0.0], [10.0, 0.0], [14.0, 0.0]];

    #[test]
    fn points_win_over_corners_and_lose_to_the_knob() {
        // "Hi" walks the first piece only, so moving the last two points changes neither the picture nor the gizmo.
        let (mut state, id, xf) = curved("Hi", &FIVE, wte_core::TextAlign::Left);
        let shape = shape_for(&state, &xf, &placement(&state, id)).unwrap();
        put_point(&mut state, &xf, id, 3, shape.corners[1]);
        put_point(&mut state, &xf, id, 4, shape.rotate_knob);
        let after = shape_for(&state, &xf, &placement(&state, id)).unwrap();
        assert!((after.corners[1] - shape.corners[1]).length() < 0.5 && (after.rotate_knob - shape.rotate_knob).length() < 0.5);
        let pts = screen_points(&mut state, &xf, id);
        assert!(pts[3].distance(after.corners[1]) < 0.5 && pts[4].distance(after.rotate_knob) < 0.5, "{pts:?}");
        let mut tools = ToolController::new();
        // The corner: the point wins.
        let p = pointer(&state, &xf, after.corners[1], egui::Modifiers::NONE);
        tools.hover(&mut state, &xf, &p);
        assert_eq!(tools.transform.point_hot, Some((xf.view, 3)));
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(tools.transform.path_drag.as_ref().is_some_and(|d| d.point == 3) && tools.transform.drag.is_none());
        tools.release(&mut state, &xf, &p);
        // The knob: the gizmo wins.
        let p = pointer(&state, &xf, after.rotate_knob, egui::Modifiers::NONE);
        tools.hover(&mut state, &xf, &p);
        assert_eq!(tools.transform.point_hot, None);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(tools.transform.path_drag.is_none());
        assert!(tools.transform.drag.is_some_and(|d| d.handle == GizmoHandle::Rotate));
        tools.release(&mut state, &xf, &p);
    }

    #[test]
    fn dragging_a_point_sends_previews_and_one_final() {
        let (mut state, id, xf) = curved("WTE 2026", &[[-2.0, 0.0], [0.0, 0.0], [2.0, 0.0]], wte_core::TextAlign::Center);
        let undo0 = state.doc().unwrap().history.undo_len();
        let before = curve_of(&state, id);
        let pts = screen_points(&mut state, &xf, id);
        let mut tools = ToolController::new();
        let from = pts[1];
        let to = from + egui::vec2(0.0, -40.0);
        let p = pointer(&state, &xf, from, egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(tools.is_busy());
        for k in 1..=4 {
            let p = pointer(&state, &xf, from + (to - from) * (k as f32 / 4.0), egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
            assert!(state.doc().unwrap().has_pending_edit(), "Previews while the button is down");
        }
        let p = pointer(&state, &xf, to, egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
        let after = curve_of(&state, id);
        assert_eq!((after[0], after[2]), (before[0], before[2]), "only the dragged point moves");
        assert!(after[1][1] < before[1][1] - 0.5, "{:?} -> {:?}", before[1], after[1]);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 1);
        assert!(!state.doc().unwrap().has_pending_edit());
        // The point is under the pointer, and the others stayed under their marks (the anchor and the em are kept).
        let now = screen_points(&mut state, &xf, id);
        assert!(now[1].distance(to) < 1.0, "{:?} vs {to:?}", now[1]);
        assert!(now[0].distance(pts[0]) < 1.5 && now[2].distance(pts[2]) < 1.5, "{now:?} vs {pts:?}");
    }

    #[test]
    fn esc_restores_the_curve() {
        let (mut state, id, xf) = curved("WTE 2026", &[[-2.0, 0.0], [0.0, 0.0], [2.0, 0.0]], wte_core::TextAlign::Center);
        let undo0 = state.doc().unwrap().history.undo_len();
        let StampSource::Text(spec0) = state.doc().unwrap().stamp(id).unwrap().source.clone() else { panic!() };
        let placement0 = placement(&state, id);
        let pts = screen_points(&mut state, &xf, id);
        let mut tools = ToolController::new();
        let p = pointer(&state, &xf, pts[2], egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        let p = pointer(&state, &xf, pts[2] + egui::vec2(25.0, 30.0), egui::Modifiers::NONE);
        tools.drag(&mut state, &xf, &p);
        assert_ne!(curve_of(&state, id), text_path::curve_points(spec0.fx.path.as_ref().unwrap()).unwrap());
        // Esc while the button is down.
        tools.cancel(&mut state);
        let StampSource::Text(spec) = state.doc().unwrap().stamp(id).unwrap().source.clone() else { panic!() };
        assert_eq!(spec, spec0);
        assert_eq!(placement(&state, id), placement0);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0);
        assert!(!state.doc().unwrap().has_pending_edit() && !tools.is_busy());
    }

    #[test]
    fn a_locked_text_refuses_the_drag() {
        let (mut state, id, xf) = curved("WTE 2026", &[[-2.0, 0.0], [0.0, 0.0], [2.0, 0.0]], wte_core::TextAlign::Center);
        let layer = state.doc().unwrap().stamp_layers(id)[0].1;
        state.doc_mut().unwrap().set_layer_locked(layer, true).unwrap();
        let undo0 = state.doc().unwrap().history.undo_len();
        let before = curve_of(&state, id);
        let pts = screen_points(&mut state, &xf, id);
        let mut tools = ToolController::new();
        let p = pointer(&state, &xf, pts[1], egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        assert!(!tools.is_busy(), "no drag on a locked text");
        let p = pointer(&state, &xf, pts[1] + egui::vec2(0.0, -40.0), egui::Modifiers::NONE);
        tools.drag(&mut state, &xf, &p);
        tools.release(&mut state, &xf, &p);
        assert_eq!(curve_of(&state, id), before);
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0);
        assert!(state.toasts.visible_texts().contains(&"The stamp's layer is locked: unlock it in the Layers list first"));
    }

    #[test]
    fn a_drag_far_out_stops_at_the_range() {
        let (mut state, id, xf) = curved("WTE", &[[-1.0, 0.0], [0.0, 0.0], [1.0, 0.0]], wte_core::TextAlign::Center);
        let pts = screen_points(&mut state, &xf, id);
        let mut tools = ToolController::new();
        let p = pointer(&state, &xf, pts[2], egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        for k in 1..=4 {
            let p = pointer(&state, &xf, pts[2] + egui::vec2(3000.0 * k as f32, 0.0), egui::Modifiers::NONE);
            tools.drag(&mut state, &xf, &p);
        }
        let p = pointer(&state, &xf, pts[2] + egui::vec2(12000.0, 0.0), egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
        let after = curve_of(&state, id);
        assert_eq!(after[2][0], wte_core::PATH_COORD_MAX_EM, "{after:?}");
        assert!(after[2][1].abs() < 0.05, "{after:?}");
        assert_eq!(after[0], [-1.0, 0.0]);
    }

    #[test]
    fn a_refused_preview_keeps_the_last_point() {
        // 200 short right-aligned lines stacked along the normal at the end of the curve: turning the end tangent turns
        // the whole block, and past about 20 degrees its picture exceeds the area limit at every resolution.
        let content = vec!["Hi"; 200].join("\n");
        let (mut state, id, xf) = curved(&content, &[[-1.0, 0.0], [0.0, 0.0], [1.0, 0.0]], wte_core::TextAlign::Right);
        let undo0 = state.doc().unwrap().history.undo_len();
        let pts = screen_points(&mut state, &xf, id);
        let mut tools = ToolController::new();
        let p = pointer(&state, &xf, pts[2], egui::Modifiers::NONE);
        tools.press(&mut state, &xf, &p, egui::PointerButton::Primary);
        let em_pt = pts[2].distance(pts[1]);
        let mut accepted = curve_of(&state, id);
        let mut refused = 0;
        for k in 1..=12 {
            let target = pts[2] + egui::vec2(0.0, -em_pt * 0.1 * k as f32);
            let p = pointer(&state, &xf, target, egui::Modifiers::NONE);
            let hint = state.status_hint.clone();
            tools.drag(&mut state, &xf, &p);
            let now = curve_of(&state, id);
            if now == accepted {
                refused += 1;
                assert!(!state.status_hint.is_empty());
                if refused > 1 {
                    assert_eq!(state.status_hint, hint, "the reason is shown once");
                }
            } else {
                assert_eq!(refused, 0, "accepted after a refusal at step {k}");
                accepted = now;
            }
        }
        assert!(refused > 0, "no Preview was refused; last point {:?}", accepted[2]);
        assert!(accepted[2][1] < 0.0, "a Preview was accepted before the refusal");
        let p = pointer(&state, &xf, pts[2] + egui::vec2(0.0, -em_pt * 1.2), egui::Modifiers::NONE);
        tools.release(&mut state, &xf, &p);
        assert_eq!(curve_of(&state, id), accepted, "release commits the last accepted point");
        assert_eq!(state.doc().unwrap().history.undo_len(), undo0 + 1);
        assert!(!state.doc().unwrap().has_pending_edit());
    }

    #[test]
    fn wrap_angle_stays_in_range() {
        use std::f32::consts::PI;
        assert!((wrap_angle(3.0 * PI / 2.0) + PI / 2.0).abs() < 1e-5);
        assert!((wrap_angle(-3.0 * PI / 2.0) - PI / 2.0).abs() < 1e-5);
        assert!((wrap_angle(PI) - PI).abs() < 1e-5);
    }
}
