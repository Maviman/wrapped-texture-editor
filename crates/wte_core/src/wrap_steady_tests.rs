// Owner: steady wrap, package E0 (docs/plans/STEADY_WRAP_PLAN.md section 5, E0: measure first, no behaviour change).
// The builders' tests, the measuring harness of the later packages (S1-S4), the old path's baseline numbers
// (`measure_e0_*`, ignored: each prints the rows of docs/notes/wraplock/e0.md) and the spike on re-embedding a raised
// part through `Patch.pos` (`measure_e0_spike`, ignored). Run the measurements with
// `cargo test -p wte_core --lib measure_e0_ -- --ignored --nocapture --test-threads=1`.
//
// The probe (plan 3.2) and the base fit (plan 3.3) exist here only as measuring prototypes (`probe_proto`,
// `base_fit_proto`): E0 needs their numbers before S1 / S2 build them in the core.

use std::time::Instant;

use glam::{DVec2, DVec3, Vec2, Vec3};

use crate::bvh::{Bvh, Cull, Hit, closest_point_on_triangle};
use crate::ids::TriId;
use crate::math::Ray;
use crate::mesh::{MeshData, RawMesh};
use crate::pixel::PixelBuf;
use crate::pixel_ops::PremulMips;
use crate::samples::{self, Antenna};
use crate::stamp::{BakeQuality, Projector, WrapOptions};
use crate::testutil::mesh_of;
use crate::wrap_param::patch_hook::{self, PatchEdit};
use crate::wrap_param::{WrapParam, sphere_check, testkit};
use crate::wrap_tests::{Model, cells, wrapped};

// ----- hashing -----

fn bits3(v: Vec3) -> [u32; 3] {
    v.to_array().map(f32::to_bits)
}

/// FNV-1a over a raw mesh: per triangle (in order) its positions, normals and UVs (bits) and its material.
fn raw_hash(raw: &RawMesh) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |words: &[u32]| {
        for w in words {
            h = crate::math::fnv1a64(h, &w.to_le_bytes());
        }
    };
    for t in &raw.triangles {
        for p in t.positions {
            eat(&bits3(p));
        }
        match t.normals {
            Some(n) => n.iter().for_each(|n| eat(&bits3(*n))),
            None => eat(&[0xffff_fff1]),
        }
        match t.uvs {
            Some(uv) => uv.iter().for_each(|q| eat(&q.to_array().map(f32::to_bits))),
            None => eat(&[0xffff_fff2]),
        }
        eat(&[t.material]);
    }
    eat(&[raw.triangles.len() as u32]);
    h
}

/// `samples::lathe_piece` hashed on the code before E0 factored `samples::lathe` out of it.
const LATHE_PIECE_HASH: u64 = 0xdb00_343b_4cb4_9e3a;

// ----- the builders -----

#[test]
fn lathe_piece_is_unchanged() {
    let raw = samples::lathe_piece();
    let h = raw_hash(&raw);
    println!("lathe_piece: {} triangles, hash {h:#018x}", raw.triangles.len());
    assert_eq!(h, LATHE_PIECE_HASH);
}

/// Welded positions (bits) of a raw mesh: per triangle its three vertex keys.
fn weld(raw: &RawMesh) -> (Vec<[u32; 3]>, usize) {
    let mut ids: std::collections::BTreeMap<[u32; 3], u32> = std::collections::BTreeMap::new();
    let tris = raw
        .triangles
        .iter()
        .map(|t| {
            t.positions.map(|p| {
                let n = ids.len() as u32;
                *ids.entry(bits3(p)).or_insert(n)
            })
        })
        .collect();
    (tris, ids.len())
}

/// Parts (connected over welded vertices) and boundary loops of a raw mesh; panics on a non-manifold edge, an edge
/// used twice in one direction or a boundary vertex with other than two boundary edges.
fn parts_and_loops(raw: &RawMesh) -> (usize, usize) {
    let (tris, nv) = weld(raw);
    let mut parent: Vec<usize> = (0..nv).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut directed: std::collections::BTreeMap<(u32, u32), u32> = std::collections::BTreeMap::new();
    for c in &tris {
        for k in 0..3 {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            *directed.entry((a, b)).or_insert(0) += 1;
            let (ra, rb) = (find(&mut parent, a as usize), find(&mut parent, b as usize));
            parent[ra] = rb;
        }
    }
    let mut roots: Vec<usize> = (0..nv).map(|v| find(&mut parent, v)).collect();
    roots.sort_unstable();
    roots.dedup();
    let mut boundary: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
    for (&(a, b), &n) in &directed {
        assert_eq!(n, 1, "edge {a}-{b} used {n} times in one direction");
        if !directed.contains_key(&(b, a)) {
            boundary.entry(a).or_default().push(b);
            boundary.entry(b).or_default().push(a);
        }
    }
    let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut loops = 0;
    for (&v, next) in &boundary {
        assert_eq!(next.len(), 2, "boundary vertex {v} has {} boundary edges", next.len());
        if seen.insert(v) {
            loops += 1;
            let mut stack = vec![v];
            while let Some(w) = stack.pop() {
                for &u in &boundary[&w] {
                    if seen.insert(u) {
                        stack.push(u);
                    }
                }
            }
        }
    }
    (roots.len(), loops)
}

#[test]
fn faceted_normals_are_face_normals() {
    for (name, raw) in [("uv_sphere(8, 6)", samples::uv_sphere(8, 6, 1.0)), ("seam_cube", samples::seam_cube(1.5)), ("rough_field", rough_field(24, 0.35, 7))] {
        let flat = samples::faceted(&raw);
        assert_eq!(flat.triangles.len(), raw.triangles.len(), "{name}");
        for (a, b) in raw.triangles.iter().zip(&flat.triangles) {
            assert_eq!(a.positions, b.positions, "{name}");
            assert_eq!(a.uvs, b.uvs, "{name}");
        }
        let mesh = mesh_of(flat);
        for t in 0..mesh.tri_count() {
            let g = mesh.geo_normal(t);
            for n in mesh.tri_normals(t) {
                assert!(n.distance(g) < 1e-5, "{name}: triangle {t}: normal {n} against face {g}");
            }
        }
    }
    // A degenerate triangle keeps its normals (no NaN).
    let mut raw = samples::uv_sphere(8, 6, 1.0);
    let p = raw.triangles[5].positions[0];
    raw.triangles[5].positions = [p, p, p];
    let flat = samples::faceted(&raw);
    assert_eq!(flat.triangles[5].normals, raw.triangles[5].normals);
    assert!(flat.triangles.iter().all(|t| t.normals.is_none_or(|n| n.iter().all(|v| v.is_finite()))));
    // `bumpy_sphere(1, 0, 0)` is a plain icosphere (E0: valid input for the coarse-vertex cases).
    let ico = samples::bumpy_sphere(1, 0, 0.0);
    assert_eq!(ico.triangles.len(), 80);
    assert!(ico.triangles.iter().all(|t| t.positions.iter().all(|p| (p.length() - 1.0).abs() < 1e-6)));
    assert_eq!(parts_and_loops(&ico), (1, 0));
}

#[test]
fn dome_antenna_variants_are_sound() {
    let expect = [(Antenna::None, 1, 1), (Antenna::Welded, 1, 1), (Antenna::Separate, 2, 1), (Antenna::SeparateInHole, 2, 2)];
    let dome_keys = |raw: &RawMesh, r: f32| -> std::collections::BTreeSet<[u32; 3]> {
        raw.triangles.iter().flat_map(|t| t.positions).filter(|p| Vec2::new(p.x, p.z).length() > 1.1 * r && (p.length() - 1.0).abs() < 1e-5).map(bits3).collect()
    };
    for (r, h) in [(0.04f32, 0.3f32), (0.04, 1.0), (0.01, 1.0), (0.1, 0.2)] {
        let none_keys = dome_keys(&samples::dome_antenna_with(Antenna::None, r, h), r);
        for (kind, parts, loops) in expect {
            let raw = samples::dome_antenna_with(kind, r, h);
            let what = format!("{kind:?} r {r} h {h}");
            assert_eq!(parts_and_loops(&raw), (parts, loops), "{what}: (parts, boundary loops)");
            assert_eq!(raw.materials.len(), 1);
            assert_eq!(raw.materials[0].name, "Dome");
            for t in &raw.triangles {
                let [a, b, c] = t.positions;
                let area = 0.5 * (b - a).cross(c - a).length();
                assert!(area > 1e-7, "{what}: a degenerate triangle {:?}", t.positions);
                assert!(t.uvs.unwrap().iter().all(|q| (0.0..=1.0).contains(&q.x) && (0.0..=1.0).contains(&q.y)), "{what}: UVs {:?}", t.uvs);
                assert!(t.normals.is_none());
            }
            // The dome's vertices beyond the rod are the same bits in every variant (the layout comparisons rely on it).
            let keys = dome_keys(&raw, r);
            if kind != Antenna::SeparateInHole {
                assert!(keys.is_subset(&none_keys) && keys.len() + 2 * 48 >= none_keys.len(), "{what}: {} of {} dome keys", keys.len(), none_keys.len());
            }
            // Outward: the dome's triangles face away from its centre, the rod's away from its axis, its top up and a
            // separate rod's bottom down.
            let mesh = mesh_of(raw);
            let foot = (1.0 - r * r).sqrt();
            for t in 0..mesh.tri_count() {
                let p = mesh.tri_positions(t);
                let c = (p[0] + p[1] + p[2]) / 3.0;
                let g = mesh.geo_normal(t);
                let ok = if !on_rod(&mesh, t, r) {
                    g.dot(c.normalize()) > 0.5
                } else if p.iter().all(|q| q.y > foot + h - 1e-4) {
                    g.y > 0.99
                } else if p.iter().all(|q| q.y < foot - 0.004) {
                    g.y < -0.99
                } else {
                    g.dot(Vec3::new(c.x, 0.0, c.z).normalize_or_zero()) > 0.5
                };
                assert!(ok, "{what}: triangle {t} faces the wrong way ({g} at {c})");
            }
        }
    }
    // The pictures: an arrow pointing up, a ring with a tick at the top.
    let arrow = samples::arrow_picture(64);
    assert!(arrow.get(32, 6)[3] > 0 && arrow.get(32, 60)[3] == 0 && arrow.get(32, 40)[3] == 255 && arrow.get(4, 32)[3] == 0);
    let ring = samples::ring_picture(64);
    assert!(ring.get(32, 32)[3] == 0 && ring.get(32 + 22, 32)[3] == 255 && ring.get(32, 2)[3] > 0 && ring.get(32, 62)[3] == 0);
}

// ----- the measuring harness (used by S1-S4) -----

/// A copy of `wrap_stable_tests::rough_field` (private to that module, whose text this plan may not edit): a square
/// height field of `n x n` quads of side 1 centred on the origin in the XY plane (facing +Z), each vertex lifted by a
/// deterministic noise in `[-amp, amp]`.
pub(crate) fn rough_field(n: u32, amp: f32, seed: u64) -> RawMesh {
    let noise = |i: u32, j: u32| -> f32 {
        let mut h = seed ^ ((i as u64) << 32 | j as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^= h >> 31;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        amp * (2.0 * (h >> 11) as f32 / (1u64 << 53) as f32 - 1.0)
    };
    let half = n as f32 * 0.5;
    let at = |i: u32, j: u32| Vec3::new(i as f32 - half, j as f32 - half, noise(i, j));
    let uv = |i: u32, j: u32| Vec2::new(0.01 + 0.98 * i as f32 / n as f32, 0.99 - 0.98 * j as f32 / n as f32);
    let tri = |p: [Vec3; 3], q: [Vec2; 3]| crate::mesh::RawTriangle { positions: p, normals: None, uvs: Some(q), material: 0 };
    let mut t = Vec::new();
    for j in 0..n {
        for i in 0..n {
            t.push(tri([at(i, j), at(i + 1, j), at(i + 1, j + 1)], [uv(i, j), uv(i + 1, j), uv(i + 1, j + 1)]));
            t.push(tri([at(i, j), at(i + 1, j + 1), at(i, j + 1)], [uv(i, j), uv(i + 1, j + 1), uv(i, j + 1)]));
        }
    }
    RawMesh {
        triangles: t,
        materials: vec![crate::mesh::RawMaterial { name: "Rough".to_owned(), base_color: [0.8, 0.8, 0.8, 1.0], double_sided: false, texture: Some(0) }],
    }
}

/// An orthographic test camera: screen right, screen up and the view direction (into the screen).
#[derive(Copy, Clone, Debug)]
pub(crate) struct Cam {
    pub(crate) right: Vec3,
    pub(crate) up: Vec3,
    pub(crate) forward: Vec3,
}

impl Cam {
    pub(crate) fn looking(forward: Vec3, up_hint: Vec3) -> Cam {
        let forward = forward.normalize();
        let right = forward.cross(up_hint).normalize();
        Cam { right, up: right.cross(forward), forward }
    }

    /// The view ray through world point `at`, starting `back` in front of it.
    pub(crate) fn ray_through(&self, at: Vec3, back: f32) -> Ray {
        Ray::new(at - self.forward * back, self.forward)
    }
}

/// A model's nearest hit as `Document::raycast` takes it (`Cull::None`, `t >= 1e-5 diag`).
pub(crate) fn cast(model: &Model, ray: &Ray) -> Option<Hit> {
    model.bvh.raycast(&model.mesh, ray, 1e-5 * model.mesh.diag(), f32::INFINITY, Cull::None)
}

/// `n` parallel view rays through the points from `from` to `to` (a straight line on the screen) and their hits
/// (`cast`: `Document::raycast` or `cast`); rays that hit nothing are left out.
pub(crate) fn drag_line(cast: &dyn Fn(&Ray) -> Option<Hit>, cam: &Cam, from: Vec3, to: Vec3, n: usize) -> Vec<(Ray, Hit)> {
    let back = 10.0 * (from.distance(to) + from.length() + to.length() + 1.0);
    (0..n)
        .filter_map(|k| {
            let t = k as f32 / (n.max(2) - 1) as f32;
            let ray = cam.ray_through(from.lerp(to, t), back);
            cast(&ray).map(|h| (ray, h))
        })
        .collect()
}

/// The direction of `d` on the screen, degrees clockwise from screen up.
fn screen_dir(d: Vec3, cam: &Cam) -> Option<f32> {
    let (x, y) = (d.dot(cam.right), d.dot(cam.up));
    (x * x + y * y > 1e-20).then(|| x.atan2(y).to_degrees())
}

/// The frame's up direction on the screen (degrees clockwise from screen up).
pub(crate) fn screen_angle(p: &Projector, cam: &Cam) -> f32 {
    screen_dir(p.axes().1, cam).unwrap_or(f32::NAN)
}

/// The laid picture's up at stamp-local point `at` as seen on the screen: from the surface point of `at` to that of
/// `at + (0, 0.05 hh)` (`WrapParam::surface_of`), degrees clockwise from screen up.
pub(crate) fn surface_angle(mesh: &MeshData, param: &WrapParam, hh: f32, at: Vec2, cam: &Cam) -> Option<f32> {
    let a = param.surface_of(mesh, at)?;
    let b = param.surface_of(mesh, at + Vec2::new(0.0, 0.05 * hh))?;
    screen_dir(b.position - a.position, cam)
}

/// `surface_angle` for a document's stamp (`Document::stamp_wrap_surface`).
pub(crate) fn surface_angle_doc(doc: &crate::document::Document, id: crate::ids::StampId, at: Vec2, cam: &Cam) -> Option<f32> {
    let hh = match doc.stamp(id)?.placement {
        crate::stamp::Placement::Projected(p) => p.half_size.y.abs(),
        _ => return None,
    };
    let a = doc.stamp_wrap_surface(id, at)?;
    let b = doc.stamp_wrap_surface(id, at + Vec2::new(0.0, 0.05 * hh))?;
    screen_dir(b.position - a.position, cam)
}

fn wrap_deg(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// The largest change between consecutive angles and the largest distance from the first one (degrees); missing
/// angles are skipped and counted.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct AngleRun {
    pub(crate) step_max: f32,
    pub(crate) drift_max: f32,
    pub(crate) missing: usize,
}

pub(crate) fn run_of(angles: &[Option<f32>]) -> AngleRun {
    let mut out = AngleRun::default();
    let (mut first, mut last) = (None, None);
    for a in angles {
        let Some(a) = *a else {
            out.missing += 1;
            continue;
        };
        let f = *first.get_or_insert(a);
        if let Some(l) = last {
            out.step_max = out.step_max.max(wrap_deg(a - l).abs());
        }
        out.drift_max = out.drift_max.max(wrap_deg(a - f).abs());
        last = Some(a);
    }
    out
}

/// One drag measured: the frame's screen angle and the laid picture's angle at the centre and at `(-+0.8 hw, 0)`.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct DragAngles {
    pub(crate) frame: AngleRun,
    pub(crate) centre: AngleRun,
    pub(crate) left: AngleRun,
    pub(crate) right: AngleRun,
    pub(crate) positions: usize,
    pub(crate) params_ms: f64,
}

/// A drag over `hits` from `start` with the drag rule `rule` (old: `moved_to`; new: `moved_locked`), each frame from
/// the drag's start as `TransformTool::dragged` does; a parameterization per frame (`layout`, or `Model::param`).
pub(crate) fn angle_run(
    model: &Model,
    src: &PremulMips,
    cam: &Cam,
    hits: &[(Ray, Hit)],
    start: &Projector,
    rule: &dyn Fn(&Projector, &Hit) -> Option<Projector>,
    layout: Option<&Layout>,
) -> DragAngles {
    let (hw, hh) = (start.half_size.x.abs(), start.half_size.y.abs());
    let mut frame = Vec::new();
    let (mut centre, mut left, mut right) = (Vec::new(), Vec::new(), Vec::new());
    let mut ms = 0.0;
    for (_, hit) in hits {
        let Some(p) = rule(start, hit) else {
            frame.push(None);
            continue;
        };
        frame.push(Some(screen_angle(&p, cam)));
        let t = Instant::now();
        let param = match layout {
            Some(f) => f(&p),
            None => model.param(src, &p),
        };
        ms += t.elapsed().as_secs_f64() * 1e3;
        let at = |x: f32| param.as_ref().and_then(|w| surface_angle(&model.mesh, w, hh, Vec2::new(x, 0.0), cam));
        centre.push(at(0.0));
        left.push(at(-0.8 * hw));
        right.push(at(0.8 * hw));
    }
    DragAngles { frame: run_of(&frame), centre: run_of(&centre), left: run_of(&left), right: run_of(&right), positions: hits.len(), params_ms: ms }
}

/// A layout rule for `angle_run` (the legacy one: `Model::param`).
pub(crate) type Layout = dyn Fn(&Projector) -> Option<WrapParam>;

/// A layout rule with its model (`coarse_vertex_rows`).
pub(crate) type ModelLayout = dyn Fn(&Model, &Projector) -> Option<WrapParam>;

/// The old drag rule: `start.moved_to(hit.position, hit.normal)` (`transform.rs`, Body handle).
pub(crate) fn old_rule(start: &Projector, hit: &Hit) -> Option<Projector> {
    Some(start.moved_to(hit.position, hit.normal))
}

/// A ring of the picture on the unit dome: 64 samples at `rho x hw` mapped with `surface_of`; radius = the
/// great-circle distance on the unit sphere from the picture centre's surface point; `roundness = (max - min) / mean`;
/// `centre_off` = the samples' mean position's distance from the +Y axis over `hw`; `none` = samples off the surface.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Ring {
    pub(crate) roundness: f64,
    pub(crate) mean: f64,
    pub(crate) none: u32,
    pub(crate) centre_off: f64,
    /// Samples that landed on the rod (`on_rod`).
    pub(crate) on_rod: u32,
}

/// The rod of a `dome_antenna_with(_, r, _)` mesh: every corner of the triangle within `r` of the +Y axis, and the
/// triangle above the dome's pole (the rod's side and top) or below the dome (a separate rod's bottom). The dome's
/// pole fan lies within `r` too but at heights between the foot and 1.
pub(crate) fn on_rod(mesh: &MeshData, t: TriId, r: f32) -> bool {
    let p = mesh.tri_positions(t);
    let top = p.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
    p.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * (1.0 + 1e-4)) && (top > 1.0 + 1e-4 || top < (1.0 - r * r).sqrt() - 0.004)
}

pub(crate) fn ring_stats(mesh: &MeshData, param: &WrapParam, hw: f32, rho: f32, r: f32) -> Ring {
    let mut out = Ring::default();
    let Some(c) = param.surface_of(mesh, Vec2::ZERO) else {
        out.none = 64;
        return out;
    };
    let c = c.position.as_dvec3().normalize();
    let (mut lo, mut hi, mut sum, mut n) = (f64::INFINITY, 0.0f64, 0.0f64, 0u32);
    let mut mean_pos = DVec3::ZERO;
    for k in 0..64 {
        let a = std::f32::consts::TAU * k as f32 / 64.0;
        let Some(sp) = param.surface_of(mesh, Vec2::new(a.cos(), a.sin()) * rho * hw) else {
            out.none += 1;
            continue;
        };
        if on_rod(mesh, sp.tri, r) {
            out.on_rod += 1;
        }
        let q = sp.position.as_dvec3();
        let d = q.normalize().dot(c).clamp(-1.0, 1.0).acos();
        lo = lo.min(d);
        hi = hi.max(d);
        sum += d;
        n += 1;
        mean_pos += q;
    }
    if n > 0 {
        out.mean = sum / n as f64;
        out.roundness = (hi - lo) / out.mean.max(1e-12);
        let m = mean_pos / n as f64;
        out.centre_off = DVec2::new(m.x, m.z).length() / hw as f64;
    }
    out
}

/// `ring_stats` for a document's stamp (`Document::stamp_wrap_surface`).
pub(crate) fn ring_stats_doc(doc: &crate::document::Document, id: crate::ids::StampId, rho: f32, r: f32) -> Ring {
    let hw = match doc.stamp(id).map(|s| s.placement) {
        Some(crate::stamp::Placement::Projected(p)) => p.half_size.x.abs(),
        _ => return Ring { none: 64, ..Ring::default() },
    };
    let mut out = Ring::default();
    let Some(c) = doc.stamp_wrap_surface(id, Vec2::ZERO) else {
        out.none = 64;
        return out;
    };
    let c = c.position.as_dvec3().normalize();
    let (mut lo, mut hi, mut sum, mut n) = (f64::INFINITY, 0.0f64, 0.0f64, 0u32);
    let mut mean_pos = DVec3::ZERO;
    for k in 0..64 {
        let a = std::f32::consts::TAU * k as f32 / 64.0;
        let Some(sp) = doc.stamp_wrap_surface(id, Vec2::new(a.cos(), a.sin()) * rho * hw) else {
            out.none += 1;
            continue;
        };
        if on_rod(&doc.mesh, sp.tri, r) {
            out.on_rod += 1;
        }
        let q = sp.position.as_dvec3();
        let d = q.normalize().dot(c).clamp(-1.0, 1.0).acos();
        lo = lo.min(d);
        hi = hi.max(d);
        sum += d;
        n += 1;
        mean_pos += q;
    }
    if n > 0 {
        out.mean = sum / n as f64;
        out.roundness = (hi - lo) / out.mean.max(1e-12);
        let m = mean_pos / n as f64;
        out.centre_off = DVec2::new(m.x, m.z).length() / hw as f64;
    }
    out
}

/// Layout positions of the dome's vertices beyond `1.1 r` from the axis (on the unit sphere), keyed by position bits:
/// the first triangle (ascending id) of the top layer holding the vertex.
fn dome_layout(mesh: &MeshData, param: &WrapParam, r: f32) -> std::collections::BTreeMap<[u32; 3], Vec2> {
    let mut out = std::collections::BTreeMap::new();
    for t in 0..mesh.tri_count() {
        for (k, p) in mesh.tri_positions(t).into_iter().enumerate() {
            if Vec2::new(p.x, p.z).length() <= 1.1 * r || (p.length() - 1.0).abs() > 1e-5 || out.contains_key(&bits3(p)) {
                continue;
            }
            let mut bary = [0.0f32; 3];
            bary[k] = 1.0;
            if let Some(q) = param.local_of(t, bary) {
                out.insert(bits3(p), q);
            }
        }
    }
    out
}

/// Per dome vertex beyond the rod's radius + 10 % laid by both parameterizations, the distance between its layout
/// positions: (p95, max) over `hw`, and the count compared.
pub(crate) fn dome_layout_diff(mesh_a: &MeshData, a: &WrapParam, mesh_b: &MeshData, b: &WrapParam, r: f32, hw: f32) -> (f64, f64, usize) {
    let (la, lb) = (dome_layout(mesh_a, a, r), dome_layout(mesh_b, b, r));
    let mut d: Vec<f64> = la.iter().filter_map(|(k, p)| lb.get(k).map(|q| p.distance(*q) as f64 / hw as f64)).collect();
    if d.is_empty() {
        return (f64::NAN, f64::NAN, 0);
    }
    d.sort_by(f64::total_cmp);
    let p95 = d[((d.len() - 1) as f64 * 0.95).round() as usize];
    (p95, d[d.len() - 1], d.len())
}

/// Everything of a parameterization except its build time, hashed (`sphere_check::print_of`); S1-S3 add `SteadyInfo`
/// and `pressed` when they exist.
pub(crate) fn steady_fingerprint(w: &WrapParam) -> u64 {
    // S1: plus the steady path's diagnostics (all default until S2 / S3 fill them); S3: plus the layers' `pressed`.
    let h = crate::math::fnv1a64(sphere_check::print_of(Some(w)), format!("{:?}", w.steady_info()).as_bytes());
    crate::math::fnv1a64(h, format!("{:?}", testkit::pressed(w)).as_bytes())
}

#[test]
fn the_spike_hook_is_inert_by_default() {
    let model = Model::new(samples::dome_antenna(Antenna::Welded), 256);
    let src = cells();
    let foot = (1.0f32 - 0.04 * 0.04).sqrt();
    for (pos, n) in [(Vec3::new(0.0, foot + 0.3, 0.0), Vec3::Y), (Vec3::new(0.3, (1.0f32 - 0.09).sqrt(), 0.0), Vec3::new(0.3, (1.0f32 - 0.09).sqrt(), 0.0))] {
        for jump in [false, true] {
            let mut p = wrapped(pos, n, Vec3::NEG_Z, Vec2::splat(0.35));
            p.wrap = WrapOptions { jump_gaps: jump, overlap: false };
            patch_hook::clear();
            let _ = patch_hook::take_runs();
            let plain = model.param(&src, &p).expect("a parameterization");
            assert_eq!(patch_hook::take_runs(), 0, "no hook, no run");
            // A hook that reads the patch and changes nothing.
            patch_hook::install(Box::new(|e: &mut PatchEdit<'_>| {
                assert!((e.anchor as usize) < e.tris().len() && e.p.mode == crate::stamp::SurfaceMode::Wrap);
                assert!(!e.tris().is_empty() && e.tv().len() == e.tris().len() && e.geo().len() == e.tris().len());
                assert!(e.min_edge().len() == e.pos().len() && e.max_edge().len() == e.pos().len() && e.rank().len() == e.pos().len());
                None
            }));
            let hooked = model.param(&src, &p).expect("a parameterization");
            patch_hook::clear();
            assert_eq!(patch_hook::take_runs(), 1, "the hook ran once");
            assert_eq!(steady_fingerprint(&plain), steady_fingerprint(&hooked), "a hook that changes nothing changes nothing");
            // A hook that moves a vertex to where it is (refreshing geo and the edge lengths) changes nothing either.
            patch_hook::install(Box::new(|e: &mut PatchEdit<'_>| {
                for v in 0..e.pos().len() as u32 {
                    let at = e.pos()[v as usize];
                    let (geo, lo, hi) = (e.geo().to_vec(), e.min_edge().to_vec(), e.max_edge().to_vec());
                    e.move_vertex(v, at);
                    assert!(geo == e.geo() && lo == e.min_edge() && hi == e.max_edge(), "move_vertex refreshes as the patch computes");
                }
                None
            }));
            let same = model.param(&src, &p).expect("a parameterization");
            patch_hook::clear();
            assert_eq!(steady_fingerprint(&plain), steady_fingerprint(&same));
        }
    }
}

// ----- measuring prototypes of the probe (plan 3.2) and the base fit (3.3) -----

/// Solves the symmetric positive definite system `a x = b` (`n x n`, row-major) by Cholesky; `None` when a pivot is
/// not positive (relative to the largest diagonal element).
fn solve_spd(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let scale = (0..n).map(|i| a[i * n + i].abs()).fold(0.0f64, f64::max);
    let mut l = vec![0.0f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s.is_nan() || s <= 1e-12 * scale {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    let mut y = vec![0.0f64; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * n + k] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k * n + i] * x[k];
        }
        x[i] = s / l[i * n + i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Weighted least squares: rows `(features, value, weight)`.
fn wls(rows: &[(Vec<f64>, f64, f64)], n: usize) -> Option<Vec<f64>> {
    let mut a = vec![0.0f64; n * n];
    let mut b = vec![0.0f64; n];
    for (f, v, w) in rows {
        for i in 0..n {
            b[i] += w * f[i] * v;
            for j in 0..n {
                a[i * n + j] += w * f[i] * f[j];
            }
        }
    }
    solve_spd(&a, &b, n)
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { 0.5 * (v[m - 1] + v[m]) }
}

fn weighted_median(v: &mut [(f64, f64)]) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|e| e.1).sum();
    let mut acc = 0.0;
    for e in v.iter() {
        acc += e.1;
        if acc >= 0.5 * total {
            return e.0;
        }
    }
    v.last().map_or(0.0, |e| e.0)
}

/// The probe's result and, for E0, every sample's residual against the final fit (over `m`; NaN for a miss).
#[derive(Clone, Debug)]
pub(crate) struct ProbeProto {
    pub(crate) normal: Vec3,
    pub(crate) origin: Vec3,
    pub(crate) kept: u32,
    pub(crate) centre_dropped: bool,
    pub(crate) fallback: bool,
    pub(crate) residual: Vec<f64>,
    pub(crate) floor_won: bool,
}

pub(crate) const PROBE_RINGS: [(f32, u32, f32); 2] = [(0.45, 6, 0.0), (0.85, 12, 15.0)];
pub(crate) const PROBE_MIN_KEPT: usize = 7;
pub(crate) const PROBE_NORMAL_DEG: f64 = 15.0;
pub(crate) const PROBE_DEPTH_FLOOR: f64 = 0.1;
pub(crate) const PROBE_DEAD_BAND_DEG: f64 = 0.5;

/// One round of the probe (plan 3.2 steps 3-4) on the sample indices `set`.
struct ProbeRound {
    /// The normal-filtered set and what the depth filter kept of it.
    s1: Vec<usize>,
    s2: Vec<usize>,
    /// The fit's frame (x, y, z) and origin, its coefficients (a, b, c, d) and every sample's residual.
    frame: [DVec3; 3],
    o: DVec3,
    k: Vec<f64>,
    res: Vec<f64>,
    /// The depth floor was the larger limit.
    floor_won: bool,
}

/// Plan 3.2, steps 1-7 (f64), as a measuring prototype.
pub(crate) fn probe_proto(cast: &dyn Fn(&Ray) -> Option<Hit>, centre: &Ray, right: Vec3, up: Vec3, m: f32) -> Option<ProbeProto> {
    let c = cast(centre)?;
    let mut samples: Vec<Option<(DVec3, DVec3)>> = vec![Some((c.position.as_dvec3(), c.normal.as_dvec3()))];
    for (rho, count, first) in PROBE_RINGS {
        for k in 0..count {
            let a = (first + 360.0 * k as f32 / count as f32).to_radians();
            let ray = Ray { origin: centre.origin + (right * a.cos() + up * a.sin()) * rho * m, dir: centre.dir };
            samples.push(cast(&ray).map(|h| (h.position.as_dvec3(), h.normal.as_dvec3())));
        }
    }
    let n = samples.len();
    let fallback = |kept: usize| ProbeProto {
        normal: c.normal,
        origin: c.position,
        kept: kept as u32,
        centre_dropped: false,
        fallback: true,
        residual: vec![f64::NAN; n],
        floor_won: false,
    };
    let hits: Vec<usize> = (0..n).filter(|&i| samples[i].is_some()).collect();
    if hits.len() < PROBE_MIN_KEPT {
        return Some(fallback(hits.len()));
    }
    let m = m as f64;
    let get = |i: usize| samples[i].unwrap_or((DVec3::ZERO, DVec3::ZERO));
    let angle = |a: DVec3, b: DVec3| a.dot(b).clamp(-1.0, 1.0).acos().to_degrees();
    let round = |set: &[usize]| -> Option<ProbeRound> {
        let nbar = set.iter().map(|&i| get(i).1).sum::<DVec3>().try_normalize()?;
        let d: Vec<f64> = set.iter().map(|&i| angle(get(i).1, nbar)).collect();
        let thr = (2.0 * median(&mut d.clone())).max(PROBE_NORMAL_DEG);
        let s1: Vec<usize> = set.iter().zip(&d).filter(|(_, d)| **d <= thr).map(|(i, _)| *i).collect();
        if s1.len() < PROBE_MIN_KEPT {
            return None;
        }
        let z = s1.iter().map(|&i| get(i).1).sum::<DVec3>().try_normalize()?;
        let (r, u) = (right.as_dvec3(), up.as_dvec3());
        let x = (r - z * r.dot(z)).try_normalize().or_else(|| (u - z * u.dot(z)).try_normalize())?;
        let y = z.cross(x);
        let o = s1.iter().map(|&i| get(i).0).sum::<DVec3>() / s1.len() as f64;
        let local = |p: DVec3| {
            let q = p - o;
            (q.dot(x), q.dot(y), q.dot(z))
        };
        let rows: Vec<(Vec<f64>, f64, f64)> = s1
            .iter()
            .map(|&i| {
                let (a, b, h) = local(get(i).0);
                (vec![1.0, a, b, a * a + b * b], h, 1.0)
            })
            .collect();
        let k = wls(&rows, 4)?;
        let res: Vec<f64> = (0..n)
            .map(|i| match samples[i] {
                Some((p, _)) => {
                    let (a, b, h) = local(p);
                    h - (k[0] + k[1] * a + k[2] * b + k[3] * (a * a + b * b))
                }
                None => f64::NAN,
            })
            .collect();
        let mad = 3.0 * 1.4826 * median(&mut s1.iter().map(|&i| res[i].abs()).collect::<Vec<f64>>());
        let lim = mad.max(PROBE_DEPTH_FLOOR * m);
        let s2: Vec<usize> = s1.iter().copied().filter(|&i| res[i].abs() <= lim).collect();
        Some(ProbeRound { s1, s2, frame: [x, y, z], o, k, res, floor_won: PROBE_DEPTH_FLOOR * m >= mad })
    };
    let Some(mut r) = round(&hits) else { return Some(fallback(hits.len())) };
    // The depth filter dropped a sample: steps 3-4 once more on the survivors (two rounds, fixed).
    if r.s2.len() < r.s1.len() {
        match round(&r.s2.clone()) {
            Some(again) => r = again,
            None => return Some(fallback(r.s2.len())),
        }
    }
    if r.s2.len() < PROBE_MIN_KEPT {
        return Some(fallback(r.s2.len()));
    }
    let z = r.frame[2];
    let centre_kept = r.s2.contains(&0);
    let normal = if centre_kept && angle(z, c.normal.as_dvec3()) <= PROBE_DEAD_BAND_DEG { c.normal } else { z.as_vec3() };
    let origin = if centre_kept {
        c.position
    } else {
        let q = c.position.as_dvec3() - r.o;
        let (a, b, h) = (q.dot(r.frame[0]), q.dot(r.frame[1]), q.dot(z));
        let fit = r.k[0] + r.k[1] * a + r.k[2] * b + r.k[3] * (a * a + b * b);
        (c.position.as_dvec3() - z * (h - fit)).as_vec3()
    };
    Some(ProbeProto {
        normal,
        origin,
        kept: r.s2.len() as u32,
        centre_dropped: !centre_kept,
        fallback: false,
        residual: r.res.iter().map(|v| v / m).collect(),
        floor_won: r.floor_won,
    })
}

/// The base fit's verdict and numbers (plan 3.3).
#[derive(Copy, Clone, Debug)]
pub(crate) struct BaseFit {
    pub(crate) ok: bool,
    pub(crate) why: &'static str,
    pub(crate) nbar: DVec3,
    pub(crate) o_star: DVec3,
    pub(crate) sigma_h: f64,
    /// Weighted RMS residual of the fit set over `r_f`.
    pub(crate) rms: f64,
    pub(crate) inlier_share: f64,
    /// Inlier projected area over `pi r_f^2`.
    pub(crate) disc_share: f64,
    pub(crate) fit_tris: usize,
    pub(crate) r_f: f64,
}

pub(crate) const BASE_RADIUS: f64 = 0.9;
pub(crate) const BASE_HALF_LEN: f64 = 2.0;
pub(crate) const BASE_MIN_INLIER: f64 = 0.5;
pub(crate) const BASE_MIN_DISC: f64 = 0.3;
pub(crate) const BASE_MAX_RMS: f64 = 0.15;
pub(crate) const TUKEY_C: f64 = 4.685;

/// A quadric fit: its coefficients, per fit triangle (residual, base weight, final weight), the base weights' sum.
type Fitted = (Vec<f64>, Vec<(f64, f64, f64)>, f64);

/// Plan 3.3 steps 1-5 as a measuring prototype (no welded-graph collapse test: the fixtures have none). `reach` is
/// the parameterization's bucketed reach (`testkit::reach`).
pub(crate) fn base_fit_proto(mesh: &MeshData, bvh: &Bvh, p: &Projector, reach: [f64; 2]) -> BaseFit {
    let (right, up, out) = p.axes();
    let origin = p.origin.as_dvec3();
    let r_f = BASE_RADIUS * reach[0].min(reach[1]);
    let len = BASE_HALF_LEN * reach[0].max(reach[1]);
    let diag = mesh.diag() as f64;
    let collect = |z: DVec3| -> Vec<(TriId, DVec3, f64, DVec3)> {
        let mut found: Vec<(TriId, f32)> = Vec::new();
        bvh.query_sphere_dist(mesh, p.origin, (r_f * r_f + len * len).sqrt() as f32, &mut found);
        found.sort_by_key(|e| e.0);
        found
            .into_iter()
            .filter_map(|(t, _)| {
                let q = mesh.tri_positions(t).map(|v| v.as_dvec3());
                let cr = (q[1] - q[0]).cross(q[2] - q[0]);
                let area = 0.5 * cr.length();
                let geo = cr.try_normalize()?;
                let c = (q[0] + q[1] + q[2]) / 3.0 - origin;
                let along = c.dot(z);
                ((c - z * along).length() <= r_f && along.abs() <= len).then_some((t, c, area, geo))
            })
            .collect()
    };
    let fit_in = |x: DVec3, y: DVec3, z: DVec3| -> Option<Fitted> {
        let set: Vec<(DVec3, f64)> = collect(z).into_iter().filter(|e| e.3.dot(z) > 0.0).map(|e| (DVec3::new(e.1.dot(x), e.1.dot(y), e.1.dot(z)), e.2 * e.3.dot(z))).collect();
        if set.len() < 6 {
            return None;
        }
        let feat = |q: DVec3| vec![1.0, q.x, q.y, q.x * q.x, q.x * q.y, q.y * q.y];
        let value = |k: &[f64], q: DVec3| feat(q).iter().zip(k).map(|(a, b)| a * b).sum::<f64>();
        let mut w: Vec<f64> = set.iter().map(|e| e.1).collect();
        let mut k = wls(&set.iter().zip(&w).map(|(e, w)| (feat(e.0), e.0.z, *w)).collect::<Vec<_>>(), 6)?;
        for _ in 0..3 {
            let mut r: Vec<(f64, f64)> = set.iter().map(|e| ((e.0.z - value(&k, e.0)).abs(), e.1)).collect();
            let s = (1.4826 * weighted_median(&mut r)).max(1e-6 * diag);
            w = set.iter().map(|e| {
                let u = (e.0.z - value(&k, e.0)) / (TUKEY_C * s);
                if u.abs() < 1.0 { e.1 * (1.0 - u * u).powi(2) } else { 0.0 }
            }).collect();
            k = wls(&set.iter().zip(&w).map(|(e, w)| (feat(e.0), e.0.z, *w)).collect::<Vec<_>>(), 6)?;
        }
        let rows: Vec<(f64, f64, f64)> = set.iter().zip(&w).map(|(e, w)| (e.0.z - value(&k, e.0), e.1, *w)).collect();
        let total: f64 = set.iter().map(|e| e.1).sum();
        Some((k, rows, total))
    };
    let bad = |why: &'static str| BaseFit { ok: false, why, nbar: out.as_dvec3(), o_star: origin, sigma_h: 0.0, rms: f64::NAN, inlier_share: 0.0, disc_share: 0.0, fit_tris: 0, r_f };
    let (x, y, z) = (right.as_dvec3(), up.as_dvec3(), out.as_dvec3());
    let Some((k, _, _)) = fit_in(x, y, z) else { return bad("fewer than 6 fit triangles or singular (pass 1)") };
    let z2 = (z - x * k[1] - y * k[2]).normalize();
    let x2 = (x - z2 * x.dot(z2)).normalize();
    let y2 = z2.cross(x2);
    let Some((k2, rows, total)) = fit_in(x2, y2, z2) else { return bad("fewer than 6 fit triangles or singular (pass 2)") };
    let fit_tris = rows.len();
    let inlier_w: f64 = rows.iter().filter(|r| r.2 > 0.0).map(|r| r.1).sum();
    let mut dev: Vec<(f64, f64)> = rows.iter().filter(|r| r.2 > 0.0).map(|r| (r.0.abs(), r.1)).collect();
    let sigma_h = (1.4826 * weighted_median(&mut dev)).max(1e-4 * diag);
    let rms = (rows.iter().map(|r| r.1 * r.0 * r.0).sum::<f64>() / total).sqrt() / r_f;
    // The fit set's areas are already projected (`area x geo . z`).
    let disc_share = inlier_w / (std::f64::consts::PI * r_f * r_f);
    let inlier_share = inlier_w / total;
    let mut f = BaseFit { ok: true, why: "", nbar: z2, o_star: origin + z2 * k2[0], sigma_h, rms, inlier_share, disc_share, fit_tris, r_f };
    if inlier_share < BASE_MIN_INLIER {
        f.ok = false;
        f.why = "inlier weight";
    } else if disc_share < BASE_MIN_DISC {
        f.ok = false;
        f.why = "disc share";
    } else if rms > BASE_MAX_RMS {
        f.ok = false;
        f.why = "rms";
    }
    f
}

// ----- E0: the old path's baseline numbers (ignored; each prints table rows for docs/notes/wraplock/e0.md) -----

/// The drag fixtures of rows 1 and 2 (J1-J5): a model, a camera, a straight screen line and the picture's half size.
pub(crate) struct DragCase {
    pub(crate) name: &'static str,
    pub(crate) raw: RawMesh,
    pub(crate) cam: Cam,
    pub(crate) from: Vec3,
    pub(crate) to: Vec3,
    pub(crate) half: Vec2,
}

pub(crate) fn drag_cases() -> Vec<DragCase> {
    let front = Cam::looking(Vec3::NEG_Z, Vec3::Y);
    let ball = |name, raw| DragCase { name, raw, cam: front, from: Vec3::new(-0.55, -0.45, 0.0), to: Vec3::new(0.55, 0.5, 0.0), half: Vec2::new(0.4, 0.2) };
    vec![
        ball("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0))),
        ball("smooth uv_sphere(8, 6)", samples::uv_sphere(8, 6, 1.0)),
        ball("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))),
        ball("control uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0)),
        DragCase { name: "rough_field(24, 0.35, 7)", raw: rough_field(24, 0.35, 7), cam: front, from: Vec3::new(-6.0, -5.0, 0.0), to: Vec3::new(6.0, 5.0, 0.0), half: Vec2::new(2.0, 1.0) },
        DragCase {
            name: "seam_cube(1.5) across an edge",
            raw: samples::seam_cube(1.5),
            cam: Cam::looking(-Vec3::new(1.0, 0.35, 1.0), Vec3::Y),
            from: Vec3::new(0.0, 0.1, 0.75),
            to: Vec3::new(0.75, 0.1, 0.0),
            half: Vec2::new(0.4, 0.2),
        },
        DragCase {
            name: "seam_cube(1.5) round a corner",
            raw: samples::seam_cube(1.5),
            cam: Cam::looking(-Vec3::ONE, Vec3::Y),
            from: Vec3::new(0.2, 0.5, 0.75),
            to: Vec3::new(0.75, 0.5, 0.2),
            half: Vec2::new(0.4, 0.2),
        },
    ]
}

/// Smooth over facets (2026-12-03): drags on developable low-poly surfaces, where the front's seed is exact: a faceted
/// 8-segment cylinder under a rolled camera (the picture turned against the facets), a faceted 12-segment one, a smooth
/// 64-segment one under the rolled camera.
pub(crate) fn developable_drag_cases() -> Vec<DragCase> {
    let front = Cam::looking(Vec3::NEG_Z, Vec3::Y);
    let rolled = Cam::looking(Vec3::NEG_Z, Vec3::new(0.45, 1.0, 0.0));
    let cyl = |name, raw, cam| DragCase { name, raw, cam, from: Vec3::new(-0.7, -0.6, 0.0), to: Vec3::new(0.7, 0.6, 0.0), half: Vec2::new(0.4, 0.2) };
    vec![
        cyl("faceted cylinder(8), rolled", samples::faceted(&samples::cylinder(8, 1.0, 3.0)), rolled),
        cyl("faceted cylinder(12)", samples::faceted(&samples::cylinder(12, 1.0, 3.0)), front),
        cyl("smooth cylinder(64), rolled", samples::cylinder(64, 1.0, 3.0), rolled),
    ]
}

/// The run of one drag case with the old rule and the legacy layout (48 positions).
pub(crate) fn old_drag(case: &DragCase) -> (DragAngles, Model, Vec<(Ray, Hit)>, Projector) {
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    assert!(hits.len() == 48, "{}: {} of 48 rays hit", case.name, hits.len());
    let start = wrapped(hits[0].1.position, hits[0].1.normal, case.cam.up, case.half);
    let run = angle_run(&model, &cells(), &case.cam, &hits, &start, &old_rule, None);
    (run, model, hits, start)
}

fn f2(a: AngleRun) -> String {
    if a.missing > 0 { format!("{:.2} / {:.2} ({} missing)", a.step_max, a.drift_max, a.missing) } else { format!("{:.2} / {:.2}", a.step_max, a.drift_max) }
}

/// Rows 1 (J1, J2: the frame's screen angle under `moved_to`) and 2 (J3-J5: the laid picture's angle on the screen
/// at the centre and at -+0.8 hw), step max / drift max in degrees over 48 positions.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_drag_angles() {
    println!("| fixture | frame J1 step / J2 drift | centre step / drift | -0.8 hw step / drift | +0.8 hw step / drift | params ms (48) |");
    println!("|---|---|---|---|---|---|");
    for case in drag_cases() {
        let (run, ..) = old_drag(&case);
        println!("| {} ({} positions) | {} | {} | {} | {} | {:.0} |", case.name, run.positions, f2(run.frame), f2(run.centre), f2(run.left), f2(run.right), run.params_ms);
    }
}

/// Row 3: a closed loop of 5 drags (each from the last drag's result) with `moved_to`; the turn left over at the start
/// point (radians, about the normal there).
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_composition() {
    println!("| fixture | loop radius | angle left over (rad) | (deg) |");
    println!("|---|---|---|---|");
    for (name, raw) in [
        ("control uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0)),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0))),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))),
    ] {
        let model = Model::new(raw, 64);
        for radius in [20.0f32, 40.0] {
            let at = |k: u32| {
                let a = (72.0 * k as f32).to_radians();
                let r = radius.to_radians();
                let d = Vec3::new(r.sin() * a.cos(), r.sin() * a.sin(), r.cos()).normalize();
                cast(&model, &Ray::new(d * 5.0, -d)).expect("a hit")
            };
            let first = at(0);
            let p0 = wrapped(first.position, first.normal, Vec3::Y, Vec2::new(0.4, 0.2));
            let mut p = p0;
            for k in 1..=5 {
                let h = at(k % 5);
                p = p.moved_to(h.position, h.normal);
            }
            let (u0, u5, n) = (p0.axes().1, p.axes().1, first.normal);
            let left = u0.cross(u5).dot(n).atan2(u0.dot(u5));
            println!("| {name} | {radius} deg | {left:.5} | {:.3} |", left.to_degrees());
        }
    }
}

/// The picture's row direction on the screen at stamp-local `(x, y)`: from `(x, y)` to `(x + 0.05 hw, y)`.
fn row_dir(model: &Model, w: &WrapParam, hw: f32, x: f32, y: f32, cam: &Cam) -> Option<f32> {
    let a = w.surface_of(&model.mesh, Vec2::new(x, y))?;
    let b = w.surface_of(&model.mesh, Vec2::new(x + 0.05 * hw, y))?;
    screen_dir(b.position - a.position, cam)
}

/// Row 4: the picture's centre on a coarse vertex, seen along the vertex's direction: the rows left of the centre
/// (at -0.5 hw) against right of it (+0.45 hw), on the centre row and half way up; degrees.
pub(crate) fn coarse_vertex_rows(raw: RawMesh, towards: Vec3, rule_layout: Option<&ModelLayout>) -> (f32, f32, Vec3) {
    let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let model = Model::new(raw, 64);
    let cam = Cam::looking(-v.normalize(), Vec3::Y);
    let hit = cast(&model, &cam.ray_through(v, 5.0)).expect("a hit");
    let half = Vec2::new(0.4, 0.2);
    let p = wrapped(hit.position, hit.normal, cam.up, half);
    let w = match rule_layout {
        Some(f) => f(&model, &p),
        None => model.param(&cells(), &p),
    }
    .expect("a parameterization");
    let diff = |y: f32| -> f32 {
        match (row_dir(&model, &w, half.x, -0.5 * half.x, y, &cam), row_dir(&model, &w, half.x, 0.45 * half.x, y, &cam)) {
            (Some(l), Some(r)) => wrap_deg(r - l).abs(),
            _ => f32::NAN,
        }
    };
    (diff(0.0), diff(0.5 * half.y), v)
}

#[test]
#[ignore = "E0 measurement"]
fn measure_e0_coarse_vertex() {
    println!("| fixture | rows left vs right, centre row (deg) | half way up (deg) | vertex |");
    println!("|---|---|---|---|");
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    for (name, raw) in [
        ("icosphere (smooth)", samples::bumpy_sphere(1, 0, 0.0)),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))),
        ("uv_sphere(8, 6) (smooth)", samples::uv_sphere(8, 6, 1.0)),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0))),
    ] {
        let (c, u, v) = coarse_vertex_rows(raw, towards, None);
        // The control: the fine ball seen from the same direction.
        let (cc, cu, _) = coarse_vertex_rows(samples::uv_sphere(64, 32, 1.0), v.normalize(), None);
        println!("| {name} | {c:.2} (control {cc:.2}) | {u:.2} (control {cu:.2}) | {v:.3} |");
    }
}

/// Where the cursor points on a dome with a rod (ring rows).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Aim {
    Tip,
    Side,
    Beside,
}

/// The legacy placement of a ring picture (half 0.35) with the cursor at `aim` on `dome_antenna_with(kind, r, h)`:
/// the tip from straight above, the side 0.15 up the rod from a 45-degree view, beside the rod (0.25 hw from the axis)
/// from above; the frame as the Stamp tool makes it (`from_surface(hit, camera up)`). `None` for a case the variant
/// does not have (no rod).
pub(crate) fn ring_placement(model: &Model, kind: Antenna, r: f32, h: f32, aim: Aim, jump: bool) -> Option<(Projector, Hit, Cam)> {
    ring_placement_at(model, kind, r, h, aim, jump, 0.35)
}

/// `ring_placement` with the picture's half size `half` (hand test 27: smaller pictures).
pub(crate) fn ring_placement_at(model: &Model, kind: Antenna, r: f32, h: f32, aim: Aim, jump: bool, half: f32) -> Option<(Projector, Hit, Cam)> {
    let half = Vec2::splat(half);
    let foot = (1.0 - r * r).sqrt();
    let (cam, at) = match aim {
        Aim::Tip => (Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z), Vec3::new(0.0, if kind == Antenna::None { 1.0 } else { foot + h }, 0.0)),
        Aim::Side if kind == Antenna::None => return None,
        Aim::Side => (Cam::looking(Vec3::new(-1.0, -1.0, 0.0), Vec3::Y), Vec3::new(r, foot + 0.15, 0.0)),
        Aim::Beside => {
            let x = 0.25 * half.x;
            (Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z), Vec3::new(x, (1.0 - x * x).sqrt(), 0.0))
        }
    };
    let hit = cast(model, &cam.ray_through(at, 5.0))?;
    let mut p = wrapped(hit.position, hit.normal, cam.up, half);
    p.wrap = WrapOptions { jump_gaps: jump, overlap: false };
    Some((p, hit, cam))
}

/// The share of a 32 x 32 grid of picture points (cell centres) whose surface point lies on the dome (not the rod).
pub(crate) fn dome_coverage(mesh: &MeshData, w: &WrapParam, half: Vec2, r: f32) -> f64 {
    let mut n = 0;
    for j in 0..32 {
        for i in 0..32 {
            let q = Vec2::new(-half.x + (2 * i + 1) as f32 * half.x / 32.0, -half.y + (2 * j + 1) as f32 * half.y / 32.0);
            if w.surface_of(mesh, q).is_some_and(|sp| !on_rod(mesh, sp.tri, r)) {
                n += 1;
            }
        }
    }
    n as f64 / 1024.0
}

pub(crate) fn ring_src() -> PremulMips {
    PremulMips::build(&samples::ring_picture(256))
}

/// Row 5: rings on the dome with the legacy layout.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_rings() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let none = Model::new(samples::dome_antenna_with(Antenna::None, r, h), 1024);
    // The document helpers (`ring_stats_doc`, `surface_angle_doc`) against the parameterization's on one case.
    {
        let raw = samples::dome_antenna_with(Antenna::Welded, r, h);
        let model = Model::new(raw.clone(), 1024);
        let (p, _, cam) = ring_placement(&model, Antenna::Welded, r, h, Aim::Beside, false).expect("a placement");
        let (mut doc, id) = crate::wrap_tests::doc_with_stamp(raw, 1024, p);
        doc.ensure_wrap_param(id).expect("a parameterization");
        let w = model.param(&cells(), &p).expect("a parameterization");
        let (a, b) = (ring_stats_doc(&doc, id, 0.8, r), ring_stats(&model.mesh, &w, 0.35, 0.8, r));
        let (c, d) = (surface_angle_doc(&doc, id, Vec2::ZERO, &cam), surface_angle(&model.mesh, &w, 0.35, Vec2::ZERO, &cam));
        println!("document helpers (Welded, beside, cells picture): ring 0.8 roundness {:.4} / param {:.4}; centre angle {c:?} / param {d:?}", a.roundness, b.roundness);
    }
    println!("| variant | Jump | aim | hit normal vs +Y (deg) | roundness 0.5 / 0.8 | mean 0.5 / 0.8 (rad) | None 0.5 / 0.8 | on rod 0.5 / 0.8 | centre off / hw (0.8) | seams | dome coverage | layout diff vs dome-only p95 / max (hw) | lost_cut | covered | relaxed |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for kind in [Antenna::None, Antenna::Welded, Antenna::Separate, Antenna::SeparateInHole] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 1024);
        for jump in [false, true] {
            for aim in [Aim::Tip, Aim::Side, Aim::Beside] {
                let Some((p, hit, _)) = ring_placement(&model, kind, r, h, aim, jump) else { continue };
                let Some(w) = model.param(&src, &p) else {
                    println!("| {kind:?} | {jump} | {aim:?} | - | no parameterization |");
                    continue;
                };
                let s = w.stats();
                let (a, b) = (ring_stats(&model.mesh, &w, 0.35, 0.5, r), ring_stats(&model.mesh, &w, 0.35, 0.8, r));
                let cov = dome_coverage(&model.mesh, &w, p.half_size, r);
                let base = none.param(&src, &p).expect("dome-only");
                let (p95, max, _) = dome_layout_diff(&model.mesh, &w, &none.mesh, &base, r, 0.35);
                println!(
                    "| {kind:?} | {} | {aim:?} | {:.1} | {:.3} / {:.3} | {:.4} / {:.4} | {} / {} | {} / {} | {:.3} | {} | {:.3} | {:.3} / {:.3} | {:.4} | {:.3} | {} |",
                    if jump { "on" } else { "off" },
                    hit.normal.angle_between(Vec3::Y).to_degrees(),
                    a.roundness,
                    b.roundness,
                    a.mean,
                    b.mean,
                    a.none,
                    b.none,
                    a.on_rod,
                    b.on_rod,
                    b.centre_off,
                    s.seams,
                    cov,
                    p95,
                    max,
                    s.lost_cut,
                    s.covered,
                    s.relaxed
                );
            }
        }
    }
}

/// S3's old-path rows: the legacy layout with the centre beside the welded rod (lost_cut, the bare slit) and the rod's
/// ink under the owner test, for two rod heights and two distances from the axis.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_legacy_beside() {
    let ink_src = cells();
    let r = 0.04f32;
    let half = Vec2::splat(0.35);
    println!("| h / r | beside (hw from the axis) | Jump | lost_cut | seams | rod texels under the picture | inked | share |");
    println!("|---|---|---|---|---|---|---|---|");
    for h in [0.3f32, 1.0] {
        let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 1024);
        for d in [0.15f32, 0.25] {
            for jump in [false, true] {
                let x = d * half.x;
                let q = Vec3::new(x, (1.0 - x * x).sqrt(), 0.0);
                let mut p = wrapped(q, q, Vec3::NEG_Z, half);
                p.wrap = WrapOptions { jump_gaps: jump, overlap: false };
                let w = model.param(&ink_src, &p).expect("a parameterization");
                let image = &model.bake(&w, &ink_src, &p, BakeQuality::Full)[0];
                let (under, inked) = rod_ink(&model, &w, image, half, r);
                let s = w.stats();
                println!("| {:.1} | {d} | {} | {:.4} | {} | {under} | {inked} | {:.3} |", h / r, if jump { "on" } else { "off" }, s.lost_cut, s.seams, inked as f64 / under.max(1) as f64);
            }
        }
    }
}

/// The best of five legacy parameterizations of `p` (milliseconds; the welded graph built per call, as `Model::param`).
fn best_of_five(model: &Model, src: &PremulMips, p: &Projector) -> f64 {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            let _ = model.param(src, p);
            t.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::INFINITY, f64::min)
}

/// The best of `n` runs of `f`, microseconds.
fn best_us(n: u32, mut f: impl FnMut()) -> f64 {
    (0..n)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e6
        })
        .fold(f64::INFINITY, f64::min)
}

/// Row 6: legacy parameterization times and the cost of the probe's 19 rays (run serially on an idle machine; WA7 and
/// check_a's sets have their own ignored perf tests).
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_times() {
    println!("| fixture | legacy parameterization, best of 5 (ms) | triangles |");
    println!("|---|---|---|");
    for case in drag_cases() {
        let (_, model, _, start) = old_drag(&case);
        println!("| {} (drag start) | {:.2} | {} |", case.name, best_of_five(&model, &cells(), &start), model.mesh.tri_count());
    }
    let src = ring_src();
    for kind in [Antenna::None, Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna(kind), 1024);
        for jump in [false, true] {
            if let Some((p, ..)) = ring_placement(&model, kind, 0.04, 0.3, Aim::Tip, jump) {
                println!("| dome {kind:?} tip, Jump {jump} | {:.2} | {} |", best_of_five(&model, &src, &p), model.mesh.tri_count());
            }
        }
    }
    // 19 rays (the probe) and the whole probe prototype.
    let mut meshes: Vec<(String, MeshData)> = vec![("Sphere sample uv_sphere(64, 32)".to_owned(), mesh_of(samples::uv_sphere(64, 32, 1.0)))];
    let hps = std::env::var("WTE_HIGH_POLY_SPHERE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-assets/shapes/high_poly_sphere.obj"));
    if hps.exists() {
        match crate::import::import_geometry_from_path(&hps, &crate::progress::NoProgress) {
            Ok(m) => meshes.push((format!("high_poly_sphere.obj ({})", hps.display()), m)),
            Err(e) => println!("high_poly_sphere.obj: import failed: {e:?}"),
        }
    } else {
        println!("high_poly_sphere.obj: not present at {} (set WTE_HIGH_POLY_SPHERE)", hps.display());
    }
    println!();
    println!("| mesh | triangles | 19 raycasts, best of 200 (us) | probe prototype, best of 200 (us) |");
    println!("|---|---|---|---|");
    for (name, mesh) in meshes {
        let bvh = Bvh::build(&mesh);
        let c = mesh.bounds.center();
        let d = mesh.diag();
        let cam = Cam::looking(Vec3::new(-0.2, -0.3, -1.0), Vec3::Y);
        let centre = cam.ray_through(c, 2.0 * d);
        let m = 0.1 * d;
        let caster = |r: &Ray| bvh.raycast(&mesh, r, 1e-5 * d, f32::INFINITY, Cull::None);
        let rays: Vec<Ray> = std::iter::once(centre)
            .chain(PROBE_RINGS.iter().flat_map(|&(rho, count, first)| {
                (0..count).map(move |k| {
                    let a = (first + 360.0 * k as f32 / count as f32).to_radians();
                    Ray { origin: centre.origin + (cam.right * a.cos() + cam.up * a.sin()) * rho * m, dir: centre.dir }
                })
            }))
            .collect();
        assert_eq!(rays.len(), 19);
        let rays_us = best_us(200, || {
            let n = rays.iter().filter(|r| caster(r).is_some()).count();
            assert!(n > 0);
        });
        let probe_us = best_us(200, || {
            let _ = probe_proto(&caster, &centre, cam.right, cam.up, m);
        });
        println!("| {name} | {} | {rays_us:.1} | {probe_us:.1} |", mesh.tri_count());
    }
}

/// The probe prototype's numbers: (a) on the faceted ball the step of the probe's normal against the step of the hit
/// normal over 48 positions (S1 `steady_probe_averages_facets`); (b) on the dome + rod the hit normal on the tip and
/// the side and what the probe makes of them (S1 `steady_probe_drops_an_antenna_hit`); (c) the residuals of the
/// facets and of the rod's samples against `PROBE_DEPTH_FLOOR`.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_probe() {
    println!("(a) normal steps over 48 positions (deg)");
    println!("| fixture | hit.normal step max | probe normal step max | ratio | fallbacks | centre dropped | facet residual max / m | depth floor was the limit | dead band taken (normal == hit.normal) | probe normal vs hit.normal max (deg) |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for case in drag_cases().into_iter().filter(|c| !c.name.contains("cube")) {
        let model = Model::new(case.raw.clone(), 64);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let caster = |r: &Ray| cast(&model, r);
        let m = case.half.x.abs().min(case.half.y.abs());
        let (mut hs, mut ps, mut fb, mut dropped, mut res, mut floor) = (0.0f32, 0.0f32, 0, 0, 0.0f64, 0);
        let (mut band, mut off) = (0, 0.0f32);
        let mut last: Option<(Vec3, Vec3)> = None;
        for (ray, hit) in &hits {
            let pr = probe_proto(&caster, ray, case.cam.right, case.cam.up, m).expect("a probe");
            fb += usize::from(pr.fallback);
            dropped += usize::from(pr.centre_dropped);
            floor += usize::from(pr.floor_won);
            band += usize::from(pr.normal == hit.normal);
            off = off.max(pr.normal.angle_between(hit.normal).to_degrees());
            res = pr.residual.iter().filter(|v| v.is_finite()).fold(res, |a, v| a.max(v.abs()));
            if let Some((hn, pn)) = last {
                hs = hs.max(hn.angle_between(hit.normal).to_degrees());
                ps = ps.max(pn.angle_between(pr.normal).to_degrees());
            }
            last = Some((hit.normal, pr.normal));
        }
        println!("| {} | {hs:.2} | {ps:.2} | {:.3} | {fb} | {dropped} | {res:.3} | {floor} of 48 | {band} of 48 | {off:.2} |", case.name, ps / hs.max(1e-6));
    }
    // The smooth ball seen head-on at 64 points (plan S1 `steady_probe_on_a_smooth_ball_is_the_hit`).
    {
        let model = Model::new(samples::uv_sphere(64, 32, 1.0), 64);
        let caster = |r: &Ray| cast(&model, r);
        let (mut band, mut off) = (0, 0.0f32);
        for k in 0..64 {
            let a = std::f32::consts::TAU * k as f32 / 64.0;
            let d = Vec3::new(a.cos() * 0.8, 0.35 * (3.0 * a).sin(), a.sin() * 0.8).normalize();
            let cam = Cam::looking(-d, Vec3::Y);
            let ray = cam.ray_through(d, 5.0);
            let hit = cast(&model, &ray).expect("a hit");
            let pr = probe_proto(&caster, &ray, cam.right, cam.up, 0.2).expect("a probe");
            band += usize::from(pr.normal == hit.normal && pr.origin == hit.position);
            off = off.max(pr.normal.angle_between(hit.normal).to_degrees());
        }
        println!("| control uv_sphere(64, 32), 64 points seen head-on | - | - | - | - | - | - | - | {band} of 64 | {off:.2} |");
    }
    println!();
    println!("(b) dome + rod (r 0.04, h 0.3), picture half 0.35 (m 0.35)");
    println!("| variant | aim, view | hit.normal vs +Y (deg) | probe: centre dropped | normal vs +Y (deg) | origin from the foot / r | kept | centre residual / m | other residuals max / m |");
    println!("|---|---|---|---|---|---|---|---|---|");
    let (r, h) = (0.04f32, 0.3f32);
    let foot = (1.0 - r * r).sqrt();
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 64);
        let caster = |ray: &Ray| cast(&model, ray);
        let views = [
            ("tip, from above", Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z), Vec3::new(0.0, foot + h, 0.0)),
            ("tip, 45 degrees", Cam::looking(Vec3::new(-1.0, -1.0, 0.0), Vec3::Y), Vec3::new(0.0, foot + h, 0.0)),
            ("side 0.15 up, 45 degrees", Cam::looking(Vec3::new(-1.0, -1.0, 0.0), Vec3::Y), Vec3::new(r, foot + 0.15, 0.0)),
            ("side 0.05 up, 45 degrees", Cam::looking(Vec3::new(-1.0, -1.0, 0.0), Vec3::Y), Vec3::new(r, foot + 0.05, 0.0)),
        ];
        for (what, cam, at) in views {
            let ray = cam.ray_through(at, 5.0);
            let hit = cast(&model, &ray).expect("a hit");
            let pr = probe_proto(&caster, &ray, cam.right, cam.up, 0.35).expect("a probe");
            let other = pr.residual.iter().skip(1).filter(|v| v.is_finite()).fold(0.0f64, |a, v| a.max(v.abs()));
            println!(
                "| {kind:?} | {what} | {:.1} | {} | {:.2} | {:.2} | {} | {:.3} | {other:.3} |",
                hit.normal.angle_between(Vec3::Y).to_degrees(),
                pr.centre_dropped,
                pr.normal.angle_between(Vec3::Y).to_degrees(),
                pr.origin.distance(Vec3::new(0.0, foot, 0.0)) / r,
                pr.kept,
                pr.residual[0],
            );
        }
    }
}

/// Each triangle of `raw` split into 4 (edge midpoints, UVs and normals interpolated), `times` times.
pub(crate) fn subdivide(raw: &RawMesh, times: u32) -> RawMesh {
    let mut out = raw.clone();
    for _ in 0..times {
        let mut next = Vec::with_capacity(out.triangles.len() * 4);
        for t in &out.triangles {
            let mid = |a: usize, b: usize| (a, b);
            let p = |(a, b): (usize, usize)| (t.positions[a] + t.positions[b]) * 0.5;
            let uv = |(a, b): (usize, usize)| t.uvs.map(|u| (u[a] + u[b]) * 0.5);
            let n = |(a, b): (usize, usize)| t.normals.map(|n| ((n[a] + n[b]) * 0.5).normalize_or_zero());
            let corner = |k: usize| (k, k);
            let pick = |e: (usize, usize)| if e.0 == e.1 { (t.positions[e.0], t.uvs.map(|u| u[e.0]), t.normals.map(|n| n[e.0])) } else { (p(e), uv(e), n(e)) };
            let (ab, bc, ca) = (mid(0, 1), mid(1, 2), mid(2, 0));
            for tri in [[corner(0), ab, ca], [ab, corner(1), bc], [ca, bc, corner(2)], [ab, bc, ca]] {
                let v = tri.map(pick);
                next.push(crate::mesh::RawTriangle {
                    positions: v.map(|x| x.0),
                    uvs: t.uvs.map(|_| v.map(|x| x.1.unwrap_or_default())),
                    normals: t.normals.map(|_| v.map(|x| x.2.unwrap_or_default())),
                    material: t.material,
                });
            }
        }
        out.triangles = next;
    }
    out
}

/// C6: the base fit (prototype of plan 3.3) on the shapes the plan does not rely on, and on the other fixtures for the
/// record.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_base_fit() {
    println!("| fixture | base_ok | why not | rms / r_f | inlier share | disc share | sigma_h / r_f | nbar vs out (deg) | O* from origin / r_f | fit tris | r_f |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let src = cells();
    let s2 = 0.5f32.sqrt();
    let s3 = (1.0f32 / 3.0).sqrt();
    let mut cases: Vec<(&str, RawMesh, Vec3, Vec3, Vec2)> = vec![
        ("seam_cube face centre", samples::seam_cube(1.5), Vec3::new(0.0, 0.0, 0.75), Vec3::Z, Vec2::new(0.4, 0.2)),
        ("seam_cube edge (centre on the edge)", samples::seam_cube(1.5), Vec3::new(0.75, 0.0, 0.75), Vec3::new(s2, 0.0, s2), Vec2::new(0.4, 0.2)),
        ("seam_cube corner (centre on the corner)", samples::seam_cube(1.5), Vec3::splat(0.75), Vec3::splat(s3), Vec2::new(0.4, 0.2)),
        ("seam_cube corner, picture 0.4 x 0.4", samples::seam_cube(1.5), Vec3::splat(0.75), Vec3::splat(s3), Vec2::new(0.4, 0.4)),
        ("thin tube cylinder(16, 0.05, 2) under a 1.0 x 1.0 picture", samples::cylinder(16, 0.05, 2.0), Vec3::new(0.05, 0.0, 0.0), Vec3::X, Vec2::new(0.5, 0.5)),
        ("seam_cube subdivided 5 times, edge", subdivide(&samples::seam_cube(1.5), 5), Vec3::new(0.75, 0.0, 0.75), Vec3::new(s2, 0.0, s2), Vec2::new(0.4, 0.2)),
        ("seam_cube subdivided 5 times, corner", subdivide(&samples::seam_cube(1.5), 5), Vec3::splat(0.75), Vec3::splat(s3), Vec2::new(0.4, 0.2)),
        ("seam_cube subdivided 5 times, face centre", subdivide(&samples::seam_cube(1.5), 5), Vec3::new(0.0, 0.0, 0.75), Vec3::Z, Vec2::new(0.4, 0.2)),
        ("thin tube cylinder(16, 0.05, 2) subdivided 5 times", subdivide(&samples::cylinder(16, 0.05, 2.0), 5), Vec3::new(0.05, 0.0, 0.0), Vec3::X, Vec2::new(0.5, 0.5)),
        ("cylinder(64, 1, 2) side", samples::cylinder(64, 1.0, 2.0), Vec3::new(1.0, 0.0, 0.0), Vec3::X, Vec2::new(0.5, 0.25)),
        ("uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0), Vec3::Z, Vec3::Z, Vec2::new(0.4, 0.2)),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)), Vec3::new(0.1, 0.1, 0.95), Vec3::Z, Vec2::new(0.4, 0.2)),
        ("rough_field(24, 0.35, 7)", rough_field(24, 0.35, 7), Vec3::new(0.3, 0.2, 0.0), Vec3::Z, Vec2::new(2.0, 1.0)),
        ("riveted_plate(0.02), on a rivet", samples::riveted_plate(0.02), Vec3::new(0.0, 0.0, 0.02), Vec3::Z, Vec2::new(0.3, 0.3)),
    ];
    let (r, h) = (0.04f32, 0.3f32);
    let foot = (1.0 - r * r).sqrt();
    for kind in [Antenna::None, Antenna::Welded, Antenna::Separate] {
        cases.push((
            match kind {
                Antenna::None => "dome None, pole",
                Antenna::Welded => "dome Welded, centre at the foot (axis)",
                _ => "dome Separate, centre at the foot (axis)",
            },
            samples::dome_antenna_with(kind, r, h),
            Vec3::new(0.0, if kind == Antenna::None { 1.0 } else { foot }, 0.0),
            Vec3::Y,
            Vec2::splat(0.35),
        ));
    }
    cases.push(("dome Welded, tip (legacy placement)", samples::dome_antenna_with(Antenna::Welded, r, h), Vec3::new(0.0, foot + h, 0.0), Vec3::Y, Vec2::splat(0.35)));
    cases.push(("dome Welded, side 0.15 up (legacy: out = side normal)", samples::dome_antenna_with(Antenna::Welded, r, h), Vec3::new(r, foot + 0.15, 0.0), Vec3::X, Vec2::splat(0.35)));
    for (name, raw, at, n, half) in cases {
        let model = Model::new(raw, 64);
        // The centre on the surface: cast towards `at` along -n (not for the dome's axis: the ray would hit the rod).
        let hit = if name.contains("(axis)") { (at, n) } else { cast(&model, &Ray::new(at + n * 0.5, -n)).map_or((at, n), |hh| (hh.position, n)) };
        let p = wrapped(hit.0, hit.1, if n.y.abs() > 0.9 { Vec3::NEG_Z } else { Vec3::Y }, half);
        let Some(w) = model.param(&src, &p) else {
            println!("| {name} | - | no parameterization |");
            continue;
        };
        let f = base_fit_proto(&model.mesh, &model.bvh, &p, testkit::reach(&w));
        println!(
            "| {name} | {} | {} | {:.4} | {:.3} | {:.3} | {:.4} | {:.2} | {:.3} | {} | {:.3} |",
            f.ok,
            if f.why.is_empty() { "-" } else { f.why },
            f.rms,
            f.inlier_share,
            f.disc_share,
            f.sigma_h / f.r_f,
            f.nbar.angle_between(p.axes().2.as_dvec3()).to_degrees(),
            f.o_star.distance(p.origin.as_dvec3()) / f.r_f,
            f.fit_tris,
            f.r_f
        );
    }
}

// ----- E0 spike: re-embedding a welded rod through `Patch.pos` -----

/// What the spike's hook did.
#[derive(Clone, Debug, Default)]
pub(crate) struct SpikeReport {
    pub(crate) interior: usize,
    pub(crate) rim: usize,
    pub(crate) sweeps: u32,
    pub(crate) last_move: f64,
    /// Island triangles laid with a non-positive area against their orientation.
    pub(crate) folded: usize,
    pub(crate) anchor: Option<u32>,
}

/// A hook that presses the rod of a welded dome (its vertices within `sel` of the axis) onto the unit sphere: the rim
/// (selected vertices with a neighbour outside the selection) keeps its place; the others get horizontal coordinates
/// from the harmonic system with mean-value weights of the real 3D triangles (plan 3.5 item 5; Gauss-Seidel in
/// position-rank order until the largest move is under `1e-10 r_f` or 2000 sweeps), then `y` on the sphere. The spine's
/// anchor: the patch triangle nearest `origin` on the moved positions (ties within `1e-4 diag`: facing `out` most, then
/// the lowest id), and the closest point on it; with `anchor_off_island` only triangles without a moved vertex count
/// (a variant the spike tries: plan 3.4 step 3 takes any patch triangle).
pub(crate) fn press_rod_hook(sel: f64, r_f: f64, anchor_off_island: bool, report: std::sync::Arc<std::sync::Mutex<SpikeReport>>) -> patch_hook::Hook {
    Box::new(move |e: &mut PatchEdit<'_>| {
        let n = e.pos().len();
        let selected: Vec<bool> = e.pos().iter().map(|p| DVec2::new(p.x, p.z).length() <= sel && p.y > 0.9).collect();
        let mut rim = vec![false; n];
        for c in e.tv() {
            for &a in c {
                for &b in c {
                    if selected[a as usize] && !selected[b as usize] {
                        rim[a as usize] = true;
                    }
                }
            }
        }
        let mut interior: Vec<u32> = (0..n as u32).filter(|&v| selected[v as usize] && !rim[v as usize]).collect();
        interior.sort_by_key(|&v| e.rank()[v as usize]);
        let real: Vec<DVec3> = e.pos().to_vec();
        // Mean-value weights per interior vertex: (neighbour, weight).
        let weights: Vec<Vec<(u32, f64)>> = interior
            .iter()
            .map(|&i| {
                let mut w: Vec<(u32, f64)> = Vec::new();
                for &t in e.vtris(i) {
                    let c = e.tv()[t as usize];
                    let k = c.iter().position(|&v| v == i).unwrap_or(0);
                    let (j, l) = (c[(k + 1) % 3], c[(k + 2) % 3]);
                    let (a, b) = (real[j as usize] - real[i as usize], real[l as usize] - real[i as usize]);
                    let alpha = a.angle_between(b);
                    let t2 = (0.5 * alpha).tan();
                    for (v, d) in [(j, a.length()), (l, b.length())] {
                        if d > 0.0 && t2.is_finite() {
                            match w.iter_mut().find(|e| e.0 == v) {
                                Some(e) => e.1 += t2 / d,
                                None => w.push((v, t2 / d)),
                            }
                        }
                    }
                }
                w.sort_by_key(|e| e.0);
                w
            })
            .collect();
        let mut xz: Vec<DVec2> = real.iter().map(|p| DVec2::new(p.x, p.z)).collect();
        let (mut sweeps, mut last) = (0u32, 0.0f64);
        while sweeps < 2000 {
            sweeps += 1;
            last = 0.0;
            for (k, &i) in interior.iter().enumerate() {
                let (mut s, mut ws) = (DVec2::ZERO, 0.0);
                for &(j, w) in &weights[k] {
                    s += xz[j as usize] * w;
                    ws += w;
                }
                if ws > 0.0 {
                    let to = s / ws;
                    last = last.max(to.distance(xz[i as usize]));
                    xz[i as usize] = to;
                }
            }
            if last < 1e-10 * r_f {
                break;
            }
        }
        let mut is_interior = vec![false; n];
        for &i in &interior {
            is_interior[i as usize] = true;
        }
        let mut folded = 0;
        for c in e.tv() {
            if c.iter().any(|&v| is_interior[v as usize]) {
                let q = c.map(|v| xz[v as usize]);
                // Seen from +Y with x right and z down the screen: counter-clockwise (outward up) is a negative
                // cross product of (x, z) edges.
                let cr = (q[1] - q[0]).perp_dot(q[2] - q[0]);
                if cr >= 0.0 {
                    folded += 1;
                }
            }
        }
        for &i in &interior {
            let q = xz[i as usize];
            e.move_vertex(i, DVec3::new(q.x, (1.0 - q.length_squared()).max(0.0).sqrt(), q.y));
        }
        // The anchor on the moved positions.
        let origin = e.p.origin;
        let out = e.p.axes().2.as_dvec3();
        let tie = 1e-4 * e.mesh.diag() as f64;
        let mut best: Option<(f64, f64, u32, DVec3)> = None;
        for (t, c) in e.tv().iter().enumerate() {
            let g = e.geo()[t];
            if g == DVec3::ZERO || (anchor_off_island && c.iter().any(|&v| is_interior[v as usize])) {
                continue;
            }
            let q = c.map(|v| e.pos()[v as usize].as_vec3());
            let cp = closest_point_on_triangle(origin, q[0], q[1], q[2]);
            let d = cp.distance(origin) as f64;
            let facing = g.dot(out);
            let better = match best {
                None => true,
                Some((bd, bf, bt, _)) => d < bd - tie || ((d - bd).abs() <= tie && (facing > bf || (facing == bf && (t as u32) < bt))),
            };
            if better {
                best = Some((d, facing, t as u32, cp.as_dvec3()));
            }
        }
        let mut r = report.lock().unwrap();
        *r = SpikeReport { interior: interior.len(), rim: rim.iter().filter(|&&b| b).count(), sweeps, last_move: last, folded, anchor: best.map(|b| b.2) };
        best.map(|b| (b.2, b.3))
    })
}

/// The antenna's texels under the picture (owner a rod triangle, not gutter, picture point inside the rectangle) and
/// how many carry ink in `image` (set 0).
fn rod_ink(model: &Model, w: &WrapParam, image: &PixelBuf, half: Vec2, r: f32) -> (usize, usize) {
    let map = &model.maps[0];
    let (mut under, mut inked) = (0, 0);
    for y in 0..map.height {
        for x in 0..map.width {
            let Some((tri, false)) = map.owner(x, y) else { continue };
            if !on_rod(&model.mesh, tri, r) {
                continue;
            }
            let Some(sp) = map.locate(&model.mesh, x, y) else { continue };
            let Some(q) = w.local_of(sp.tri, sp.bary) else { continue };
            if q.x.abs() <= half.x && q.y.abs() <= half.y {
                under += 1;
                inked += usize::from(image.get(x, y)[3] > 0);
            }
        }
    }
    (under, inked)
}

/// The bake's mip level range on the rod's triangles inside the picture (`wrap_bake::layer_jobs`' formula).
fn rod_lods(model: &Model, w: &WrapParam, src: [u32; 2], half: Vec2, r: f32) -> (f32, f32) {
    let layer = w.layers.last().unwrap();
    let map = &model.maps[0];
    let src_px_per_world = (src[0] as f32 / (2.0 * half.x)).max(src[1] as f32 / (2.0 * half.y));
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for (&t, c) in layer.tris.iter().zip(&layer.corners) {
        if !on_rod(&model.mesh, t, r) || !c.iter().any(|q| q[0].abs() <= half.x && q[1].abs() <= half.y) {
            continue;
        }
        let c = c.map(Vec2::from);
        let pos = model.mesh.tri_positions(t);
        let uv = model.mesh.tri_uvs(t).map(|q| q * Vec2::new(map.width as f32, map.height as f32));
        let area_world = 0.5 * (pos[1] - pos[0]).cross(pos[2] - pos[0]).length();
        let area_px = 0.5 * (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs();
        let area_param = 0.5 * (c[1] - c[0]).perp_dot(c[2] - c[0]).abs();
        let stretch = (area_param / area_world).sqrt();
        let lod = (src_px_per_world * (area_world / area_px).sqrt() * stretch).max(1.0).log2();
        lo = lo.min(lod);
        hi = hi.max(lod);
    }
    (lo, hi)
}

/// The spike (plan 5 E0): the welded rod pressed onto the dome through `Patch.pos`, against the dome alone and against
/// the legacy layout; `h / r` 7.5 and 25.
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_spike() {
    let r = 0.04f32;
    let half = Vec2::splat(0.35);
    let ring = ring_src();
    let ink_src = cells();
    let none = Model::new(samples::dome_antenna_with(Antenna::None, r, 0.3), 1024);
    for h in [0.3f32, 1.0] {
        let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 1024);
        for jump in [false, true] {
            // The picture's centre where the steady path puts it: on the axis at the dome (O*), frame along +Y.
            let mut p = wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, half);
            p.wrap = WrapOptions { jump_gaps: jump, overlap: false };
            let base = none.param(&ring, &p).expect("dome-only");
            let (b5, b8) = (ring_stats(&none.mesh, &base, half.x, 0.5, r), ring_stats(&none.mesh, &base, half.x, 0.8, r));
            let report = std::sync::Arc::new(std::sync::Mutex::new(SpikeReport::default()));
            let r_f = 0.9 * testkit::reach(&base)[0].min(testkit::reach(&base)[1]);
            let measure = |hooked: bool, off_island: bool| {
                if hooked {
                    patch_hook::install(press_rod_hook(0.05, r_f, off_island, report.clone()));
                }
                let w = model.param(&ring, &p).expect("a parameterization");
                let mut wi = model.param(&ink_src, &p).expect("a parameterization");
                patch_hook::clear();
                let s = w.stats();
                let (a5, a8) = (ring_stats(&model.mesh, &w, half.x, 0.5, r), ring_stats(&model.mesh, &w, half.x, 0.8, r));
                let (p95, max, nd) = dome_layout_diff(&model.mesh, &w, &none.mesh, &base, r, half.x);
                let image = &model.bake(&wi, &ink_src, &p, BakeQuality::Full)[0];
                let (under, inked) = rod_ink(&model, &wi, image, half, r);
                let lods = rod_lods(&model, &wi, ink_src.size(), half, r);
                for l in &mut wi.layers {
                    l.owner = None;
                }
                let free = &model.bake(&wi, &ink_src, &p, BakeQuality::Full)[0];
                let (under2, inked2) = rod_ink(&model, &wi, free, half, r);
                println!(
                    "| h/r {:.1} | Jump {} | {} | {:.4} / {:.4} | {:.4} / {:.4} | {} / {} | {} / {} | {:.4} / {:.4} ({nd}) | {} {:?} | {} | {} | {} | {:.3} ({inked} of {under}) | {:.3} ({inked2} of {under2}) | {:.2} .. {:.2} | {:.4} |",
                    h / r,
                    if jump { "on" } else { "off" },
                    match (hooked, off_island) {
                        (false, _) => "legacy",
                        (true, false) => "pressed (spike)",
                        (true, true) => "pressed, anchor off the island",
                    },
                    a5.roundness,
                    a8.roundness,
                    a5.mean / b5.mean - 1.0,
                    a8.mean / b8.mean - 1.0,
                    a5.none,
                    a8.none,
                    a5.on_rod,
                    a8.on_rod,
                    p95,
                    max,
                    s.seams,
                    s.seams_by_rule,
                    s.flipped,
                    s.cg_iters,
                    s.relaxed,
                    inked as f64 / under.max(1) as f64,
                    inked2 as f64 / under2.max(1) as f64,
                    lods.0,
                    lods.1,
                    s.lost_cut
                );
            };
            if h == 0.3 && !jump {
                println!(
                    "| h / r | Jump | layout | roundness 0.5 / 0.8 | mean vs dome-only 0.5 / 0.8 | None 0.5 / 0.8 | on rod 0.5 / 0.8 | dome layout diff p95 / max (hw) (vertices) | seams (S1..S5) | flipped | cg iters | relaxed | rod ink, owner test | rod ink, owner test skipped | rod lod min .. max | lost_cut |"
                );
                println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
                println!(
                    "| - | {} | dome-only | {:.4} / {:.4} | 0 / 0 | {} / {} | - | 0 | {} | {} | {} | {} | - | - | - | {:.4} |",
                    if jump { "on" } else { "off" },
                    b5.roundness,
                    b8.roundness,
                    b5.none,
                    b8.none,
                    base.stats().seams,
                    base.stats().flipped,
                    base.stats().cg_iters,
                    base.stats().relaxed,
                    base.stats().lost_cut
                );
            }
            if !jump {
                for off in [0.001f32, 0.01] {
                    let q = Vec3::new(off, (1.0 - off * off).sqrt(), 0.0);
                    let mut p2 = wrapped(q, q, Vec3::NEG_Z, half);
                    p2.wrap = p.wrap;
                    let other = none.param(&ring, &p2).expect("dome-only");
                    let (p95, max, _) = dome_layout_diff(&none.mesh, &other, &none.mesh, &base, r, half.x);
                    let o8 = ring_stats(&none.mesh, &other, half.x, 0.8, r);
                    println!("dome-only, centre {off} off the axis against on it: layout diff p95 {p95:.4} / max {max:.4} hw (includes the {off} shift); roundness 0.8 {:.4}", o8.roundness);
                }
            }
            measure(false, false);
            measure(true, false);
            let k = report.lock().unwrap().clone();
            println!(
                "spike hook (h/r {:.1}, Jump {jump}): {} interior vertices moved, {} rim vertices kept, {} sweeps (last move {:.2e}), {} island triangles folded, anchor triangle {:?}",
                h / r,
                k.interior,
                k.rim,
                k.sweeps,
                k.last_move,
                k.folded,
                k.anchor
            );
            measure(true, true);
            let k = report.lock().unwrap().clone();
            println!(
                "spike hook (h/r {:.1}, Jump {jump}): {} interior vertices moved, {} rim vertices kept, {} sweeps (last move {:.2e}), {} island triangles folded, anchor triangle {:?}",
                h / r,
                k.interior,
                k.rim,
                k.sweeps,
                k.last_move,
                k.folded,
                k.anchor
            );
        }
    }
}

/// The spike again on the same dome lathed with 48 (the fixture), 64 and 96 segments, two frame orientations, the plan's
/// anchor rule and the variant with the anchor off the island: the legacy layout of the dome alone at its top changes
/// a lot with the tessellation, and the pressed layout does not follow it (the no-go evidence of e0.md).
#[test]
#[ignore = "E0 measurement"]
fn measure_e0_spike_tessellation() {
    let ring = ring_src();
    let half = Vec2::splat(0.35);
    let r = 0.04f32;
    let span = std::f32::consts::PI / 3.0;
    println!("| segments | frame up | anchor | dome-only roundness 0.8 | pressed roundness 0.8 | mean pressed / dome-only | dome layout diff p95 / max (hw) |");
    println!("|---|---|---|---|---|---|---|");
    for seg in [48u32, 64, 96] {
        let rings: Vec<(f32, f32)> = (0..=27).rev().map(|k| { let t = span * k as f32 / 27.0; (t.sin(), t.cos()) }).collect();
        let foot = (1.0 - r * r).sqrt();
        let mut welded: Vec<(f32, f32)> = rings.iter().copied().filter(|q| q.0 > r + 0.25 * span / 27.0).collect();
        welded.push((r, foot));
        for k in 1..=6 { welded.push((r, foot + 0.05 * k as f32)); }
        welded.push((0.0, foot + 0.3));
        let none = Model::new(samples::lathe(&rings, seg, "Dome"), 1024);
        let model = Model::new(samples::lathe(&welded, seg, "Dome"), 1024);
        for up in [Vec3::NEG_Z, Vec3::new(1.0, 0.0, -1.0).normalize()] {
            let p = wrapped(Vec3::Y, Vec3::Y, up, half);
            let base = none.param(&ring, &p).unwrap();
            let report = std::sync::Arc::new(std::sync::Mutex::new(SpikeReport::default()));
            let r_f = 0.9 * testkit::reach(&base)[0].min(testkit::reach(&base)[1]);
            for off_island in [false, true] {
                patch_hook::install(press_rod_hook(0.05, r_f, off_island, report.clone()));
                let w = model.param(&ring, &p).unwrap();
                patch_hook::clear();
                let (b8, a8) = (ring_stats(&none.mesh, &base, 0.35, 0.8, r), ring_stats(&model.mesh, &w, 0.35, 0.8, r));
                let (p95, max, _) = dome_layout_diff(&model.mesh, &w, &none.mesh, &base, r, 0.35);
                println!("| {seg} | {up:.2} | {} | {:.4} | {:.4} | {:.4} | {p95:.4} / {max:.4} |", if off_island { "off the island" } else { "plan 3.4 step 3" }, b8.roundness, a8.roundness, a8.mean / b8.mean);
            }
        }
    }
}

// ======================================================================================================================
// S1 (STEADY_WRAP_PLAN 5 S1): the screen-locked drag, the footprint probe, the flag, the file, the reuse key.
// ======================================================================================================================

use crate::footprint::{FootprintProbe, probe_detail};
use crate::stamp_bake::LOCK_MIN_FACING;
use crate::testutil::XorShift;

/// The screen direction of `d` at a point seen along the ray direction `v` by the camera `cam` (perspective too: the
/// image-plane motion of the point moved along `d`), radians clockwise from screen up.
pub(crate) fn screen_dir_along(d: Vec3, v: Vec3, cam: &Cam) -> f64 {
    let (d, v, f) = (d.as_dvec3(), v.as_dvec3(), cam.forward.as_dvec3());
    let img = d - v * (d.dot(f) / v.dot(f));
    img.dot(cam.right.as_dvec3()).atan2(img.dot(cam.up.as_dvec3()))
}

/// The lock of a drag as `TransformTool::start` takes it (plan 3.1): the start frame's up seen along the press ray
/// `v0`, as a direction in the camera plane; the right direction when the up points along the view (`true`).
pub(crate) fn lock_of(p: &Projector, v0: Vec3, cam: &Cam) -> (Vec3, bool) {
    let (right, up, _) = p.axes();
    let f = cam.forward;
    let on_screen = |a: Vec3| {
        let w0 = a - v0 * (a.dot(f) / v0.dot(f));
        Vec2::new(w0.dot(cam.right), w0.dot(cam.up))
    };
    let s = on_screen(up);
    let (s, from_right) = if s.length() >= 1e-4 { (s, false) } else { (on_screen(right), true) };
    let s = s.normalize();
    (cam.right * s.x + cam.up * s.y, from_right)
}

/// One locked drag frame (`moved_locked` / `moved_locked_right`).
pub(crate) fn locked(p: &Projector, at: Vec3, n: Vec3, lock: (Vec3, bool), v: Vec3) -> Option<Projector> {
    if lock.1 { p.moved_locked_right(at, n, lock.0, v) } else { p.moved_locked(at, n, lock.0, v) }
}

fn unit_vec(rng: &mut XorShift) -> Vec3 {
    loop {
        let v = Vec3::new(rng.next_f32() * 2.0 - 1.0, rng.next_f32() * 2.0 - 1.0, rng.next_f32() * 2.0 - 1.0);
        if (0.1..=1.0).contains(&v.length()) {
            return v.normalize();
        }
    }
}

/// How far two frames' axes lie apart (the largest of the three chord lengths: the angle in radians for small
/// angles; `angle_between` of nearly equal f32 vectors is not resolved below about 3e-4).
fn frame_gap(a: &Projector, b: &Projector) -> f32 {
    let (ar, au, ao) = a.axes();
    let (br, bu, bo) = b.axes();
    [ar.distance(br), au.distance(bu), ao.distance(bo)].into_iter().fold(0.0f32, f32::max)
}

/// An angle difference wrapped into (-pi, pi].
fn wrap_rad(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// `steady_moved_locked_keeps_the_screen_angle` (plan S1): 1,000 seeded random cameras, start frames, normals and view
/// rays, half of them perspective rays: the new frame shows the start frame's up (or right) at the same screen angle
/// within 1e-4 rad; `None` below `LOCK_MIN_FACING`; at the start point with the start normal the start frame comes
/// back within 1e-6.
#[test]
fn steady_moved_locked_keeps_the_screen_angle() {
    let mut rng = XorShift::new(0x5ead_10c4);
    let (mut nones, mut worst, mut back_worst) = (0, 0.0f64, 0.0f32);
    for i in 0..1000 {
        let f = unit_vec(&mut rng);
        let cam = Cam::looking(f, if f.y.abs() > 0.9 { Vec3::X } else { Vec3::Y });
        let perspective = i % 2 == 1;
        let ray = |rng: &mut XorShift| -> Vec3 {
            if perspective {
                (cam.forward + cam.right * (rng.next_f32() - 0.5) * 1.2 + cam.up * (rng.next_f32() - 0.5) * 1.2).normalize()
            } else {
                cam.forward
            }
        };
        let v0 = ray(&mut rng);
        // A start normal facing the viewer, a start frame turned at random.
        let mut n0 = unit_vec(&mut rng);
        if n0.dot(v0) > -0.2 {
            n0 = (n0 - v0 * (n0.dot(v0) + 0.2 + rng.next_f32() * 0.8)).normalize();
        }
        let pos = Vec3::new(rng.next_f32(), rng.next_f32(), rng.next_f32()) * 4.0 - 2.0;
        let start = wrapped(pos, n0, unit_vec(&mut rng), Vec2::new(0.3, 0.2)).rotated(rng.next_f32() * 6.3);
        let lock = lock_of(&start, v0, &cam);
        assert!(!lock.1, "a facing frame shows its up on the screen");
        let back = locked(&start, start.origin, start.axes().2, lock, v0).expect("the start frame");
        back_worst = back_worst.max(frame_gap(&back, &start));
        assert!(frame_gap(&back, &start) <= 1e-6, "case {i}: the start frame comes back ({})", frame_gap(&back, &start));
        assert_eq!(back.origin, start.origin);
        let want = screen_dir_along(lock.0, cam.forward, &cam);
        for _ in 0..3 {
            let v = ray(&mut rng);
            let n = unit_vec(&mut rng);
            let at = Vec3::new(rng.next_f32(), rng.next_f32(), rng.next_f32()) * 4.0 - 2.0;
            match locked(&start, at, n, lock, v) {
                None => {
                    nones += 1;
                    assert!(v.dot(n).abs() < LOCK_MIN_FACING, "case {i}: no frame at |v.n| {}", v.dot(n).abs());
                }
                Some(q) => {
                    assert!(v.dot(n).abs() >= LOCK_MIN_FACING, "case {i}: a frame below LOCK_MIN_FACING");
                    let (right, up, out) = q.axes();
                    assert!(
                        out.distance(n) < 1e-5 && right.dot(up).abs() < 1e-5 && right.cross(up).distance(out) < 1e-5,
                        "case {i}: an orthonormal right-handed frame on n"
                    );
                    assert_eq!(
                        (q.origin, q.half_size, q.mode, q.wrap, q.steady, q.flip_x),
                        (at, start.half_size, start.mode, start.wrap, start.steady, start.flip_x)
                    );
                    let axis = if lock.1 { right } else { up };
                    let err = wrap_rad(screen_dir_along(axis, v, &cam) - want);
                    worst = worst.max(err.abs());
                    assert!(err.abs() <= 1e-4, "case {i}: screen angle off by {err} rad (perspective {perspective})");
                }
            }
        }
    }
    println!("screen angle worst {worst:.2e} rad, start frame back worst {back_worst:.2e} rad, {nones} edge-on (None)");
    assert!(nones > 20, "the edge-on branch is exercised ({nones} None)");
}

/// The right-locked branch (plan 3.1: the start frame's up along the view ray): a frame whose up is exactly the press
/// ray's direction projected into its surface while that ray grazes the surface gives a screen up of length zero, so
/// the lock takes the right direction; it keeps the right direction's screen angle.
#[test]
fn steady_moved_locked_right_branch() {
    let cam = Cam::looking(Vec3::NEG_Z, Vec3::Y);
    let v0 = cam.forward;
    // The surface contains the view direction: its up is along the view, its right across the screen.
    let n0 = Vec3::X;
    let up = Vec3::NEG_Z;
    let start = Projector { rotation: glam::Quat::from_mat3(&glam::Mat3::from_cols(up.cross(n0), up, n0)).normalize(), ..wrapped(Vec3::ZERO, n0, up, Vec2::splat(0.2)) };
    let lock = lock_of(&start, v0, &cam);
    assert!(lock.1, "the up direction has no screen direction: the right is locked");
    let want = screen_dir_along(lock.0, v0, &cam);
    for n in [Vec3::new(0.3, 0.2, 1.0), Vec3::new(-0.5, 0.1, 0.8), Vec3::new(0.0, -0.7, 0.7)] {
        let q = locked(&start, Vec3::ONE, n, lock, v0).expect("a frame");
        let (right, up, out) = q.axes();
        assert!(out.distance(n.normalize()) < 1e-5 && right.cross(up).distance(out) < 1e-5);
        assert!(wrap_rad(screen_dir_along(right, v0, &cam) - want).abs() <= 1e-4);
    }
}

/// The view rays of a perspective eye through the points of a pentagon of `radius` degrees round +Z on `model`.
fn pentagon_hits(model: &Model, radius: f32, eye: Vec3) -> Vec<(Ray, Hit)> {
    (0..5)
        .map(|k| {
            let a = (72.0 * k as f32).to_radians();
            let r = radius.to_radians();
            let d = Vec3::new(r.sin() * a.cos(), r.sin() * a.sin(), r.cos()).normalize();
            let ray = Ray::new(eye, d - eye);
            let hit = cast(model, &ray).expect("a hit");
            (ray, hit)
        })
        .collect()
}

/// `steady_moved_locked_drags_compose` (plan S1, e0.md: the pentagon of 20 degrees round +Z on `uv_sphere(64, 32)`):
/// five locked drags under one (perspective) camera round a closed loop give the start frame back within 1e-5 rad;
/// the old rule (`moved_to`) leaves at least 2e-2 rad (the loop's spherical excess, 0.2928).
#[test]
fn steady_moved_locked_drags_compose() {
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 64);
    let eye = Vec3::new(0.3, -0.2, 6.0);
    let cam = Cam::looking(-eye, Vec3::Y);
    for radius in [20.0f32, 40.0] {
        let hits = pentagon_hits(&model, radius, eye);
        let first = hits[0].1;
        let p0 = wrapped(first.position, first.normal, Vec3::Y, Vec2::new(0.4, 0.2));
        let (mut new, mut old) = (p0, p0);
        for k in 1..=5 {
            let (from, (ray, h)) = (hits[k - 1].0, hits[k % 5]);
            // One drag: pressed on the stamp (the press ray through its centre), released at the next point.
            let lock = lock_of(&new, from.dir, &cam);
            new = locked(&new, h.position, h.normal, lock, ray.dir).expect("a frame");
            old = old.moved_to(h.position, h.normal);
        }
        let left = |p: &Projector| {
            let (u0, u5, n) = (p0.axes().1, p.axes().1, first.normal);
            u0.cross(u5).dot(n).atan2(u0.dot(u5))
        };
        let (l_new, l_old) = (left(&new), left(&old));
        println!("loop of {radius} degrees: locked {l_new:.2e} rad, moved_to {l_old:.5} rad");
        assert!(l_new.abs() <= 1e-5, "{radius}: the locked drags leave {l_new} rad");
        assert!(frame_gap(&new, &p0) <= 1e-5);
        assert!(l_old.abs() >= 2e-2, "{radius}: the old rule leaves only {l_old} rad");
    }
}

/// `steady_moved_locked_has_no_pole` (plan S1): 360 positions on a circle round the top of the dome and 101 on lines
/// beside and through it, seen from straight above by a perspective eye: every frame is made and the screen angle of
/// the up direction moves by at most 1e-4 rad from one position to the next.
#[test]
fn steady_moved_locked_has_no_pole() {
    let model = Model::new(samples::dome_antenna(Antenna::None), 64);
    let eye = Vec3::new(0.0, 4.0, 0.0);
    let cam = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
    let ray_at = |x: f32, z: f32| Ray::new(eye, Vec3::new(x, 1.0, z) - eye);
    let circle: Vec<(f32, f32)> = (0..=360).map(|k| (k as f32).to_radians()).map(|a| (0.05 * a.cos(), 0.05 * a.sin())).collect();
    let line = |z: f32| -> Vec<(f32, f32)> { (0..=100).map(|k| (-0.1 + 0.002 * k as f32, z)).collect() };
    for (name, points) in [("circle", circle), ("line", line(0.013)), ("line through the pole", line(0.0))] {
        let r0 = ray_at(points[0].0, points[0].1);
        let h0 = cast(&model, &r0).unwrap();
        let start = wrapped(h0.position, h0.normal, Vec3::NEG_Z, Vec2::splat(0.3)).rotated(0.7);
        let lock = lock_of(&start, r0.dir, &cam);
        let (mut last, mut step) = (None::<f64>, 0.0f64);
        for &(x, z) in &points {
            let ray = ray_at(x, z);
            let hit = cast(&model, &ray).expect("a hit");
            let p = locked(&start, hit.position, hit.normal, lock, ray.dir).expect("a frame at every position");
            let a = screen_dir_along(p.axes().1, ray.dir, &cam);
            if let Some(l) = last {
                step = step.max(wrap_rad(a - l).abs());
            }
            last = Some(a);
        }
        println!("{name}: largest step {step:.2e} rad");
        assert!(step <= 1e-4, "{name}: a step of {step} rad");
    }
}

/// `steady_probe_on_a_smooth_ball_is_the_hit` (plan S1, frozen by E0 for head-on views): at 64 points of
/// `uv_sphere(64, 32)` seen head-on the probe gives the hit's normal and position bit for bit (the dead band). The
/// points are E0's turned by 0.37 of a segment: E0's points lie on whole segments, so every view ray runs exactly along
/// a meridian edge of the ball, and at two of them (point 12 among them) `Bvh::raycast` hits neither triangle of the
/// edge (a crack of the ray test) and the centre ray goes through to the far side; the probe then rightly drops that
/// sample (S1: 62 of 64 at E0's points; E0's prototype reported 64).
#[test]
fn steady_probe_on_a_smooth_ball_is_the_hit() {
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 64);
    let caster = |r: &Ray| cast(&model, r);
    for k in 0..64 {
        let a = std::f32::consts::TAU * (k as f32 + 0.37) / 64.0;
        let d = Vec3::new(a.cos() * 0.8, 0.35 * (3.0 * a).sin(), a.sin() * 0.8).normalize();
        let cam = Cam::looking(-d, Vec3::Y);
        let ray = cam.ray_through(d, 5.0);
        let hit = cast(&model, &ray).expect("a hit");
        let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.2).expect("a probe");
        assert!(!pr.fallback && !pr.probe.centre_dropped, "point {k}: {:?}", pr.probe);
        assert_eq!(pr.probe.normal.to_array().map(f32::to_bits), hit.normal.to_array().map(f32::to_bits), "point {k}: the hit normal");
        assert_eq!(pr.probe.origin.to_array().map(f32::to_bits), hit.position.to_array().map(f32::to_bits), "point {k}: the hit position");
    }
}

/// `steady_probe_averages_facets` (plan S1; factor 0.5 frozen by E0): on `faceted(uv_sphere(8, 6))` over the 48
/// positions of E0's drag line the probe's normal steps at most half as far as the hit's normal.
#[test]
fn steady_probe_averages_facets() {
    let case = drag_cases().into_iter().find(|c| c.name == "faceted uv_sphere(8, 6)").unwrap();
    let model = Model::new(case.raw.clone(), 64);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    assert_eq!(hits.len(), 48);
    let caster = |r: &Ray| cast(&model, r);
    let m = case.half.x.abs().min(case.half.y.abs());
    let (mut hs, mut ps, mut last) = (0.0f32, 0.0f32, None::<(Vec3, Vec3)>);
    for (ray, hit) in &hits {
        let pr = probe_detail(&caster, ray, case.cam.right, case.cam.up, m).expect("a probe");
        if let Some((hn, pn)) = last {
            hs = hs.max(hn.angle_between(hit.normal).to_degrees());
            ps = ps.max(pn.angle_between(pr.probe.normal).to_degrees());
        }
        last = Some((hit.normal, pr.probe.normal));
    }
    println!("faceted uv_sphere(8, 6): hit normal step {hs:.2}, probe normal step {ps:.2} degrees, ratio {:.3}", ps / hs);
    assert!(hs > 10.0, "the fixture jumps between facets");
    assert!(ps <= 0.5 * hs, "the probe's normal steps {ps} against the hit's {hs}");
}

/// The views of `steady_probe_drops_an_antenna_hit` on `dome_antenna_with(_, r, h)`: (what, camera, aim point).
pub(crate) fn antenna_views(r: f32, h: f32) -> Vec<(&'static str, Cam, Vec3)> {
    let foot = (1.0 - r * r).sqrt();
    let oblique = Cam::looking(Vec3::new(-1.0, -1.0, 0.0), Vec3::Y);
    vec![
        ("tip, 45 degrees", oblique, Vec3::new(0.0, foot + h, 0.0)),
        ("side 0.15 up, 45 degrees", oblique, Vec3::new(r, foot + 0.15, 0.0)),
        ("side 0.05 up, 45 degrees", oblique, Vec3::new(r, foot + 0.05, 0.0)),
        ("tip, from straight above", Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z), Vec3::new(0.0, foot + h, 0.0)),
        ("tip, 30 degrees", Cam::looking(Vec3::new(-0.5, -0.866, 0.0), Vec3::Y), Vec3::new(0.0, foot + h, 0.0)),
    ]
}

/// `steady_probe_drops_an_antenna_hit` (plan S1, limits frozen by E0: 4.5 degrees, 1.5 r): on the dome with a welded
/// and with a separate rod (r 0.04, h 0.3; picture half 0.35), the cursor on the rod's tip and on its side seen from
/// 45 degrees, and (the main session's addition) on the tip from straight above and from 30 degrees: the centre is
/// dropped, the normal lies within 4.5 degrees of the dome's normal at the rod's foot (+Y) and the origin within
/// 1.5 r of the foot. Old path: the hit's normal on the side is 60 degrees or more off.
#[test]
fn steady_probe_drops_an_antenna_hit() {
    let (r, h) = (0.04f32, 0.3f32);
    let foot = Vec3::new(0.0, (1.0 - r * r).sqrt(), 0.0);
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 64);
        let caster = |ray: &Ray| cast(&model, ray);
        for (what, cam, at) in antenna_views(r, h) {
            let ray = cam.ray_through(at, 5.0);
            let hit = cast(&model, &ray).expect("a hit");
            let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.35).expect("a probe");
            let off = pr.probe.normal.angle_between(Vec3::Y).to_degrees();
            let dist = pr.probe.origin.distance(foot) / r;
            let old = hit.normal.angle_between(Vec3::Y).to_degrees();
            println!(
                "{kind:?} {what}: hit normal {old:.1} off, probe: dropped {}, fallback {}, kept {}, normal {off:.2} off, origin {dist:.2} r from the foot",
                pr.probe.centre_dropped, pr.fallback, pr.probe.kept
            );
            assert!(!pr.fallback && pr.probe.centre_dropped, "{kind:?} {what}: the centre is dropped");
            assert!(off <= 4.5, "{kind:?} {what}: the normal is {off} degrees off the dome's at the foot");
            assert!(dist <= 1.5, "{kind:?} {what}: the origin is {dist} r from the foot");
            if what.starts_with("side") {
                assert!(old >= 60.0, "{kind:?} {what}: the old path's normal is only {old} degrees off");
            }
        }
    }
}

/// A dome with a separate rod as two objects (the dome 0, the rod 1) and the dome alone.
fn dome_and_rod_objects() -> (RawMesh, crate::mesh::RawObjects, RawMesh) {
    let raw = samples::dome_antenna(Antenna::Separate);
    let r = 0.04f32;
    let foot = (1.0f32 - r * r).sqrt();
    let rod = |t: &crate::mesh::RawTriangle| {
        let top = t.positions.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
        t.positions.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * 1.0001) && (top > 1.0 + 1e-4 || top < foot - 0.004)
    };
    let tri_object: Vec<u32> = raw.triangles.iter().map(|t| u32::from(rod(t))).collect();
    assert!(tri_object.contains(&1) && tri_object.contains(&0));
    let dome = RawMesh { triangles: raw.triangles.iter().filter(|t| !rod(t)).cloned().collect(), materials: raw.materials.clone() };
    (raw, crate::mesh::RawObjects { tri_object, names: vec!["Dome".into(), "Rod".into()] }, dome)
}

/// `steady_probe_edge_cases` (plan S1): no hit gives `None`; fewer than 7 hits (a picture hanging over the corner of a
/// plate) and a thin rod alone give the hit itself; a hidden object is not sampled (the probe through `Document`
/// with the rod hidden equals the probe on the dome alone).
#[test]
fn steady_probe_edge_cases() {
    let plate = Model::new(rough_field(2, 0.0, 1), 64);
    let caster = |r: &Ray| cast(&plate, r);
    let cam = Cam::looking(Vec3::NEG_Z, Vec3::Y);
    // No hit.
    assert!(probe_detail(&caster, &cam.ray_through(Vec3::new(3.0, 3.0, 0.0), 5.0), cam.right, cam.up, 0.5).is_none());
    // Hanging over the plate's corner: fewer than 7 samples hit.
    let ray = cam.ray_through(Vec3::new(0.97, 0.96, 0.0), 5.0);
    let hit = cast(&plate, &ray).unwrap();
    let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.5).unwrap();
    assert!(pr.fallback && pr.probe.kept < 7, "kept {}", pr.probe.kept);
    assert_eq!(pr.probe, FootprintProbe { normal: hit.normal, origin: hit.position, kept: pr.probe.kept, centre_dropped: false });
    // A thin rod alone, seen from the side.
    let rod = Model::new(samples::cylinder(16, 0.05, 2.0), 64);
    let caster = |r: &Ray| cast(&rod, r);
    let ray = cam.ray_through(rod.mesh.bounds.center(), 5.0);
    let hit = cast(&rod, &ray).expect("the rod");
    let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.35).unwrap();
    assert!(pr.fallback, "kept {}", pr.probe.kept);
    assert_eq!((pr.probe.normal, pr.probe.origin, pr.probe.centre_dropped), (hit.normal, hit.position, false));
    // Hidden objects: the hidden rod is not there for the probe.
    let (raw, objects, dome) = dome_and_rod_objects();
    let mut doc = crate::testutil::doc_from_raw_objects(raw, &objects, 64);
    let alone = crate::testutil::doc_from_raw(dome, 64);
    let mut seen = 0;
    for (what, cam, at) in antenna_views(0.04, 0.3) {
        // Off the plane z = 0 (a meridian edge of the dome, which the ray test does not hit on either side).
        let ray = cam.ray_through(at + Vec3::new(0.0, 0.0, 0.0031), 5.0);
        let with_rod = doc.footprint_probe(&ray, cam.right, cam.up, 0.35).unwrap();
        doc.set_hidden_objects(&[false, true]).unwrap();
        let hidden = doc.footprint_probe(&ray, cam.right, cam.up, 0.35).unwrap();
        doc.set_hidden_objects(&[false, false]).unwrap();
        let dome_only = alone.footprint_probe(&ray, cam.right, cam.up, 0.35).unwrap();
        assert_eq!(hidden, dome_only, "{what}: the hidden rod is passed through");
        seen += usize::from(with_rod != dome_only);
    }
    assert!(seen >= 4, "the rod changes the probe when it is shown ({seen} views)");
}

/// `steady_probe_is_deterministic` (plan S1): every probe of the drag lines and the rod views, twice, bit for bit.
#[test]
fn steady_probe_is_deterministic() {
    let bits = |p: &FootprintProbe| (p.normal.to_array().map(f32::to_bits), p.origin.to_array().map(f32::to_bits), p.kept, p.centre_dropped);
    let mut n = 0;
    for case in drag_cases() {
        let model = Model::new(case.raw.clone(), 64);
        let caster = |r: &Ray| cast(&model, r);
        let m = case.half.x.abs().min(case.half.y.abs());
        for (ray, _) in drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48) {
            let a = crate::footprint::footprint_probe_by(&caster, &ray, case.cam.right, case.cam.up, m).unwrap();
            let b = crate::footprint::footprint_probe_by(&caster, &ray, case.cam.right, case.cam.up, m).unwrap();
            assert_eq!(bits(&a), bits(&b), "{}", case.name);
            n += 1;
        }
    }
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna(kind), 64);
        let caster = |r: &Ray| cast(&model, r);
        for (_, cam, at) in antenna_views(0.04, 0.3) {
            let ray = cam.ray_through(at, 5.0);
            let a = crate::footprint::footprint_probe_by(&caster, &ray, cam.right, cam.up, 0.35).unwrap();
            let b = crate::footprint::footprint_probe_by(&caster, &ray, cam.right, cam.up, 0.35).unwrap();
            assert_eq!(bits(&a), bits(&b));
            n += 1;
        }
    }
    assert!(n > 300, "{n} probes");
}

/// `steady_required_reader` (plan S1): 4 for a wrapped steady stamp and for a Project stamp that keeps the flag; the
/// other features keep their numbers (1 / 2 / 3 / 4) without it; a saved file says so and carries the flag back.
#[test]
fn steady_required_reader() {
    use crate::project::required_reader;
    use crate::stamp::{Placement, StampSource, SurfaceMode};
    let mut doc = crate::document::Document::sample(crate::SampleKind::Sphere);
    let img = samples::sample_stamp_image(16);
    let png = crate::image_io::encode_png(img.width, img.height, &img.data, crate::image_io::PngLevel::Fast).unwrap();
    let blob = doc.add_image_blob("i.png", std::sync::Arc::from(png)).unwrap();
    let p = Projector::from_surface(Vec3::new(0.0, 0.0, 1.0), Vec3::Z, Vec3::Y, Vec2::splat(0.2), 0.2);
    let id = doc.add_stamp("I", StampSource::Image { blob }, Placement::Projected(p), crate::ids::TextureSetId(0)).unwrap();
    let base = doc.snapshot();
    let with = |f: &dyn Fn(&mut Projector)| {
        let mut snap = base.clone();
        let s = snap.stamps.iter_mut().find(|s| s.id == id).unwrap();
        let Placement::Projected(mut q) = s.placement else { unreachable!() };
        f(&mut q);
        s.placement = Placement::Projected(q);
        snap
    };
    assert_eq!(required_reader(&base), 1, "a projected stamp");
    assert_eq!(required_reader(&with(&|q| q.mode = SurfaceMode::Wrap)), 3, "wrapped, not steady");
    assert_eq!(required_reader(&with(&|q| q.wrap.jump_gaps = true)), 3, "a Wrap option kept on a Project stamp");
    let steady = with(&|q| {
        q.mode = SurfaceMode::Wrap;
        q.steady = true;
    });
    assert_eq!(required_reader(&steady), 4, "a wrapped steady stamp");
    assert_eq!(required_reader(&with(&|q| q.steady = true)), 4, "a Project stamp that keeps the flag");
    // The other features without the flag: a text effect 2, sticker styles 4.
    let mut fx = base.clone();
    let mut spec = crate::text::TextSpec::new("x", doc.default_font());
    spec.fx.slant_deg = 10.0;
    fx.stamps[0].source = StampSource::Text(spec);
    assert_eq!(required_reader(&fx), 2, "a text effect");
    let mut styled = base.clone();
    styled.stamps[0].styles = crate::sticker::style::StylePreset::Outline.styles([16, 16]);
    assert_eq!(required_reader(&styled), 4, "sticker styles");
    // Saved: min_reader_version 4 and the flag back on load.
    let dir = crate::testutil::temp_dir("steady_required_reader");
    let path = dir.join("steady.wtep");
    let options = crate::project::SaveOptions {
        png: crate::image_io::PngLevel::Fast,
        write_flattened: false,
        keep_backup: false,
        now_unix: 1_650_000_000,
        app_version: "steady".to_owned(),
    };
    crate::project::save(&steady, &path, &options, &crate::progress::NoProgress).unwrap();
    let manifest = crate::project::read_manifest(&path).unwrap();
    assert_eq!(manifest.min_reader_version, 4);
    let loaded = crate::project::load(&path, &crate::progress::NoProgress).unwrap().document;
    let Placement::Projected(q) = loaded.stamp(id).unwrap().placement else { panic!("a projected stamp") };
    assert!(q.steady && q.mode == SurfaceMode::Wrap, "the flag comes back");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `steady_is_part_of_the_reuse_key` (plan S1, 1.2 C1): a parameterization made with the flag off does not serve the
/// same placement with it on, and the reverse. S2: on the smooth ball without a feature the steady build is case B, so
/// both lay the same layout (`sphere_check::print_of`), and only the steady one reports a usable base fit.
#[test]
fn steady_is_part_of_the_reuse_key() {
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 256);
    let src = cells();
    let hit = cast(&model, &Cam::looking(Vec3::NEG_Z, Vec3::Y).ray_through(Vec3::new(0.1, 0.2, 0.0), 5.0)).unwrap();
    let off = wrapped(hit.position, hit.normal, Vec3::Y, Vec2::new(0.4, 0.2));
    let on = Projector { steady: true, ..off };
    let (w_off, w_on) = (model.param(&src, &off).unwrap(), model.param(&src, &on).unwrap());
    assert!(w_off.serves(&model.mesh, &off) && !w_off.serves(&model.mesh, &on), "made off, asked on");
    assert!(w_on.serves(&model.mesh, &on) && !w_on.serves(&model.mesh, &off), "made on, asked off");
    assert!(!w_off.steady() && w_on.steady());
    // S3: case B is the legacy collect and anchor, relaxed to convergence as every steady build on a curved surface (S4c's
    // path; smooth over facets lays the ball on the smooth surface).
    let converged = converged_legacy(&model, &src, &off).unwrap();
    let fallback = with_surface("off", false, || model.param(&src, &on)).unwrap();
    assert_eq!(sphere_check::print_of(Some(&converged)), sphere_check::print_of(Some(&fallback)), "case B lays the legacy collect and anchor");
    assert_eq!(fallback.steady_info(), crate::wrap_param::SteadyInfo { base_ok: true, ..Default::default() });
    assert!(w_off.stats().relaxed, "the ball is relaxed");
    assert_eq!(w_off.steady_info(), crate::wrap_param::SteadyInfo::default());
    assert_eq!((w_off.steady_case(), w_on.steady_case()), (None, Some(crate::wrap_param::SteadyCase::B)));
    assert_eq!(w_on.steady_info(), crate::wrap_param::SteadyInfo { base_ok: true, smooth_surface: true, ..Default::default() });
}

/// The probe's numbers on E0's fixtures (build-S1.md): the drag lines (step ratio, centre drops, dead band, the
/// largest angle to the hit normal), the smooth ball seen head-on and obliquely, the rod views and the probe's time.
#[test]
#[ignore = "S1 measurement"]
fn measure_s1_probe() {
    println!("| fixture | hit.normal step max | probe normal step max | ratio | fallbacks | centre dropped | dead band taken | probe vs hit normal max (deg) | origin vs hit max / m |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for case in drag_cases() {
        let model = Model::new(case.raw.clone(), 64);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let caster = |r: &Ray| cast(&model, r);
        let m = case.half.x.abs().min(case.half.y.abs());
        let (mut hs, mut ps, mut fb, mut dropped, mut band, mut off, mut moved) = (0.0f32, 0.0f32, 0, 0, 0, 0.0f32, 0.0f32);
        let mut last: Option<(Vec3, Vec3)> = None;
        for (ray, hit) in &hits {
            let pr = probe_detail(&caster, ray, case.cam.right, case.cam.up, m).expect("a probe");
            fb += usize::from(pr.fallback);
            dropped += usize::from(pr.probe.centre_dropped);
            band += usize::from(pr.probe.normal == hit.normal);
            off = off.max(pr.probe.normal.angle_between(hit.normal).to_degrees());
            moved = moved.max(pr.probe.origin.distance(hit.position) / m);
            if let Some((hn, pn)) = last {
                hs = hs.max(hn.angle_between(hit.normal).to_degrees());
                ps = ps.max(pn.angle_between(pr.probe.normal).to_degrees());
            }
            last = Some((hit.normal, pr.probe.normal));
        }
        println!("| {} | {hs:.2} | {ps:.2} | {:.3} | {fb} | {dropped} of {} | {band} | {off:.2} | {moved:.3} |", case.name, ps / hs.max(1e-6), hits.len());
    }
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 64);
    let caster = |r: &Ray| cast(&model, r);
    for (what, tilt) in [("head-on", 0.0f32), ("20 degrees", 20.0), ("45 degrees", 45.0), ("60 degrees", 60.0)] {
        let (mut band, mut off) = (0, 0.0f32);
        for k in 0..64 {
            let a = std::f32::consts::TAU * k as f32 / 64.0;
            let d = Vec3::new(a.cos() * 0.8, 0.35 * (3.0 * a).sin(), a.sin() * 0.8).normalize();
            let side = d.cross(Vec3::Y).normalize();
            let view = (-d * tilt.to_radians().cos() + side * tilt.to_radians().sin()).normalize();
            let cam = Cam::looking(view, Vec3::Y);
            let ray = cam.ray_through(d, 5.0);
            let hit = cast(&model, &ray).expect("a hit");
            let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.2).expect("a probe");
            band += usize::from(pr.probe.normal == hit.normal && pr.probe.origin == hit.position);
            off = off.max(pr.probe.normal.angle_between(hit.normal).to_degrees());
        }
        println!("control uv_sphere(64, 32), 64 points, view {what} off the normal: dead band {band} of 64, normal off the hit's by {off:.2} degrees at most");
    }
    let (r, h) = (0.04f32, 0.3f32);
    let foot = Vec3::new(0.0, (1.0 - r * r).sqrt(), 0.0);
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 64);
        let caster = |ray: &Ray| cast(&model, ray);
        for (what, cam, at) in antenna_views(r, h) {
            let ray = cam.ray_through(at, 5.0);
            let hit = cast(&model, &ray).expect("a hit");
            let pr = probe_detail(&caster, &ray, cam.right, cam.up, 0.35).expect("a probe");
            let others = pr.residual.iter().skip(1).filter(|v| v.is_finite()).fold(0.0f64, |a, v| a.max(v.abs()));
            println!(
                "| {kind:?} | {what} | hit {:.1} | dropped {} | fallback {} | kept {} | normal {:.2} | origin {:.2} r | centre residual {:.3} m | others {others:.3} m |",
                hit.normal.angle_between(Vec3::Y).to_degrees(),
                pr.probe.centre_dropped,
                pr.fallback,
                pr.probe.kept,
                pr.probe.normal.angle_between(Vec3::Y).to_degrees(),
                pr.probe.origin.distance(foot) / r,
                pr.residual[0],
            );
        }
    }
    // The 19 rays and the whole probe (best of 200, microseconds).
    for (name, raw) in [("Sphere sample uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0)), ("dome + welded rod", samples::dome_antenna(Antenna::Welded))] {
        let model = Model::new(raw, 64);
        let caster = |r: &Ray| cast(&model, r);
        let cam = Cam::looking(Vec3::new(-0.2, -0.3, -1.0), Vec3::Y);
        let c = model.mesh.bounds.center();
        let centre = cam.ray_through(c + Vec3::Y * 0.3, 2.0 * model.mesh.diag());
        let m = 0.1 * model.mesh.diag();
        let us = best_us(200, || {
            let _ = probe_detail(&caster, &centre, cam.right, cam.up, m);
        });
        println!("{name}: probe {us:.1} us ({} rays)", 1 + PROBE_RINGS.iter().map(|r| r.1).sum::<u32>());
    }
}


/// Checker of S1 (check-S1.md, finding 1): the probe gives the same frame on a uniformly scaled model (the origin
/// scaled, the same normal, the same kept and dropped samples), from a dome of radius 1e-3 to one of 1e4 units (a
/// small glTF model in metres, a large one in millimetres). Before the fix the height fit's regularity test mixed the
/// units of its columns and took the plane below m = 2.5e-3 and above about 3,500: the rod's tip at 30 degrees came
/// out 15.6 degrees and 2.1 r off.
#[test]
fn steady_probe_is_scale_invariant() {
    let (r, h) = (0.04f32, 0.3f32);
    let scaled = |raw: &RawMesh, s: f32| RawMesh {
        triangles: raw
            .triangles
            .iter()
            .map(|t| crate::mesh::RawTriangle { positions: t.positions.map(|p| p * s), ..t.clone() })
            .collect(),
        materials: raw.materials.clone(),
    };
    let base = samples::dome_antenna_with(Antenna::Welded, r, h);
    let unit = Model::new(base.clone(), 64);
    let caster = |ray: &Ray| cast(&unit, ray);
    for s in [1e-3f32, 2e-3, 5e-3, 1e-2, 2e-2, 5e-2, 1e3, 1e4] {
        let model = Model::new(scaled(&base, s), 64);
        let caster_s = |ray: &Ray| cast(&model, ray);
        for (what, cam, at) in antenna_views(r, h) {
            let one = probe_detail(&caster, &cam.ray_through(at, 5.0), cam.right, cam.up, 0.35).unwrap().probe;
            let big = probe_detail(&caster_s, &cam.ray_through(at * s, 5.0 * s), cam.right, cam.up, 0.35 * s).unwrap().probe;
            let turn = one.normal.angle_between(big.normal).to_degrees();
            let moved = (big.origin / s).distance(one.origin) / r;
            println!("scale {s}: {what}: kept {} / {}, dropped {} / {}, normal {turn:.3} deg apart, origin {moved:.3} r apart", one.kept, big.kept, one.centre_dropped, big.centre_dropped);
            assert_eq!((one.kept, one.centre_dropped), (big.kept, big.centre_dropped), "scale {s}, {what}");
            assert!(turn <= 0.05 && moved <= 0.05, "scale {s}, {what}: normal {turn} deg, origin {moved} r apart");
        }
    }
}

// ----- S2: the base fit, the growth seed, the steady anchor, the hole offset, the near-square axis -----

use crate::bvh::TriMask;
use crate::wrap_param::base::{self, BaseFit as RealFit};
use crate::wrap_param::{SeedRule, SteadyCase, SteadyInfo, WrapMesh, WrapStats};
use crate::wrap_tests::{SEG, SIDE, compare_cylinder, cylinder_anchor, perimeter};

/// `p` with Steady wrap on.
pub(crate) fn steady(p: Projector) -> Projector {
    Projector { steady: true, ..p }
}

/// The layout's fingerprint: everything of a parameterization but its build time and `SteadyInfo`
/// (`sphere_check::print_of`).
pub(crate) fn layout_print(w: &WrapParam) -> u64 {
    sphere_check::print_of(Some(w))
}

/// The base fit (plan 3.3) of `p` on `model` with the bucketed reach `reach`.
pub(crate) fn fit_of(model: &Model, p: &Projector, reach: [f64; 2]) -> RealFit {
    base::base_fit(&model.mesh, &model.bvh, &WrapMesh::build(&model.mesh), p, reach)
}

fn deg(a: DVec3, b: DVec3) -> f64 {
    a.normalize().dot(b.normalize()).clamp(-1.0, 1.0).acos().to_degrees()
}

/// `steady_base_fit_on_known_surfaces` (plan S2): a plane (also seen from a frame tilted by 20 degrees: the second pass
/// turns onto it) gives its normal to 1e-9 and `sigma_h` at its floor; the unit ball (`uv_sphere(128, 64)`, r_f 0.3, the
/// frame along the normal) gives the sphere's normal at the axis within 0.1 degree and O* within 1e-3 of the sphere on
/// the axis (recorded: a frame 10 degrees off the normal, and the coarser Sphere sample); a rough height field under a
/// picture many quads wide is
/// usable and its `sigma_h` lies within 30 % of the noise's own scale (the same robust estimate of the centroids'
/// heights against the true plane z = 0).
#[test]
fn steady_base_fit_on_known_surfaces() {
    let plane = Model::new(rough_field(24, 0.0, 1), 64);
    let diag = plane.mesh.diag() as f64;
    for tilt in [0.0f32, 20.0] {
        let n = Vec3::new(tilt.to_radians().sin(), 0.0, tilt.to_radians().cos());
        let p = steady(wrapped(Vec3::new(0.3, 0.2, 0.0), n, Vec3::Y, Vec2::new(3.0, 2.0)));
        let f = fit_of(&plane, &p, [3.0, 3.0]);
        println!(
            "plane, frame tilted {tilt}: ok {} ({}), nbar {:?} ({:.2e} off +Z), sigma_h {:.3e} (floor {:.3e}), O* {:?}, fit tris {}",
            f.ok,
            f.why,
            f.nbar(),
            (f.nbar() - DVec3::Z).length(),
            f.sigma_h,
            1e-4 * diag,
            f.o_star,
            f.fit_tris
        );
        assert!(f.ok, "plane: {}", f.why);
        assert!((f.nbar() - DVec3::Z).length() <= 1e-9, "plane: nbar {:?}", f.nbar());
        assert_eq!(f.sigma_h, 1e-4 * diag, "plane: sigma_h at its floor");
        assert!(f.o_star.distance(f.origin) <= 1e-9, "plane: O* {:?} against the origin {:?}", f.o_star, f.origin);
    }
    // The unit ball: `uv_sphere(128, 64)` (its triangles' centroids lie within 4e-4 of the unit sphere; on the Sphere
    // sample `uv_sphere(64, 32)`, also printed, they lie up to 1.6e-3 inside it, more than the limit). O* is compared
    // with the axis cut of the true unit sphere, `nbar` with the true normal there.
    for (segs, asserted) in [(128u32, true), (64, false)] {
        let ball = Model::new(samples::uv_sphere(segs, segs / 2, 1.0), 64);
        for dir in [Vec3::new(0.3, 0.5, 0.8), Vec3::new(-0.7, 0.1, 0.7), Vec3::new(0.0, -0.4, 0.9)] {
            let dir = dir.normalize();
            let hit = cast(&ball, &Ray::new(dir * 3.0, -dir)).expect("the ball");
            let side = dir.cross(Vec3::Y).normalize();
            for tilt in [0.0f32, 10.0] {
                let out = (hit.normal * tilt.to_radians().cos() + side * tilt.to_radians().sin()).normalize();
                let p = steady(wrapped(hit.position, out, Vec3::Y, Vec2::splat(0.3)));
                let f = fit_of(&ball, &p, [1.0 / 3.0, 1.0 / 3.0]);
                let z = f.nbar();
                // |origin + t z| = 1, the root nearest the origin.
                let (o, b) = (f.origin, f.origin.dot(z));
                let t = -b + (b * b - o.length_squared() + 1.0).sqrt();
                let cut = o + z * t;
                let off = deg(z, cut);
                println!(
                    "uv_sphere({segs}, {}) at {dir:.3}, frame tilted {tilt}: ok {} r_f {:.3}, nbar {off:.4} deg off the sphere's normal at the axis, O* {:.2e} from the unit sphere on the axis, fit tris {}",
                    segs / 2,
                    f.ok,
                    f.r_f,
                    f.o_star.distance(cut),
                    f.fit_tris
                );
                assert!(f.ok && (f.r_f - 0.3).abs() < 1e-12, "ball: {}", f.why);
                // The plan's case is the frame along the normal; a tilted frame is recorded (nbar is the first pass's
                // normal at the axis, plan 3.3 step 4: about 0.3 degrees for 10 degrees of tilt, build-S2.md).
                if asserted && tilt == 0.0 {
                    assert!(off <= 0.1, "ball: nbar {off} degrees off");
                    assert!(f.o_star.distance(cut) <= 1e-3, "ball: O* {} from the sphere", f.o_star.distance(cut));
                }
            }
        }
    }
    // The rough field (noise +-0.35 on unit quads) under a 12 x 12 picture: about 180 fit triangles.
    let rough = Model::new(rough_field(24, 0.35, 7), 64);
    let hit = cast(&rough, &Ray::new(Vec3::new(0.3, 0.2, 5.0), Vec3::NEG_Z)).expect("the field");
    let p = steady(wrapped(hit.position, Vec3::Z, Vec3::Y, Vec2::splat(6.0)));
    let f = fit_of(&rough, &p, [6.0, 6.0]);
    let mut truth: Vec<(f64, f64)> = f.near.iter().zip(&f.in_fit).filter(|e| *e.1).map(|(n, _)| ((f.origin + n.c).z.abs(), n.area * n.geo.dot(f.nbar()))).collect();
    let noise = 1.4826 * weighted_median(&mut truth);
    println!(
        "rough field: ok {} ({}), fit tris {}, sigma_h {:.4}, the noise's scale {noise:.4} (ratio {:.3}), rms {:.4} r_f, nbar {:.2} deg off +Z",
        f.ok,
        f.why,
        f.fit_tris,
        f.sigma_h,
        f.sigma_h / noise,
        f.rms,
        deg(f.nbar(), DVec3::Z)
    );
    assert!(f.ok && f.fit_tris >= 100, "rough field: {} ({} fit tris)", f.why, f.fit_tris);
    assert!((f.sigma_h / noise - 1.0).abs() <= 0.3, "rough field: sigma_h {} against the noise's {noise}", f.sigma_h);
}

/// `steady_base_fit_refusals` (plan S2): `base_ok` is false for a rod thinner than 0.2 r_f (one row of tall quads and
/// subdivided), for a picture with under 30 % of its disc on the model (a plate's corner), and for the centre on the
/// rim of a thin sheet (its faces are edge-on: they are not in the fit set). Recorded: the cube edge and corner (the
/// Cube sample: no fit at all, case A; a finely tessellated cube: see the print) and the centre on a plate's straight
/// border, which keeps half the disc (0.5 >= BASE_MIN_DISC: usable; build-S2.md, deviations).
#[test]
fn steady_base_fit_refusals() {
    let src = cells();
    let check = |what: &str, raw: RawMesh, p: Projector, want_ok: Option<bool>| -> RealFit {
        let model = Model::new(raw, 64);
        let w = model.param(&src, &p).expect("a parameterization");
        let f = fit_of(&model, &p, testkit::reach(&w));
        println!(
            "{what}: base_ok {} ({}), r_f {:.3}, fit tris {}, rms {:.4} r_f, inlier share {:.3}, disc share {:.3}, case {:?}",
            f.ok,
            f.why,
            f.r_f,
            f.fit_tris,
            f.rms,
            f.inlier_share,
            f.disc_share,
            w.steady_case()
        );
        assert_eq!(w.steady_info().base_ok, f.ok, "{what}: the build's verdict is the fit's");
        if let Some(ok) = want_ok {
            assert_eq!(f.ok, ok, "{what}");
        }
        if !f.ok {
            // S3: the legacy collect and anchor, relaxed to convergence (the same as the plain legacy layout where the
            // seed is exact).
            let legacy = converged_legacy(&model, &src, &p).unwrap();
            assert_eq!(w.steady_case(), Some(SteadyCase::A), "{what}");
            assert_eq!(layout_print(&w), layout_print(&legacy), "{what}: case A lays the legacy layout");
            if !w.stats().relaxed {
                let plain = model.param(&src, &Projector { steady: false, ..p }).unwrap();
                assert_eq!(layout_print(&w), layout_print(&plain), "{what}: an exact seed is the legacy layout bit for bit");
            }
        }
        f
    };
    for (what, raw) in [("rod r 0.05, one row of quads", samples::cylinder(16, 0.05, 2.0)), ("rod r 0.05, subdivided 4 times", subdivide(&samples::cylinder(16, 0.05, 2.0), 4))] {
        let f = check(what, raw, steady(wrapped(Vec3::new(0.05, 0.0, 0.0), Vec3::X, Vec3::Y, Vec2::splat(0.5))), Some(false));
        assert!(0.05 < 0.2 * f.r_f, "{what}: the rod is not thinner than 0.2 r_f ({})", f.r_f);
    }
    let min_disc = crate::wrap_param::BASE_MIN_DISC;
    let corner = check("plate corner", rough_field(8, 0.0, 1), steady(wrapped(Vec3::new(3.95, 3.95, 0.0), Vec3::Z, Vec3::Y, Vec2::splat(2.0))), Some(false));
    assert!(corner.disc_share < min_disc, "the plate's corner keeps {} of the disc", corner.disc_share);
    let rim = check("thin sheet's rim", subdivide(&samples::thin_slab(0.05), 4), steady(wrapped(Vec3::new(1.0, 0.5, -0.025), Vec3::X, Vec3::Y, Vec2::splat(0.3))), Some(false));
    assert!(rim.disc_share < min_disc || rim.fit_tris < 6, "the rim keeps {} of the disc", rim.disc_share);
    let border = check("plate's straight border", rough_field(8, 0.0, 1), steady(wrapped(Vec3::new(3.999, 0.3, 0.0), Vec3::Z, Vec3::Y, Vec2::splat(2.0))), None);
    assert!((0.4..=0.6).contains(&border.disc_share), "half the disc: {}", border.disc_share);
    let s2 = 0.5f32.sqrt();
    let s3 = (1.0f32 / 3.0).sqrt();
    check("Cube sample, edge", samples::seam_cube(1.5), steady(wrapped(Vec3::new(0.75, 0.0, 0.75), Vec3::new(s2, 0.0, s2), Vec3::Y, Vec2::new(0.4, 0.2))), Some(false));
    check("Cube sample, corner", samples::seam_cube(1.5), steady(wrapped(Vec3::splat(0.75), Vec3::splat(s3), Vec3::Y, Vec2::new(0.4, 0.2))), Some(false));
    check("fine cube, edge", subdivide(&samples::seam_cube(1.5), 5), steady(wrapped(Vec3::new(0.75, 0.0, 0.75), Vec3::new(s2, 0.0, s2), Vec3::Y, Vec2::new(0.4, 0.2))), None);
    check("fine cube, corner", subdivide(&samples::seam_cube(1.5), 5), steady(wrapped(Vec3::splat(0.75), Vec3::splat(s3), Vec3::Y, Vec2::new(0.4, 0.2))), None);
}

/// The S2 fixtures without a feature (plan S2): a plane (`flat_quad`), a flat grid, WA1's cylinder away from and on its
/// seam, WA5's cube edge and corner, the smooth ball `uv_sphere(64, 32)`, a finely tessellated cube's face. Every
/// picture lies outside the near-square band of 3.7.
fn featureless_cases() -> Vec<(&'static str, RawMesh, Projector)> {
    let half_wa1 = Vec2::new((0.45 * perimeter()) as f32, 0.5);
    let (c20, n20, _) = cylinder_anchor(Some(20), 0.1);
    let (cs, ns, _) = cylinder_anchor(None, 0.1);
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    vec![
        ("plane (flat_quad)", samples::flat_quad(), wrapped(Vec3::new(0.4, 0.5, 0.0), Vec3::Z, Vec3::Y, Vec2::new(0.3, 0.2))),
        ("flat grid (bumpy_plate(16, 0))", samples::bumpy_plate(16, 0.0), wrapped(Vec3::new(0.05, -0.02, 0.0), Vec3::Z, Vec3::Y, Vec2::new(0.3, 0.15))),
        ("WA1 cylinder, away from the seam", samples::cylinder(SEG, 1.0, 2.0), wrapped(c20, n20, Vec3::Y, half_wa1)),
        ("WA1 cylinder, on the seam", samples::cylinder(SEG, 1.0, 2.0), wrapped(cs, ns, Vec3::Y, half_wa1)),
        ("WA5 cube edge", samples::seam_cube(1.5), wrapped(Vec3::new(0.35, -0.1, 0.75), Vec3::Z, Vec3::Y, Vec2::new(0.7, 0.3))),
        ("WA5 cube corner", samples::seam_cube(1.5), wrapped(Vec3::new(0.55, 0.55, 0.75), Vec3::Z, Vec3::Y, Vec2::new(0.45, 0.45))),
        ("uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0), wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.4, 0.2))),
        ("fine cube face", subdivide(&samples::seam_cube(1.5), 4), wrapped(Vec3::new(0.1, 0.05, 0.75), Vec3::Z, Vec3::Y, Vec2::new(0.4, 0.25))),
    ]
}

/// `steady_equals_legacy_without_a_feature` (plan S2, before levelling exists): on every featureless fixture the steady
/// build is case A or B and lays the legacy layout bit for bit (Jump small gaps off and on); WA1's truth holds with the
/// flag on (99.9 % of the band's texels within 2 / 255, `Errors::assert_wa1`). S3 (the main session's decision: every
/// steady build on a curved surface is relaxed to convergence): the plane, the flat grid, WA1's cylinder and WA5's
/// cube edge are exact seeds (not relaxed) and stay bit-equal to the plain legacy layout; every fixture is bit-equal to
/// the legacy collect and anchor relaxed the same way (`converged_legacy`), and a relaxed one (the ball) differs from
/// the plain legacy layout only by that.
#[test]
fn steady_equals_legacy_without_a_feature() {
    let src = cells();
    let exact = ["plane (flat_quad)", "flat grid (bumpy_plate(16, 0))", "WA1 cylinder, away from the seam", "WA1 cylinder, on the seam", "WA5 cube edge"];
    for (what, raw, p) in featureless_cases() {
        let model = Model::new(raw, 256);
        for jump in [false, true] {
            let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..p };
            let legacy = model.param(&src, &p).expect("a parameterization");
            let converged = converged_legacy(&model, &src, &p).expect("a parameterization");
            // Smooth over facets: S4c's path (`off`) is bit-equal as before; the production path (`px`) keeps every exact
            // seed (the plane, the grid, the cylinder: developable) and lays the rest on the smooth surface.
            for mode in ["off", "px"] {
                let st = with_surface(mode, false, || model.param(&src, &steady(p))).expect("a parameterization");
                let smooth = st.steady_info().smooth_surface;
                println!("{what}, Jump {jump} [{mode}]: case {:?}, {:?}, relaxed {}", st.steady_case(), st.steady_info(), st.stats().relaxed);
                assert!(matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: case {:?}", st.steady_case());
                if !smooth {
                    assert_eq!(layout_print(&st), layout_print(&converged), "{what}, Jump {jump} [{mode}]: the steady layout differs from the converged legacy one");
                }
                if exact.contains(&what) {
                    assert!(!st.stats().relaxed && !smooth, "{what} [{mode}]: an exact seed");
                    assert_eq!(layout_print(&st), layout_print(&legacy), "{what}, Jump {jump} [{mode}]: the steady layout differs");
                } else if !st.stats().relaxed && !smooth {
                    assert_eq!(layout_print(&st), layout_print(&legacy), "{what}, Jump {jump} [{mode}]: an exact seed differs");
                }
                assert!(mode == "px" || !smooth, "{what}: S4c's path");
                assert_eq!(st.steady_info().anchor_shift, 0.0);
            }
        }
    }
    // WA1's truth with the flag on.
    let model = Model::new(samples::cylinder(SEG, 1.0, 2.0), SIDE);
    let half = Vec2::new((0.45 * perimeter()) as f32, 0.5);
    for (what, face) in [("away from the seam", Some(20)), ("on the seam", None)] {
        let (pos, n, along0) = cylinder_anchor(face, 0.1);
        let p = steady(wrapped(pos, n, Vec3::Y, half));
        let param = model.param(&src, &p).expect("a parameterization");
        let image = &model.bake(&param, &src, &p, BakeQuality::Full)[0];
        let errors = compare_cylinder(&model, image, &src, &p, along0, 0.1);
        println!("WA1 with Steady wrap, {what}: {errors:?}, share {:.5}, case {:?}", errors.share(), param.steady_case());
        errors.assert_wa1(what);
    }
}

/// A ring picture's placements on `dome_antenna_with(kind, r, h)` for S2 (half 0.35, Jump `jump`):
/// - "tip": the old path's (the cursor on the rod's tip from straight above: origin on the tip, out +Y);
/// - "side": the cursor on the rod's side 0.15 up from 45 degrees, the frame's normal the probe's (the dome's at the
///   foot), the origin on the side (a probe that kept its centre: Lg on the rod);
/// - "side, probe": the same cursor through the whole probe (the origin dropped onto the dome: Lg on the dome);
/// - "side, old": the old path's (origin on the side, out the side's normal).
pub(crate) fn s2_placements(model: &Model, kind: Antenna, r: f32, h: f32, jump: bool) -> Vec<(&'static str, Projector)> {
    s2_placements_at(model, kind, r, h, jump, 0.35)
}

/// `s2_placements` with the picture's half size `half_size` (hand test 27).
pub(crate) fn s2_placements_at(model: &Model, kind: Antenna, r: f32, h: f32, jump: bool, half_size: f32) -> Vec<(&'static str, Projector)> {
    let half = Vec2::splat(half_size);
    let opts = WrapOptions { jump_gaps: jump, overlap: false };
    let mut out = Vec::new();
    if let Some((p, _, _)) = ring_placement_at(model, kind, r, h, Aim::Tip, jump, half_size) {
        out.push(("tip", p));
    }
    if let Some((old, hit, cam)) = ring_placement_at(model, kind, r, h, Aim::Side, jump, half_size) {
        let foot = (1.0 - r * r).sqrt();
        let ray = cam.ray_through(Vec3::new(r, foot + 0.15, 0.0), 5.0);
        let probe = crate::footprint::footprint_probe_by(&|ray: &Ray| cast(model, ray), &ray, cam.right, cam.up, half_size).expect("a probe");
        let side = Projector { wrap: opts, ..wrapped(hit.position, probe.normal, cam.up, half) };
        let dropped = Projector { wrap: opts, ..wrapped(probe.origin, probe.normal, cam.up, half) };
        out.push(("side", side));
        out.push(("side, probe", dropped));
        out.push(("side, old", old));
    }
    out
}

/// The dome alone for the dome-and-rod fixtures (plan S2's "dome-only"): the `Separate` model with its rod hidden, so
/// the full dome with the same triangles, the same diagonal and so the same reach buckets as every rod variant (the
/// `None` model is smaller: its diagonal puts the same picture in another reach bucket, build-S2.md).
pub(crate) fn dome_alone(r: f32, h: f32) -> Model {
    let model = Model::new(samples::dome_antenna_with(Antenna::Separate, r, h), 256);
    let hide = TriMask::from_fn(model.mesh.tri_count(), |t| on_rod(&model.mesh, t, r));
    Model { mesh: model.mesh.clone(), bvh: model.bvh.with_hidden(Some(std::sync::Arc::new(hide))), maps: model.maps.clone() }
}

/// `p` moved to O* of its base fit on `model` (`reach` = its parameterization's): the picture centred where the steady
/// build centres it (the rod's foot on the dome).
pub(crate) fn at_o_star(model: &Model, p: &Projector, reach: [f64; 2]) -> Projector {
    Projector { origin: fit_of(model, p, reach).o_star.as_vec3(), ..*p }
}

/// `steady_separate_antenna_still_paints_the_dome` (plan S2; Jump small gaps off): with the centre on the separate
/// rod's tip and on its side the steady build is case D (`steady_anchor`) and lays the picture on the dome: at least
/// 0.95 of the dome coverage of the same stamp on the dome alone (`dome_alone`, centred on O*); through the whole probe
/// (the centre dropped onto the dome) it is case B with the same coverage. Old path (the old placements, legacy
/// layout): the dome gets at most 0.05.
#[test]
fn steady_separate_antenna_still_paints_the_dome() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Separate, r, h), 256);
    let alone = dome_alone(r, h);
    for (what, p) in s2_placements(&model, Antenna::Separate, r, h, false) {
        if what == "side, old" {
            continue;
        }
        let p = steady(p);
        let w = model.param(&src, &p).expect("a parameterization");
        let w0 = alone.param(&src, &at_o_star(&model, &p, testkit::reach(&w))).expect("dome-only");
        let (cov, cov0) = (dome_coverage(&model.mesh, &w, p.half_size, r), dome_coverage(&alone.mesh, &w0, p.half_size, r));
        println!("Separate, Jump off, {what}: case {:?}, {:?}; dome coverage {cov:.4} (dome alone {cov0:.4})", w.steady_case(), w.steady_info());
        let want = if what == "side, probe" { SteadyCase::B } else { SteadyCase::D };
        assert_eq!(w.steady_case(), Some(want), "{what}");
        assert_eq!(w.steady_info().steady_anchor, want == SteadyCase::D, "{what}");
        assert!(cov >= 0.95 * cov0, "{what}: dome coverage {cov} against {cov0}");
    }
    for (what, p) in s2_placements(&model, Antenna::Separate, r, h, false) {
        if what != "tip" && what != "side, old" {
            continue;
        }
        let w = model.param(&src, &p).expect("a parameterization");
        let cov = dome_coverage(&model.mesh, &w, p.half_size, r);
        println!("old path, {what}: dome coverage {cov:.4}");
        assert!(cov <= 0.05, "old path, {what}: dome coverage {cov}");
    }
}

/// `steady_ring_is_round_separate_jump_off` (plan S2): the ring picture with the centre on the separate rod's tip and
/// side (and through the probe): at 0.5 and 0.8 of the half size the ring's roundness is at most the dome alone's +
/// 0.02, its mean radius within 2 % of the dome alone's, no sample off the surface or on the rod, no seam. The dome
/// alone: `dome_alone` centred on O* (the `None` model's numbers are printed too). Old path (the old placements): no
/// ring sample on the dome (off the surface or on the rod: 64 of 64 at both radii).
#[test]
fn steady_ring_is_round_separate_jump_off() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Separate, r, h), 256);
    let alone = dome_alone(r, h);
    let none = Model::new(samples::dome_antenna_with(Antenna::None, r, h), 256);
    for (what, p) in s2_placements(&model, Antenna::Separate, r, h, false) {
        if what == "side, old" {
            continue;
        }
        let p = steady(p);
        let w = model.param(&src, &p).expect("a parameterization");
        let q = at_o_star(&model, &p, testkit::reach(&w));
        let w0 = alone.param(&src, &q).expect("dome-only");
        let wn = none.param(&src, &q).expect("the None model");
        for rho in [0.5f32, 0.8] {
            let (a, b, c) = (ring_stats(&model.mesh, &w, 0.35, rho, r), ring_stats(&alone.mesh, &w0, 0.35, rho, r), ring_stats(&none.mesh, &wn, 0.35, rho, r));
            println!(
                "Separate, Jump off, {what}, ring {rho}: roundness {:.4} (dome alone {:.4}, None model {:.4}), mean {:.4} ({:.4}, {:.4}), none {}, on the rod {}, seams {}",
                a.roundness,
                b.roundness,
                c.roundness,
                a.mean,
                b.mean,
                c.mean,
                a.none,
                a.on_rod,
                w.stats().seams
            );
            assert!(a.roundness <= b.roundness + 0.02, "{what} {rho}: roundness {} against {}", a.roundness, b.roundness);
            assert!((a.mean / b.mean - 1.0).abs() <= 0.02, "{what} {rho}: mean {} against {}", a.mean, b.mean);
            assert!(a.none == 0 && a.on_rod == 0, "{what} {rho}: {a:?}");
        }
        assert_eq!(w.stats().seams, 0, "{what}: seams");
    }
    for (what, p) in s2_placements(&model, Antenna::Separate, r, h, false) {
        if what != "tip" && what != "side, old" {
            continue;
        }
        let w = model.param(&src, &p).expect("a parameterization");
        for rho in [0.5f32, 0.8] {
            let a = ring_stats(&model.mesh, &w, 0.35, rho, r);
            println!("old path, {what}, ring {rho}: none {}, on the rod {}", a.none, a.on_rod);
            assert_eq!(a.none + a.on_rod, 64, "old path, {what} {rho}: a ring sample on the dome");
        }
    }
}

/// A ring of the picture on the unit dome as `ring_stats`, with the radius measured from the +Y axis (the dome's pole)
/// instead of the picture centre's surface point (which lies in the hole on the hole fixture).
pub(crate) fn ring_about_pole(mesh: &MeshData, param: &WrapParam, hw: f32, rho: f32, r: f32) -> Ring {
    ring_about(mesh, param, hw, rho, r, DVec3::Y)
}

/// `ring_about_pole` about the dome's radius through the unit direction `c`: the samples' great-circle distances from
/// `c`, and `centre_off` = their mean position's distance from that radius over `hw`.
pub(crate) fn ring_about(mesh: &MeshData, param: &WrapParam, hw: f32, rho: f32, r: f32, c: DVec3) -> Ring {
    let mut out = Ring::default();
    let (mut lo, mut hi, mut sum, mut n) = (f64::INFINITY, 0.0f64, 0.0f64, 0u32);
    let mut mean_pos = DVec3::ZERO;
    for k in 0..64 {
        let a = std::f32::consts::TAU * k as f32 / 64.0;
        let Some(sp) = param.surface_of(mesh, Vec2::new(a.cos(), a.sin()) * rho * hw) else {
            out.none += 1;
            continue;
        };
        if on_rod(mesh, sp.tri, r) {
            out.on_rod += 1;
        }
        let q = sp.position.as_dvec3();
        let d = q.normalize().dot(c).clamp(-1.0, 1.0).acos();
        lo = lo.min(d);
        hi = hi.max(d);
        sum += d;
        n += 1;
        mean_pos += q;
    }
    if n > 0 {
        out.mean = sum / n as f64;
        out.roundness = (hi - lo) / out.mean.max(1e-12);
        let m = mean_pos / n as f64;
        out.centre_off = (m - c * m.dot(c)).length() / hw as f64;
    }
    out
}

/// `steady_hole_under_the_centre` (plan S2; `SeparateInHole`, Jump small gaps off): the rod stands in a hole of radius
/// 0.05 at the dome's pole. With the centre on its tip (the old frame, and through the probe from straight above: O* on
/// the axis) and on its side (O* 0.1 hw off the axis) the steady build is case D with the hole offset. Limits of the main
/// session's decision of 2026-12-01 (plan 4.1 rule 4; S2's 0.02 / +0.03 were missed, build-S2.md): the ring's centre
/// within 0.04 hw of the stamp's axis (O*) at 0.5 and 0.8, its roundness at most the converged same-mesh dome alone's +
/// 0.05 (both measured about the dome's radius through O*; the dome alone is `dome_alone` centred on O*, relaxed the
/// same way), `anchor_shift` = the distance from O* to the hole's rim within 10 % of the hole's radius. Old path: with
/// the offset switched off (test knob) the centre is at least 0.08 hw (2 x 0.04) off the axis. S3 made it pass: the
/// steady relaxation runs to convergence, the hole the axis runs through is filled for the S5 seam rule, and the
/// offset keeps the reuse key's reach (build-S3.md).
#[test]
fn steady_hole_under_the_centre() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let hole = r + 0.01;
    let model = Model::new(samples::dome_antenna_with(Antenna::SeparateInHole, r, h), 256);
    let alone = dome_alone(r, h);
    let mut placements = s2_placements(&model, Antenna::SeparateInHole, r, h, false);
    {
        let cam = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
        let ray = cam.ray_through(Vec3::new(0.0, 1.3, 0.0), 5.0);
        let probe = crate::footprint::footprint_probe_by(&|ray: &Ray| cast(&model, ray), &ray, cam.right, cam.up, 0.35).expect("a probe");
        placements.push(("tip, probe", wrapped(probe.origin, probe.normal, cam.up, Vec2::splat(0.35))));
    }
    let mut failures: Vec<String> = Vec::new();
    // Smooth over facets: the rings in both paths; the hole offset is S4c's path (`off`).
    for (mode, &(what, p)) in ["px", "off"].into_iter().flat_map(|m| placements.iter().map(move |e| (m, e))) {
        if what == "side, old" {
            continue;
        }
        let what = &format!("{what} [{mode}]");
        let p = steady(p);
        let w = with_surface(mode, false, || model.param(&src, &p)).expect("a parameterization");
        let f = fit_of(&model, &p, testkit::reach(&w));
        let o_off = DVec2::new(f.o_star.x, f.o_star.z).length();
        let w0 = with_surface(mode, false, || alone.param(&src, &Projector { origin: f.o_star.as_vec3(), ..p })).expect("dome-only");
        let info = w.steady_info();
        println!("SeparateInHole, Jump off, {what}: case {:?}, {info:?}, O* {:.4} hw off the axis", w.steady_case(), o_off / 0.35);
        assert_eq!(w.steady_case(), Some(SteadyCase::D), "{what}");
        assert!(mode == "px" || !info.smooth_surface, "{what}");
        let want_shift = hole as f64 - o_off;
        if !info.smooth_surface && (info.anchor_shift as f64 - want_shift).abs() > 0.1 * hole as f64 {
            failures.push(format!("{what}: anchor_shift {} against {want_shift}", info.anchor_shift));
        }
        let on_axis = o_off < 0.01 * 0.35;
        // Rings about the dome's radius through O* (the picture's centre lies in the hole: it has no surface point).
        let c = f.o_star.normalize();
        for rho in [0.5f32, 0.8] {
            let (a, b) = (ring_about(&model.mesh, &w, 0.35, rho, r, c), ring_about(&alone.mesh, &w0, 0.35, rho, r, c));
            let centre = a.centre_off;
            println!(
                "  ring {rho}: centre {centre:.4} hw off O*'s radius (dome alone {:.4}), roundness {:.4} (dome alone {:.4}), mean {:.4} ({:.4}), none {}, on the rod {}",
                b.centre_off,
                a.roundness,
                b.roundness,
                a.mean,
                b.mean,
                a.none,
                a.on_rod
            );
            if centre > 0.04 {
                failures.push(format!("{what} {rho}: the ring's centre is {centre} hw off O*"));
            }
            if a.roundness > b.roundness + 0.05 {
                failures.push(format!("{what} {rho}: roundness {} against {}", a.roundness, b.roundness));
            }
        }
        if on_axis && mode == "off" {
            base::hole_offset_knob::set_off(true);
            let off = with_surface("off", false, || model.param(&src, &p)).expect("a parameterization");
            base::hole_offset_knob::set_off(false);
            let ring = ring_about_pole(&model.mesh, &off, 0.35, 0.8, r);
            println!("  offset switched off: anchor_shift {}, ring centre {:.4} hw off the axis", off.steady_info().anchor_shift, ring.centre_off);
            assert_eq!(off.steady_info().anchor_shift, 0.0);
            assert!(ring.centre_off >= 0.08, "{what}: without the offset the centre is only {} hw off", ring.centre_off);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The hole dome without the rod: `SeparateInHole` with the rod's triangles left out.
fn plain_hole_dome() -> RawMesh {
    let r = 0.04f32;
    let raw = samples::dome_antenna_with(Antenna::SeparateInHole, r, 0.3);
    let rod = |t: &crate::mesh::RawTriangle| t.positions.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * 1.0001);
    RawMesh { triangles: raw.triangles.iter().filter(|t| !rod(t)).cloned().collect(), materials: raw.materials.clone() }
}

/// `steady_plain_hole_is_legacy` (plan S2): a dome with a hole at its pole and no raised part: with the centre in the
/// hole (on the axis, off the surface) and beside it, the steady build is case B and bit-equal to the flag off (S3: to
/// the flag off relaxed to convergence, `converged_legacy`).
#[test]
fn steady_plain_hole_is_legacy() {
    let src = ring_src();
    let model = Model::new(plain_hole_dome(), 256);
    let half = Vec2::splat(0.35);
    let x = 0.1f32;
    let beside = Vec3::new(x, (1.0 - x * x).sqrt(), 0.0);
    for (what, at, n) in [("in the hole", Vec3::Y, Vec3::Y), ("beside it", beside, beside)] {
        for jump in [false, true] {
            let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..wrapped(at, n, Vec3::NEG_Z, half) };
            let legacy = converged_legacy(&model, &src, &p).expect("a parameterization");
            // Smooth over facets lays it on the smooth surface (`px`); S4c's path is the legacy layout.
            for mode in ["off", "px"] {
                let st = with_surface(mode, false, || model.param(&src, &steady(p))).expect("a parameterization");
                println!("plain hole, {what}, Jump {jump} [{mode}]: case {:?}, {:?}", st.steady_case(), st.steady_info());
                assert_eq!(st.steady_case(), Some(SteadyCase::B), "{what}");
                if mode == "off" {
                    assert_eq!(layout_print(&st), layout_print(&legacy), "{what}: the steady layout differs");
                }
            }
        }
    }
}

/// `steady_near_square_keeps_the_spine_axis` (plan S2, 3.7): a steady picture with `hh / hw` 1, 1.01 and 1.2 lays its
/// spine along x, at 1.3 along y; a steady cylinder picture at 1.2 (spine round the cylinder) is still exact (WA1's
/// limits); on the dome the ring's surface points move at most 0.02 hw between 1 and 1.01 (one reach bucket). Old
/// path: the legacy axis flips at 1.01.
#[test]
fn steady_near_square_keeps_the_spine_axis() {
    let src = ring_src();
    let none = Model::new(samples::dome_antenna_with(Antenna::None, 0.04, 0.3), 256);
    let diag = none.mesh.diag() as f64;
    // hw well inside its bucket, so 1.01 x hw stays in it: 90 % of a bucket boundary.
    let hw = (0.9 * diag * 1.25f64.powi(-8) / (1.0 + 2.0 / 256.0)) as f32;
    let x = 0.2f32;
    let at = Vec3::new(x, (1.0 - x * x).sqrt(), 0.0);
    let place = |aspect: f32| wrapped(at, at, Vec3::NEG_Z, Vec2::new(hw, hw * aspect));
    let mut rings: Vec<Vec<Option<Vec3>>> = Vec::new();
    let mut legacy_rings: Vec<Vec<Option<Vec3>>> = Vec::new();
    let ring_of = |w: &WrapParam| -> Vec<Option<Vec3>> {
        (0..64)
            .map(|k| {
                let a = std::f32::consts::TAU * k as f32 / 64.0;
                w.surface_of(&none.mesh, Vec2::new(a.cos(), a.sin()) * 0.8 * hw).map(|s| s.position)
            })
            .collect()
    };
    for aspect in [1.0f32, 1.01, 1.2, 1.3] {
        let p = place(aspect);
        let (legacy, st) = (none.param(&src, &p).unwrap(), none.param(&src, &steady(p)).unwrap());
        println!(
            "aspect {aspect}: steady spine along {}, legacy along {}",
            if testkit::spine_y(&st) { "y" } else { "x" },
            if testkit::spine_y(&legacy) { "y" } else { "x" }
        );
        assert_eq!(testkit::spine_y(&st), aspect > 1.25, "steady, aspect {aspect}");
        assert_eq!(testkit::spine_y(&legacy), aspect > 1.0, "legacy, aspect {aspect}");
        if aspect <= 1.01 {
            rings.push(ring_of(&st));
            legacy_rings.push(ring_of(&legacy));
        }
    }
    let moved = |r: &[Vec<Option<Vec3>>]| r[0].iter().zip(&r[1]).map(|(a, b)| a.zip(*b).map_or(f32::INFINITY, |(a, b)| a.distance(b))).fold(0.0f32, f32::max) / hw;
    let (now, before) = (moved(&rings), moved(&legacy_rings));
    println!("dome: ring samples moved by {now:.5} hw between aspect 1 and 1.01 (legacy {before:.5} hw)");
    assert!(now <= 0.02, "the ring moved by {now} hw");
    // The cylinder picture at 1.2 with its spine round the cylinder: WA1's exactness.
    let model = Model::new(samples::cylinder(SEG, 1.0, 2.0), SIDE);
    let csrc = cells();
    let (pos, n, along0) = cylinder_anchor(Some(20), 0.0);
    let p = steady(wrapped(pos, n, Vec3::Y, Vec2::new(0.7, 0.84)));
    let param = model.param(&csrc, &p).expect("a parameterization");
    assert!(!testkit::spine_y(&param), "the spine runs round the cylinder");
    let image = &model.bake(&param, &csrc, &p, BakeQuality::Full)[0];
    let errors = compare_cylinder(&model, image, &csrc, &p, along0, 0.0);
    println!("cylinder picture 0.7 x 0.84, steady: {errors:?}, share {:.5}, relaxed {}", errors.share(), param.stats().relaxed);
    errors.assert_wa1("steady, aspect 1.2");
}

/// The S2 fixtures with a feature: (name, mesh, steady placement) on the separate rod (tip, side, through the probe;
/// Jump small gaps off and on) and on the hole fixture (the same, Jump off).
fn s2_feature_cases() -> Vec<(String, RawMesh, Projector)> {
    let (r, h) = (0.04f32, 0.3f32);
    let mut out = Vec::new();
    for (kind, jumps) in [(Antenna::Separate, [false, true].as_slice()), (Antenna::SeparateInHole, [false].as_slice())] {
        let raw = samples::dome_antenna_with(kind, r, h);
        let model = Model::new(raw.clone(), 64);
        for &jump in jumps {
            for (what, p) in s2_placements(&model, kind, r, h, jump) {
                if what == "side, old" {
                    continue;
                }
                out.push((format!("{kind:?}, Jump {jump}, {what}"), raw.clone(), steady(p)));
            }
        }
    }
    out
}

/// `steady_reuse_equals_fresh_within_the_bucket` (plan S2; w1's pattern, `wst:234`, with the flag on): on the dome with
/// a separate rod (case D) and on the hole fixture (case D with the hole offset), 5 sizes in one reach bucket reuse the
/// parameterization, and the reused bake, statistics and `SteadyInfo` equal a fresh build's of that size.
#[test]
fn steady_reuse_equals_fresh_within_the_bucket() {
    use crate::document::Commit;
    use crate::history::testkit::doc_state;
    use crate::stamp::Placement;
    let no_time = |s: WrapStats| WrapStats { micros: 0, ..s };
    let cases = s2_feature_cases().into_iter().filter(|c| c.0.contains("Jump false") && (c.0.ends_with("tip") || c.0.ends_with("side")));
    for (what, raw, p) in cases {
        let (doc0, id0) = crate::wrap_tests::doc_with_stamp(raw.clone(), 512, p);
        let (first, _) = doc0.wrap_cache_probe(id0);
        let first = first.expect("a cached parameterization");
        let info0 = doc0.stamp_wrap_steady(id0).expect("steady info");
        println!("{what}: case {:?}, {info0:?}", first.steady_case());
        assert!(info0.steady_anchor, "{what}: case D");
        // The hole offset is S4c's path; the smooth surface centres the picture on the axis by itself.
        if what.starts_with("SeparateInHole") && !info0.smooth_surface {
            assert!(info0.anchor_shift > 0.0, "{what}: the hole offset");
        }
        let mut reused = 0;
        for f in [0.99f32, 1.03, 1.08, 1.15, 1.2] {
            let (mut doc, id) = crate::wrap_tests::doc_with_stamp(raw.clone(), 512, p);
            let (first, _) = doc.wrap_cache_probe(id);
            let first = first.expect("a cached parameterization");
            let scaled = Projector { half_size: p.half_size * f, ..p };
            doc.set_stamp_placement(id, Placement::Projected(scaled), Commit::Final).unwrap();
            let (now, _) = doc.wrap_cache_probe(id);
            assert!(now.is_some_and(|w| std::sync::Arc::ptr_eq(&w, &first)), "{what} x {f}: not reused (out of the bucket)");
            reused += 1;
            let (stats, info) = (doc.stamp_wrap_stats(id).expect("stats"), doc.stamp_wrap_steady(id).expect("info"));
            let bake = doc_state(&mut doc);
            let (mut fresh, fid) = crate::wrap_tests::doc_with_stamp(raw.clone(), 512, scaled);
            assert_eq!(doc_state(&mut fresh).sets, bake.sets, "{what} x {f}: the reused and the fresh parameterization bake differently");
            assert_eq!(no_time(stats), no_time(fresh.stamp_wrap_stats(fid).expect("stats")), "{what} x {f}: other stats");
            assert_eq!(info, fresh.stamp_wrap_steady(fid).expect("info"), "{what} x {f}: other SteadyInfo");
            assert_eq!(info, info0);
        }
        println!("{what}: {reused} sizes reused");
    }
}

/// `steady_serial_equals_parallel` (plan S2; WA9 / WA26's pattern with the flag on): every fixture of S2 (featureless
/// and with a feature, the rough field) gives the same layout, `SteadyInfo` and bakes (Preview and Full) on 1 and 8
/// threads and in a second run.
#[test]
fn steady_serial_equals_parallel() {
    let src = cells();
    let pools: Vec<rayon::ThreadPool> = [1, 8].iter().map(|&n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
    let snap = |model: &Model, p: &Projector, quality: BakeQuality| -> (u64, Vec<Vec<u8>>) {
        let w = model.param(&src, p).expect("a parameterization");
        (steady_fingerprint(&w), model.bake(&w, &src, p, quality).into_iter().map(|b| b.data).collect())
    };
    let mut cases: Vec<(String, RawMesh, Projector)> = featureless_cases().into_iter().map(|(w, r, p)| (w.to_owned(), r, steady(p))).collect();
    cases.extend(s2_feature_cases());
    cases.push(("rough field".to_owned(), rough_field(24, 0.35, 7), steady(wrapped(Vec3::new(0.3, 0.2, 0.0), Vec3::Z, Vec3::Y, Vec2::new(2.0, 1.0)))));
    for (what, raw, p) in cases {
        let model = Model::new(raw, 256);
        for quality in [BakeQuality::Preview, BakeQuality::Full] {
            let a = snap(&model, &p, quality);
            for pool in &pools {
                assert!(pool.install(|| snap(&model, &p, quality)) == a, "{what}, {quality:?}: depends on the thread count");
            }
            assert!(snap(&model, &p, quality) == a, "{what}, {quality:?}: depends on the run");
        }
    }
}

/// `steady_never_sees_a_hidden_object` (plan S2, hard rule 8): the dome with a separate rod, the steady stamp's centre on
/// the rod's tip and side. Shown, the rod makes the build case D. Hidden, the build is case B with no feature found and
/// bit-equal to the legacy build with the rod hidden (the base fit, the islands and the anchor never see it), and no
/// rod triangle is laid. The dome hidden: no dome triangle in the parameterization.
#[test]
fn steady_never_sees_a_hidden_object() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Separate, r, h), 256);
    let with_hidden = |hide: &dyn Fn(TriId) -> bool| Model {
        mesh: model.mesh.clone(),
        bvh: model.bvh.with_hidden(Some(std::sync::Arc::new(TriMask::from_fn(model.mesh.tri_count(), hide)))),
        maps: model.maps.clone(),
    };
    let rod_hidden = with_hidden(&|t| on_rod(&model.mesh, t, r));
    let dome_hidden = with_hidden(&|t| !on_rod(&model.mesh, t, r));
    for (what, p) in s2_placements(&model, Antenna::Separate, r, h, false) {
        if what != "tip" && what != "side" {
            continue;
        }
        let p = steady(p);
        let shown = model.param(&src, &p).expect("a parameterization");
        let hidden = rod_hidden.param(&src, &p).expect("a parameterization");
        let legacy = converged_legacy(&rod_hidden, &src, &p).expect("a parameterization");
        println!(
            "{what}: rod shown: case {:?}, {:?}; rod hidden: case {:?}, {:?}",
            shown.steady_case(),
            shown.steady_info(),
            hidden.steady_case(),
            hidden.steady_info()
        );
        assert_eq!(shown.steady_case(), Some(SteadyCase::D), "{what}: the shown rod");
        assert_eq!(hidden.steady_case(), Some(SteadyCase::B), "{what}: the hidden rod");
        assert_eq!(hidden.steady_info(), SteadyInfo { base_ok: true, smooth_surface: true, ..SteadyInfo::default() }, "{what}: the hidden rod is no feature");
        // S4c's path: the legacy layout.
        let fallback = with_surface("off", false, || rod_hidden.param(&src, &p)).expect("a parameterization");
        assert_eq!(fallback.steady_info(), SteadyInfo { base_ok: true, ..SteadyInfo::default() }, "{what}: S4c's path: the hidden rod is no feature");
        assert_eq!(layout_print(&fallback), layout_print(&legacy), "{what}: the hidden rod");
        for (tris, _) in testkit::layers(&hidden) {
            assert!(tris.iter().all(|&t| !on_rod(&model.mesh, t, r)), "{what}: a hidden rod triangle laid");
        }
        match dome_hidden.param(&src, &p) {
            Some(w) => {
                println!("{what}: dome hidden: case {:?}, {:?}", w.steady_case(), w.steady_info());
                for (tris, _) in testkit::layers(&w) {
                    assert!(tris.iter().all(|&t| on_rod(&model.mesh, t, r)), "{what}: a hidden dome triangle laid");
                }
            }
            None => println!("{what}: dome hidden: no parameterization"),
        }
    }
}

/// `steady_old_side_normal_falls_back` (plan S2): an old stamp ticked steady whose stored `out` is the welded rod's side
/// normal: the base fit fails (its capsule runs along the dome), case A, the legacy layout bit for bit (S3: relaxed to
/// convergence, `converged_legacy`).
#[test]
fn steady_old_side_normal_falls_back() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 256);
    let (old, hit, _) = ring_placement(&model, Antenna::Welded, r, h, Aim::Side, false).expect("the side");
    assert!(hit.normal.angle_between(Vec3::Y).to_degrees() > 80.0);
    for jump in [false, true] {
        let old = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..old };
        let legacy = converged_legacy(&model, &src, &old).expect("a parameterization");
        let st = model.param(&src, &steady(old)).expect("a parameterization");
        let f = fit_of(&model, &steady(old), testkit::reach(&st));
        println!("Welded side, out the side normal, Jump {jump}: case {:?}, base fit {} (rms {:.4} r_f, disc {:.3})", st.steady_case(), f.why, f.rms, f.disc_share);
        assert_eq!(st.steady_case(), Some(SteadyCase::A));
        assert_eq!(layout_print(&st), layout_print(&legacy));
    }
}

/// S2's numbers for build-S2.md: per fixture the case, the base fit and `SteadyInfo`; the build times (best of 5,
/// legacy and steady) on the S2 fixtures; how often a frame was turned by the near-opposite branch of
/// `from_rotation_arc` (plan section 6) over the S2 fixtures and the WA7 set, legacy and steady.
#[test]
#[ignore = "S2 measurement"]
fn measure_s2() {
    let src = cells();
    println!("| fixture | case | base_ok (why) | r_f / L | rms / r_f | inlier | disc | sigma_h / r_f | fit tris | feature / flagged | islands / refused | steady_anchor | anchor_shift | legacy ms | steady ms |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    let mut cases: Vec<(String, RawMesh, Projector)> = featureless_cases().into_iter().map(|(w, r, p)| (w.to_owned(), r, steady(p))).collect();
    cases.extend(s2_feature_cases());
    for kind in [Antenna::Welded] {
        let raw = samples::dome_antenna_with(kind, 0.04, 0.3);
        let model = Model::new(raw.clone(), 64);
        for (what, p) in s2_placements(&model, kind, 0.04, 0.3, false) {
            cases.push((format!("{kind:?}, Jump false, {what}"), raw.clone(), steady(p)));
        }
    }
    cases.push(("rough field 2 x 1".to_owned(), rough_field(24, 0.35, 7), steady(wrapped(Vec3::new(0.3, 0.2, 0.0), Vec3::Z, Vec3::Y, Vec2::new(2.0, 1.0)))));
    cases.push(("faceted uv_sphere(8, 6)".to_owned(), samples::faceted(&samples::uv_sphere(8, 6, 1.0)), steady(wrapped(Vec3::new(0.1, 0.1, 0.99).normalize(), Vec3::Z, Vec3::Y, Vec2::new(0.4, 0.2)))));
    let _ = crate::wrap_param::opposite_arcs::take();
    for (what, raw, p) in &cases {
        let model = Model::new(raw.clone(), 256);
        let Some(w) = model.param(&src, p) else {
            println!("| {what} | no parameterization |");
            continue;
        };
        let f = fit_of(&model, p, testkit::reach(&w));
        let feat = if f.ok { base::features(&f, &WrapMesh::build(&model.mesh), testkit::reach(&w), None) } else { base::Features::default() };
        let i = w.steady_info();
        let best = |q: &Projector| (0..5).map(|_| model.param(&src, q).map_or(f64::NAN, |w| w.stats().micros as f64 / 1e3)).fold(f64::INFINITY, f64::min);
        println!(
            "| {what} | {:?} | {} ({}) | {:.3} / {:.3} | {:.4} | {:.3} | {:.3} | {:.4} | {} | {} / {} | {} / {} | {} | {:.4} | {:.2} | {:.2} |",
            w.steady_case(),
            f.ok,
            if f.why.is_empty() { "-" } else { f.why },
            f.r_f,
            f.len,
            f.rms,
            f.inlier_share,
            f.disc_share,
            f.sigma_h / f.r_f,
            f.fit_tris,
            feat.feature.iter().filter(|&&x| x).count(),
            feat.flagged.iter().filter(|&&x| x).count(),
            i.islands,
            i.refused,
            i.steady_anchor,
            i.anchor_shift,
            best(&Projector { steady: false, ..*p }),
            best(p)
        );
    }
    let (frames, opposite) = crate::wrap_param::opposite_arcs::take();
    println!("near-opposite frame turns over the S2 fixtures (incl. the timing runs): {opposite} of {frames}");
    for steady_on in [false, true] {
        for (_, raw) in crate::wrap_tests::wa7_meshes() {
            let model = Model::new(raw, 64);
            let diag = model.mesh.diag();
            for dir in [Vec3::new(0.3, 0.5, 1.0), Vec3::new(-1.0, 0.2, -0.3)] {
                let (pos, n) = s2_surface_point(&model, dir);
                for scale in [0.01, 0.3, 1.0, 1000.0] {
                    for opts in [WrapOptions::default(), WrapOptions { jump_gaps: true, overlap: true }] {
                        let mut p = wrapped(pos, n, Vec3::Y, Vec2::new(0.5, 0.3) * diag * scale);
                        p.wrap = opts;
                        p.steady = steady_on;
                        let _ = model.param(&src, &p);
                    }
                }
            }
        }
        let (frames, opposite) = crate::wrap_param::opposite_arcs::take();
        println!("near-opposite frame turns over the WA7 set, steady {steady_on}: {opposite} of {frames}");
    }
}

/// A surface point of `model` seen from `dir` (a ray towards the bounds centre), else the centre (WA7's
/// `surface_point`, private to `wrap_tests`).
fn s2_surface_point(model: &Model, dir: Vec3) -> (Vec3, Vec3) {
    let c = model.mesh.bounds.center();
    let d = model.mesh.diag();
    let ray = Ray::new(c + dir.normalize() * d, -dir.normalize());
    match model.bvh.raycast(&model.mesh, &ray, 0.0, f32::INFINITY, Cull::None) {
        Some(hit) => (hit.position, hit.normal),
        None => (c, dir.normalize()),
    }
}

// ----- the perf list of plan 4.2: WA7's meshes and check:A's own meshes (copies of `wrap_tests`' private builders) ---

fn pl_textured(name: &str, triangles: Vec<crate::mesh::RawTriangle>) -> RawMesh {
    RawMesh { triangles, materials: vec![crate::mesh::RawMaterial { name: name.to_owned(), base_color: [0.8, 0.8, 0.8, 1.0], double_sided: false, texture: Some(0) }] }
}

fn pl_tri(positions: [Vec3; 3], uvs: [Vec2; 3]) -> crate::mesh::RawTriangle {
    crate::mesh::RawTriangle { positions, normals: None, uvs: Some(uvs), material: 0 }
}

fn pl_quad(out: &mut Vec<crate::mesh::RawTriangle>, p: [Vec3; 4], island: [f32; 4]) {
    let [u0, u1, v0, v1] = island;
    let uv = [Vec2::new(u0, v1), Vec2::new(u1, v1), Vec2::new(u1, v0), Vec2::new(u0, v0)];
    out.push(pl_tri([p[0], p[1], p[2]], [uv[0], uv[1], uv[2]]));
    out.push(pl_tri([p[0], p[2], p[3]], [uv[0], uv[2], uv[3]]));
}

/// check:A's own meshes (`wrap_tests::check_a_own_run`), rebuilt here.
fn check_a_meshes() -> Vec<(&'static str, RawMesh)> {
    let single = pl_textured("One", vec![pl_tri([Vec3::ZERO, Vec3::X, Vec3::Y], [Vec2::new(0.05, 0.95), Vec2::new(0.95, 0.95), Vec2::new(0.05, 0.05)])]);
    let cone = {
        let seg = 200u32;
        let ring = |i: u32| {
            let a = std::f32::consts::TAU * (i % seg) as f32 / seg as f32;
            (Vec3::new(0.5 * a.cos(), 0.0, -0.5 * a.sin()), Vec2::new(0.5 + 0.45 * a.cos(), 0.5 + 0.45 * a.sin()))
        };
        let tip = (Vec3::Y, Vec2::splat(0.5));
        pl_textured("Cone", (0..seg).map(|i| pl_tri([ring(i).0, ring(i + 1).0, tip.0], [ring(i).1, ring(i + 1).1, tip.1])).collect())
    };
    let book = {
        let mut out = Vec::new();
        for k in 0..3 {
            let a = std::f32::consts::TAU * k as f32 / 3.0;
            let d = Vec3::new(a.cos(), 0.0, a.sin());
            let u0 = k as f32 / 3.0;
            pl_quad(&mut out, [Vec3::ZERO, d, d + Vec3::Y, Vec3::Y], [u0 + 0.01, u0 + 0.32, 0.01, 0.99]);
        }
        pl_textured("Book", out)
    };
    let doubled = {
        let mut base = Vec::new();
        for j in 0..4 {
            for i in 0..4 {
                let (x0, x1, y0, y1) = (i as f32 / 4.0, (i + 1) as f32 / 4.0, j as f32 / 4.0, (j + 1) as f32 / 4.0);
                pl_quad(
                    &mut base,
                    [Vec3::new(x0, y0, 0.0), Vec3::new(x1, y0, 0.0), Vec3::new(x1, y1, 0.0), Vec3::new(x0, y1, 0.0)],
                    [0.02 + 0.96 * x0, 0.02 + 0.96 * x1, 0.02 + 0.96 * (1.0 - y1), 0.02 + 0.96 * (1.0 - y0)],
                );
            }
        }
        let mut out = base.clone();
        out.extend(base.iter().cloned());
        out.extend(base.iter().map(|t| crate::mesh::RawTriangle { positions: [t.positions[0], t.positions[2], t.positions[1]], uvs: t.uvs.map(|u| [u[0], u[2], u[1]]), ..t.clone() }));
        pl_textured("Doubled", out)
    };
    let moebius = {
        let (seg, w) = (96u32, 0.3f32);
        let at0 = |i: u32, j: u32| {
            let u = std::f32::consts::TAU * i as f32 / seg as f32;
            let v = if j == 0 { -w } else { w };
            let r = 1.0 + v * (0.5 * u).cos();
            Vec3::new(r * u.cos(), v * (0.5 * u).sin(), r * u.sin())
        };
        let at = |i: u32, j: u32| if i == seg { at0(0, 1 - j) } else { at0(i, j) };
        let mut out = Vec::new();
        for i in 0..seg {
            let (u0, u1) = (0.02 + 0.96 * i as f32 / seg as f32, 0.02 + 0.96 * (i + 1) as f32 / seg as f32);
            pl_quad(&mut out, [at(i, 0), at(i + 1, 0), at(i + 1, 1), at(i, 1)], [u0, u1, 0.02, 0.98]);
        }
        pl_textured("Moebius", out)
    };
    let torus = {
        let (n, m) = (48u32, 16u32);
        let at = |i: u32, j: u32| {
            let a = std::f32::consts::TAU * (i % n) as f32 / n as f32;
            let b = std::f32::consts::TAU * (j % m) as f32 / m as f32;
            let r = 1.0 + 0.3 * b.cos();
            Vec3::new(r * a.cos(), 0.3 * b.sin(), -r * a.sin())
        };
        let mut out = Vec::new();
        for i in 0..n {
            for j in 0..m {
                let (u0, u1) = (0.02 + 0.96 * i as f32 / n as f32, 0.02 + 0.96 * (i + 1) as f32 / n as f32);
                let (v0, v1) = (0.02 + 0.96 * j as f32 / m as f32, 0.02 + 0.96 * (j + 1) as f32 / m as f32);
                pl_quad(&mut out, [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], [u0, u1, v0, v1]);
            }
        }
        pl_textured("Torus", out)
    };
    let lines = {
        let uv = [Vec2::new(0.1, 0.1), Vec2::new(0.9, 0.1), Vec2::new(0.5, 0.9)];
        let mut out = vec![pl_tri([Vec3::ZERO, Vec3::X, Vec3::new(0.5, 1.0, 0.0)], uv)];
        for k in 0..20 {
            let x = k as f32 * 0.1;
            out.push(pl_tri([Vec3::new(x, 0.0, 0.0), Vec3::new(x + 0.05, 0.0, 0.0), Vec3::new(x + 0.1, 0.0, 0.0)], uv));
            out.push(pl_tri([Vec3::new(x, 1.0, 0.0); 3], uv));
        }
        pl_textured("Lines", out)
    };
    let scaled = |s: f32| {
        let mut raw = samples::seam_cube(1.0);
        for t in &mut raw.triangles {
            t.positions = t.positions.map(|p| p * s);
        }
        raw
    };
    vec![
        ("single triangle", single),
        ("cone fan 200", cone),
        ("book", book),
        ("doubled plate", doubled),
        ("moebius", moebius),
        ("torus", torus),
        ("line soup", lines),
        ("seam_cube x1e4", scaled(1e4)),
        ("seam_cube x1e-4", scaled(1e-4)),
    ]
}

/// The perf list's placements per mesh (WA7's: two surface points, four sizes, two option sets; check:A's: two surface
/// points, a vertex and an edge's middle, four sizes, four option sets), flag off.
fn perf_list() -> Vec<(String, Model, Vec<Projector>)> {
    let mut out = Vec::new();
    for (name, raw) in crate::wrap_tests::wa7_meshes() {
        let model = Model::new(raw, 256);
        let diag = model.mesh.diag();
        let mut ps = Vec::new();
        for dir in [Vec3::new(0.3, 0.5, 1.0), Vec3::new(-1.0, 0.2, -0.3)] {
            let (pos, n) = s2_surface_point(&model, dir);
            for scale in [0.01, 0.3, 1.0, 1000.0] {
                for opts in [WrapOptions::default(), WrapOptions { jump_gaps: true, overlap: true }] {
                    ps.push(Projector { wrap: opts, ..wrapped(pos, n, Vec3::Y, Vec2::new(0.5, 0.3) * diag * scale) });
                }
            }
        }
        out.push((format!("WA7 {name}"), model, ps));
    }
    for (name, raw) in check_a_meshes() {
        let model = Model::new(raw, 256);
        let diag = model.mesh.diag();
        let t0 = model.mesh.tri_positions(0);
        let n0 = model.mesh.geo_normal(0);
        let n0 = if n0.is_finite() && n0 != Vec3::ZERO { n0 } else { Vec3::Z };
        let anchors = [s2_surface_point(&model, Vec3::new(0.3, 0.5, 1.0)), s2_surface_point(&model, Vec3::new(-1.0, 0.2, -0.3)), (t0[0], n0), ((t0[1] + t0[2]) * 0.5, n0)];
        let mut ps = Vec::new();
        for (pos, n) in anchors {
            for scale in [0.05f32, 0.5, 3.0, 50.0] {
                for (gaps, overlap) in [(false, false), (true, false), (false, true), (true, true)] {
                    ps.push(Projector { wrap: WrapOptions { jump_gaps: gaps, overlap }, ..wrapped(pos, n, Vec3::Y, Vec2::new(0.5, 0.3) * diag * scale) });
                }
            }
        }
        out.push((format!("check_a {name}"), model, ps));
    }
    out
}

/// `perf_steady_overhead_within_the_cap` (plan 4.2 as changed by the main session's S3 decision: the user accepted about
/// 2 x the wrap time on curved surfaces for the converged relaxation, the worst case capped at 2.5 x): on every placement
/// of the perf list and of S3's dome fixtures (`s3_dome_timing_cases`, the welded rod among them), each the best of five,
/// interleaved: a steady parameterization whose layout is relaxed takes at most 2.5 x the legacy one + 2 ms, and its
/// relax phase at most 2.5 x the legacy relax phase + 1 ms where both lay the same surface (case A or B); one that is not
/// relaxed (an exact seed: the same work plus the analysis) at most 1.10 x + 2 ms (plan 4.2). The parameterization's own
/// time, the welded graph built per call by `Model::param` not counted. Run serially on an idle machine:
/// `cargo test -p wte_core --lib perf_steady_ -- --ignored --test-threads=1`.
#[test]
#[ignore = "perf: run serially by the gate (cargo test -p wte_core --lib perf_ -- --ignored --test-threads=1)"]
fn perf_steady_overhead_within_the_cap() {
    let src = cells();
    let ring = ring_src();
    let mut worst: (f64, String) = (f64::NEG_INFINITY, String::new());
    let (mut total_legacy, mut total_steady) = (0.0, 0.0);
    let mut lists: Vec<(String, Model, Vec<Projector>, bool)> = perf_list().into_iter().map(|e| (e.0, e.1, e.2, false)).collect();
    lists.extend(s3_dome_timing_cases().into_iter().map(|e| (e.0, e.1, e.2, true)));
    for (name, model, ps, dome) in lists {
        let pic = if dome { &ring } else { &src };
        let mut mesh_worst: (f64, f64, f64) = (f64::NEG_INFINITY, 0.0, 0.0);
        // check:S4: every placement also with the lock's view (S4b: every new steady stamp has one).
        for p in ps.iter().flat_map(|p| [*p, viewed(*p, check_s4_view(p))]) {
            let Some((l, s)) = best_pair(&model, pic, &p, 5) else { continue };
            let st = model.param(pic, &steady(p)).expect("steady");
            total_legacy += l.0;
            total_steady += s.0;
            let relaxed = st.stats().relaxed;
            let same_surface = matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B));
            let over_total = if relaxed { s.0 - (2.5 * l.0 + 2.0) } else { s.0 - (1.10 * l.0 + 2.0) };
            let over_relax = if relaxed && same_surface { s.1 - (2.5 * l.1 + 1.0) } else { f64::NEG_INFINITY };
            let over = over_total.max(over_relax);
            if over > mesh_worst.0 {
                mesh_worst = (over, l.0, s.0);
            }
            if over > worst.0 {
                worst = (over, format!("{name}: legacy {:.2} ms (relax {:.2}), steady {:.2} ms (relax {:.2}), relaxed {relaxed}, case {:?} ({p:?})", l.0, l.1, s.0, s.1, st.steady_case()));
            }
        }
        println!("{name}: worst case legacy {:.2} ms, steady {:.2} ms (over its limit by {:.2} ms)", mesh_worst.1, mesh_worst.2, mesh_worst.0);
    }
    println!("perf list and domes: legacy {total_legacy:.1} ms, steady {total_steady:.1} ms in all ({:.3} x); worst over the limit by {:.2} ms: {}", total_steady / total_legacy, worst.0, worst.1);
    assert!(worst.0 <= 0.0, "{}", worst.1);
}

/// `perf_steady_parameterizations_within_200_ms` (plan 4.2): the perf list and S3's dome fixtures with Steady wrap on stay
/// within WA7's 200 ms per parameterization (the best of up to five runs). Serial, idle machine.
#[test]
#[ignore = "perf: run serially by the gate (cargo test -p wte_core --lib perf_ -- --ignored --test-threads=1)"]
fn perf_steady_parameterizations_within_200_ms() {
    let src = cells();
    let mut slowest = (0.0f64, String::new());
    // S3: the perf list and S3's dome fixtures (the welded rod among them).
    let mut lists = perf_list();
    lists.extend(s3_dome_timing_cases());
    for (name, model, ps) in lists {
        // check:S4: every placement also with the lock's view (S4b: every new steady stamp has one).
        for p in ps.iter().flat_map(|p| [*p, viewed(*p, check_s4_view(p))]) {
            let p = steady(p);
            let mut best = f64::INFINITY;
            for _ in 0..5 {
                let Some(w) = model.param(&src, &p) else { break };
                best = best.min(w.stats().micros as f64 / 1e3);
                if best <= 200.0 {
                    break;
                }
            }
            if best.is_finite() && best > slowest.0 {
                slowest = (best, format!("{name} {:?} {:?}", p.half_size, p.wrap));
            }
        }
    }
    println!("perf list with Steady wrap: slowest parameterization {:.1} ms ({}) (limit 200 ms)", slowest.0, slowest.1);
    assert!(slowest.0 <= 200.0, "{slowest:?}");
}

/// The hole fixture's numbers for build-S2.md (`SeparateInHole`, Jump off): per placement, with the hole offset and
/// without it (test knob), the ring's centre and roundness about the pole against the full dome centred on O*. Run it
/// also with `WTE_TEST_HOLE_FILL=1000` (the hole filled for S5) and `WTE_TEST_ARAP_ITERS=300 WTE_TEST_CG_BUDGET=1000000`
/// (the relaxation converged), as the note does.
#[test]
#[ignore = "S2 measurement"]
fn measure_s2_hole() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::SeparateInHole, r, h), 256);
    let none = dome_alone(r, h);
    for (what, p) in s2_placements(&model, Antenna::SeparateInHole, r, h, false) {
        if what == "side, old" {
            continue;
        }
        let p = steady(p);
        for knob in [true, false] {
            base::hole_offset_knob::set_off(knob);
            let w = model.param(&src, &p).unwrap();
            base::hole_offset_knob::set_off(false);
            let f = fit_of(&model, &p, testkit::reach(&w));
            let at_o = Projector { origin: f.o_star.as_vec3(), ..p };
            let alone = none.param(&src, &at_o).unwrap();
            let s = w.stats();
            let oc = DVec2::new(f.o_star.x, f.o_star.z).length() / 0.35;
            print!("{what} offset off {knob}: shift {:.4} seams {:?} flipped {} cg {} O* {oc:.4} hw off the axis |", w.steady_info().anchor_shift, s.seams_by_rule, s.flipped, s.cg_iters);
            for rho in [0.5f32, 0.8] {
                let a = ring_about_pole(&model.mesh, &w, 0.35, rho, r);
                let b = ring_about_pole(&none.mesh, &alone, 0.35, rho, r);
                print!(" {rho}: centre {:.4} round {:.4} mean {:.4} none {} (dome alone at O*: centre {:.4} round {:.4} mean {:.4}) |", a.centre_off, a.roundness, a.mean, a.none, b.centre_off, b.roundness, b.mean);
            }
            println!();
        }
    }
}

// ----- check of S2 (docs/notes/wraplock/check-S2.md) -----

/// A quadric height field `h = c . (1, x, y, x^2, x y, y^2)` over `[-1, 1]^2` (`n x n` quads, two triangles each), the
/// whole mesh turned by `rot`.
fn quadric_field(c: [f64; 6], n: u32, rot: glam::DQuat) -> RawMesh {
    let at = |i: u32, j: u32| {
        let (x, y) = (-1.0 + 2.0 * i as f64 / n as f64, -1.0 + 2.0 * j as f64 / n as f64);
        let h = c[0] + c[1] * x + c[2] * y + c[3] * x * x + c[4] * x * y + c[5] * y * y;
        (rot * DVec3::new(x, y, h)).as_vec3()
    };
    let uv = |i: u32, j: u32| Vec2::new(0.01 + 0.98 * i as f32 / n as f32, 0.99 - 0.98 * j as f32 / n as f32);
    let tri = |p: [Vec3; 3], q: [Vec2; 3]| crate::mesh::RawTriangle { positions: p, normals: None, uvs: Some(q), material: 0 };
    let mut t = Vec::new();
    for j in 0..n {
        for i in 0..n {
            t.push(tri([at(i, j), at(i + 1, j), at(i + 1, j + 1)], [uv(i, j), uv(i + 1, j), uv(i + 1, j + 1)]));
            t.push(tri([at(i, j), at(i + 1, j + 1), at(i, j + 1)], [uv(i, j), uv(i + 1, j + 1), uv(i, j + 1)]));
        }
    }
    RawMesh {
        triangles: t,
        materials: vec![crate::mesh::RawMaterial { name: "Quadric".to_owned(), base_color: [0.8, 0.8, 0.8, 1.0], double_sided: false, texture: Some(0) }],
    }
}

/// Weighted least squares of `H = k . (1, X, Y, X^2, X Y, Y^2)` over `rows` (`(X, Y, H)`) with weights `w`, by modified
/// Gram-Schmidt QR of the `sqrt(w)`-scaled design matrix and back substitution (no normal equations, no Cholesky): the
/// checker's own solve.
fn qr_quadric(rows: &[DVec3], w: &[f64]) -> [f64; 6] {
    // Columns of the scaled design matrix and the scaled right-hand side.
    let mut cols: Vec<Vec<f64>> = (0..6)
        .map(|j| rows.iter().zip(w).map(|(r, &wi)| [1.0, r.x, r.y, r.x * r.x, r.x * r.y, r.y * r.y][j] * wi.sqrt()).collect())
        .collect();
    let mut b: Vec<f64> = rows.iter().zip(w).map(|(r, &wi)| r.z * wi.sqrt()).collect();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let mut rr = [[0.0f64; 6]; 6];
    let mut qtb = [0.0f64; 6];
    for j in 0..6 {
        let norm = dot(&cols[j], &cols[j]).sqrt();
        rr[j][j] = norm;
        cols[j].iter_mut().for_each(|v| *v /= norm);
        for k in j + 1..6 {
            let d = dot(&cols[j], &cols[k]);
            rr[j][k] = d;
            let qj = cols[j].clone();
            cols[k].iter_mut().zip(&qj).for_each(|(v, q)| *v -= d * q);
        }
        qtb[j] = dot(&cols[j], &b);
        let qj = cols[j].clone();
        b.iter_mut().zip(&qj).for_each(|(v, q)| *v -= qtb[j] * q);
    }
    let mut k = [0.0f64; 6];
    for j in (0..6).rev() {
        let s: f64 = (j + 1..6).map(|m| rr[j][m] * k[m]).sum();
        k[j] = (qtb[j] - s) / rr[j][j];
    }
    k
}

/// The checker's own base fit (plan 3.3 steps 1-4, written from the plan's text, in world units): the capsule by brute
/// force over every mesh triangle (no BVH, no welded graph), each pass's quadric by `qr_quadric`, three Tukey rounds with
/// the scale `max(1.4826 x weighted median |r|, 1e-6 diag)` (weights `area x geo . z`), the refit in the frame of the
/// first pass's normal at the axis. The second pass's capsule (ascending ids), frame, quadric (world units), O*,
/// `sigma_h`, RMS / r_f, inlier share and disc share.
struct OwnFit {
    near: Vec<TriId>,
    frame: [DVec3; 3],
    k: [f64; 6],
    o_star: DVec3,
    sigma_h: f64,
    rms: f64,
    inlier_share: f64,
    disc_share: f64,
}

/// One pass of `own_base_fit`: (capsule ids, rows `(x, y, h)`, base weights, final weights, quadric).
type OwnPass = (Vec<TriId>, Vec<DVec3>, Vec<f64>, Vec<f64>, [f64; 6]);

fn own_eval(k: &[f64; 6], x: f64, y: f64) -> f64 {
    k[0] + k[1] * x + k[2] * y + k[3] * x * x + k[4] * x * y + k[5] * y * y
}

fn own_wmed(v: &mut [(f64, f64)]) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|e| e.1).sum();
    let mut acc = 0.0;
    for e in v.iter() {
        acc += e.1;
        if acc >= 0.5 * total {
            return e.0;
        }
    }
    v.last().map_or(0.0, |e| e.0)
}

fn own_pass(mesh: &MeshData, origin: DVec3, frame: [DVec3; 3], r_f: f64, len: f64) -> Option<OwnPass> {
    let diag = mesh.diag() as f64;
    let [x, y, z] = frame;
    let (mut near, mut rows, mut bw) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..mesh.tri_count() {
        let q = mesh.tri_positions(t).map(|v| v.as_dvec3());
        let n = (q[1] - q[0]).cross(q[2] - q[0]);
        if n.length() == 0.0 {
            continue;
        }
        let c = (q[0] + q[1] + q[2]) / 3.0 - origin;
        let along = c.dot(z);
        if (c - z * along).length() > r_f || along.abs() > len {
            continue;
        }
        near.push(t);
        let geo = n.normalize();
        if geo.dot(z) > 0.0 {
            rows.push(DVec3::new(c.dot(x), c.dot(y), c.dot(z)));
            bw.push(0.5 * n.length() * geo.dot(z));
        }
    }
    if rows.len() < 6 {
        return None;
    }
    let mut w = bw.clone();
    // S3: the robust rounds start from the weighted median height (a level plane), as `wrap_base::fit_pass`.
    let mut start: Vec<(f64, f64)> = rows.iter().zip(&bw).map(|(r, &b)| (r.z, b)).collect();
    let mut k = [own_wmed(&mut start), 0.0, 0.0, 0.0, 0.0, 0.0];
    for _ in 0..3 {
        let mut dev: Vec<(f64, f64)> = rows.iter().zip(&bw).map(|(r, &b)| ((r.z - own_eval(&k, r.x, r.y)).abs(), b)).collect();
        let s = (1.4826 * own_wmed(&mut dev)).max(1e-6 * diag);
        w = rows
            .iter()
            .zip(&bw)
            .map(|(r, &b)| {
                let u = (r.z - own_eval(&k, r.x, r.y)) / (crate::wrap_param::TUKEY_C * s);
                if u.abs() < 1.0 { b * (1.0 - u * u).powi(2) } else { 0.0 }
            })
            .collect();
        k = qr_quadric(&rows, &w);
    }
    Some((near, rows, bw, w, k))
}

fn own_base_fit(mesh: &MeshData, origin: DVec3, axes: [DVec3; 3], r_f: f64, len: f64) -> Option<OwnFit> {
    let diag = mesh.diag() as f64;
    let [right, up, out] = axes;
    let (_, _, _, _, k1) = own_pass(mesh, origin, [right, up, out], r_f, len)?;
    let z2 = (out - right * k1[1] - up * k1[2]).normalize();
    let x2 = (right - z2 * right.dot(z2)).normalize();
    let frame = [x2, z2.cross(x2), z2];
    let (near, rows, bw, w, k) = own_pass(mesh, origin, frame, r_f, len)?;
    let total: f64 = bw.iter().sum();
    let inl: f64 = bw.iter().zip(&w).filter(|e| *e.1 > 0.0).map(|e| *e.0).sum();
    let res: Vec<f64> = rows.iter().map(|r| r.z - own_eval(&k, r.x, r.y)).collect();
    let mut dev: Vec<(f64, f64)> = res.iter().zip(&bw).zip(&w).filter(|e| *e.1 > 0.0).map(|((r, b), _)| (r.abs(), *b)).collect();
    Some(OwnFit {
        near,
        frame,
        k,
        o_star: origin + z2 * k[0],
        sigma_h: (1.4826 * own_wmed(&mut dev)).max(1e-4 * diag),
        rms: (res.iter().zip(&bw).map(|(r, b)| b * r * r).sum::<f64>() / total).sqrt() / r_f,
        inlier_share: inl / total,
        disc_share: inl / (std::f64::consts::PI * r_f * r_f),
    })
}

/// Checker of S2 (plan S2's checker list: "derives the normal equations independently and compares the fit on three
/// random quadrics"). Three seeded random quadric height fields, each turned into a random frame, a steady stamp on the
/// surface with its frame along the true normal and tilted 5 degrees: the base fit equals the checker's own fit
/// (`own_base_fit`: brute-force capsule, QR solves, Tukey rounds and the refit written from plan 3.3): the same capsule,
/// frame (1e-12), quadric (1e-9 relative, world units), O*, `sigma_h`, RMS and shares. With the frame along the normal
/// its normal lies within 0.1 degree of the true normal at the origin (the plan's limit on the sphere; a quadric graph
/// seen from its tangent frame has cubic terms the fitted quadric cannot follow: up to 0.074 degree here) and O* within
/// 1e-3 r_f of the origin.
#[test]
fn steady_base_fit_matches_an_independent_solve() {
    let mut rng = crate::testutil::XorShift::new(0x5eed_5202);
    let mut uni = |lo: f64, hi: f64| lo + (hi - lo) * rng.next_f32() as f64;
    for case in 0..3 {
        let c = [uni(-0.1, 0.1), uni(-0.3, 0.3), uni(-0.3, 0.3), uni(-0.4, 0.4), uni(-0.4, 0.4), uni(-0.4, 0.4)];
        let axis = DVec3::new(uni(-1.0, 1.0), uni(-1.0, 1.0), uni(-1.0, 1.0)).normalize();
        let rot = glam::DQuat::from_axis_angle(axis, uni(0.0, std::f64::consts::PI));
        let model = Model::new(quadric_field(c, 120, rot), 64);
        let (x0, y0) = (uni(-0.3, 0.3), uni(-0.3, 0.3));
        let h0 = c[0] + c[1] * x0 + c[2] * y0 + c[3] * x0 * x0 + c[4] * x0 * y0 + c[5] * y0 * y0;
        let (hx, hy) = (c[1] + 2.0 * c[3] * x0 + c[4] * y0, c[2] + c[4] * x0 + 2.0 * c[5] * y0);
        let origin = rot * DVec3::new(x0, y0, h0);
        let normal = rot * DVec3::new(-hx, -hy, 1.0).normalize();
        let side = normal.cross(rot * DVec3::Y).normalize();
        for tilt in [0.0f64, 5.0] {
            let out = (normal * tilt.to_radians().cos() + side * tilt.to_radians().sin()).normalize();
            let p = steady(wrapped(origin.as_vec3(), out.as_vec3(), (rot * DVec3::Y).as_vec3(), Vec2::splat(0.25)));
            let f = fit_of(&model, &p, [0.3, 0.3]);
            assert!(f.ok, "quadric {case}, tilt {tilt}: {}", f.why);
            let (right, up, out) = p.axes();
            let own = own_base_fit(&model.mesh, p.origin.as_dvec3(), [right.as_dvec3(), up.as_dvec3(), out.as_dvec3()], f.r_f, f.len).expect("the own fit");
            // The build keeps its quadric in units of r_f: back to world units.
            let r_f = f.r_f;
            let k_world = [f.k[0] * r_f, f.k[1], f.k[2], f.k[3] / r_f, f.k[4] / r_f, f.k[5] / r_f];
            let scale = k_world.iter().chain(&own.k).fold(1.0f64, |m, v| m.max(v.abs()));
            let diff = k_world.iter().zip(&own.k).map(|(a, b)| (a - b).abs()).fold(0.0f64, f64::max) / scale;
            let frame_diff = f.frame.iter().zip(&own.frame).map(|(a, b)| (*a - *b).length()).fold(0.0f64, f64::max);
            let ids: Vec<TriId> = f.near.iter().map(|n| n.t).collect();
            let n_off = deg(f.nbar(), normal);
            let o_off = f.o_star.distance(origin) / r_f;
            println!(
                "quadric {case} {c:.3?}, tilt {tilt}: capsule {} / {} tris (own), fit tris {}, k {k_world:.6?} against the own fit {:.6?} (max diff {diff:.2e}), frame diff {frame_diff:.1e}, sigma_h {:.4e} / {:.4e}, rms {:.4e} / {:.4e}, inlier {:.6} / {:.6}, disc {:.6} / {:.6}; nbar {n_off:.4} deg off the true normal, O* {o_off:.2e} r_f off the origin",
                ids.len(),
                own.near.len(),
                f.fit_tris,
                own.k,
                f.sigma_h,
                own.sigma_h,
                f.rms,
                own.rms,
                f.inlier_share,
                own.inlier_share,
                f.disc_share,
                own.disc_share
            );
            assert_eq!(ids, own.near, "quadric {case}, tilt {tilt}: another capsule");
            assert!(frame_diff <= 1e-12, "quadric {case}, tilt {tilt}: another frame ({frame_diff})");
            assert!(diff <= 1e-9, "quadric {case}, tilt {tilt}: the fit differs from the own fit by {diff}");
            assert!(f.o_star.distance(own.o_star) <= 1e-9 * r_f, "quadric {case}, tilt {tilt}: O*");
            let rel = |a: f64, b: f64| (a - b).abs() / a.abs().max(b.abs()).max(1e-300);
            assert!(rel(f.sigma_h, own.sigma_h) <= 1e-9 && rel(f.rms, own.rms) <= 1e-9, "quadric {case}, tilt {tilt}: sigma_h or rms");
            assert!(rel(f.inlier_share, own.inlier_share) <= 1e-9 && rel(f.disc_share, own.disc_share) <= 1e-9, "quadric {case}, tilt {tilt}: shares");
            if tilt == 0.0 {
                assert!(n_off <= 0.1, "quadric {case}: nbar {n_off} degrees off the true normal");
                assert!(o_off <= 1e-3, "quadric {case}: O* {o_off} r_f off the surface point");
            }
        }
    }
}

/// The dome triangle (not the rod) nearest `o` by plan 3.4 step 3's rule (nearest; ties within `ANCHOR_TIE x diag`:
/// facing `out` most, then the lowest id) and its closest point: the steady anchor the build should take.
fn dome_anchor(mesh: &MeshData, o: DVec3, out: DVec3, r: f32) -> (TriId, DVec3) {
    let tie = 1e-4 * mesh.diag() as f64;
    let mut all: Vec<(TriId, f64, DVec3)> = Vec::new();
    for t in 0..mesh.tri_count() {
        if on_rod(mesh, t, r) {
            continue;
        }
        let [a, b, c] = mesh.tri_positions(t).map(|v| v.as_dvec3());
        let q = base::closest_point(o, a, b, c);
        all.push((t, q.distance(o), q));
    }
    let best = all.iter().map(|e| e.1).fold(f64::INFINITY, f64::min);
    let facing = |t: TriId| {
        let [a, b, c] = mesh.tri_positions(t).map(|v| v.as_dvec3());
        (b - a).cross(c - a).normalize_or_zero().dot(out).abs()
    };
    let mut pick: Option<(f64, TriId, DVec3)> = None;
    for (t, d, q) in all {
        if d > best + tie {
            continue;
        }
        let f = facing(t);
        if pick.is_none_or(|(pf, pt, _)| f > pf || (f == pf && t < pt)) {
            pick = Some((f, t, q));
        }
    }
    let (_, t, q) = pick.expect("a dome triangle");
    (t, q)
}

/// Checker of S2: the hole offset (plan 3.4 step 4) is applied with the right sign and size. On `SeparateInHole` (the
/// rod standing in a hole of the dome) with the centre on the rod's side (O* lies in the hole, 0.1 hw off the axis; as
/// placed and through the probe), Jump small gaps off, the build is case D, the anchor A is the hole's rim point
/// nearest O* on the dome, `anchor_shift` is `|A - O*|`, and A's stamp-local position is `A - O*` in the stamp's frame:
/// the picture's centre lies on the axis, not on the rim. Before this test only `steady_hole_under_the_centre`
/// (ignored) read the offset's direction; this one does not depend on the quality of the layout round the hole.
/// (Jump on is not asserted: the spine jumps onto the separate rod and closes round it, so the offset is not applied,
/// plan 3.4 step 4; the rod is S3's projected island, plan 3.5 item 8, check-S2.md.)
#[test]
fn steady_hole_offset_moves_the_picture_centre_onto_the_axis() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        let src = ring_src();
        let (r, h) = (0.04f32, 0.3f32);
        let model = Model::new(samples::dome_antenna_with(Antenna::SeparateInHole, r, h), 256);
        let mut checked = 0;
        let jump = false;
        for (what, p) in s2_placements(&model, Antenna::SeparateInHole, r, h, jump) {
            if what != "side" && what != "side, probe" {
                continue;
            }
            let p = steady(p);
            let w = model.param(&src, &p).expect("a parameterization");
            let f = fit_of(&model, &p, testkit::reach(&w));
            let (right, up, out) = p.axes();
            let (t, a) = dome_anchor(&model.mesh, f.o_star, out.as_dvec3(), r);
            let want = DVec2::new((a - f.o_star).dot(right.as_dvec3()), (a - f.o_star).dot(up.as_dvec3()));
            let [p0, p1, p2] = model.mesh.tri_positions(t).map(|v| v.as_dvec3());
            let (v0, v1, v2) = (p1 - p0, p2 - p0, a - p0);
            let (d00, d01, d11, d20, d21) = (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
            let den = d00 * d11 - d01 * d01;
            let (bv, bw) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
            let got = w.local_of(t, [(1.0 - bv - bw) as f32, bv as f32, bw as f32]).map(|v| v.as_dvec2());
            let info = w.steady_info();
            println!(
                "SeparateInHole, Jump {jump}, {what}: case {:?}, anchor_shift {:.5}, A on tri {t} {:.4} from O*, A's local position {got:?} against A - O* in the stamp's frame {want:?}",
                w.steady_case(),
                info.anchor_shift,
                a.distance(f.o_star)
            );
            assert_eq!(w.steady_case(), Some(SteadyCase::D), "Jump {jump}, {what}");
            assert!(
                (info.anchor_shift as f64 - want.length()).abs() <= 0.05 * want.length(),
                "Jump {jump}, {what}: anchor_shift {} against |A - O*| {}",
                info.anchor_shift,
                want.length()
            );
            let got = got.unwrap_or_else(|| panic!("Jump {jump}, {what}: the anchor triangle {t} is not laid"));
            assert!(got.distance(want) <= 0.1 * want.length(), "Jump {jump}, {what}: A lies at {got:?} in the picture, not at A - O* = {want:?}");
            checked += 1;
        }
        assert_eq!(checked, 2);
    });
}

/// A copy of `raw` with every triangle of the rod (as `on_rod` tells it) changed by `edit`.
fn with_rod(raw: &RawMesh, r: f32, edit: impl Fn(&mut crate::mesh::RawTriangle)) -> RawMesh {
    let foot = (1.0 - r * r).sqrt();
    let rod = |t: &crate::mesh::RawTriangle| {
        let top = t.positions.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
        t.positions.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * (1.0 + 1e-4)) && (top > 1.0 + 1e-4 || top < foot - 0.004)
    };
    let mut out = raw.clone();
    for t in &mut out.triangles {
        if rod(t) {
            edit(t);
        }
    }
    out
}

/// Checker of S2 (plan S2's checker list: "tries to break the case decision"): the separate rod's tip and side
/// placements with the origin as placed and 1e-7 above the surface, on the rod in a second material, the rod without
/// UVs (NO_UV triangles in the capsule) and every triangle doubled (unwelded duplicate faces); and two featureless
/// placements (the flat grid, the Sphere sample) with the picture exactly on a reach-bucket boundary and one float step
/// either side, the origin as placed and 1e-7 above. Jump small gaps off. The separate rod keeps case D and lays at
/// least 0.95 of the dome coverage of the same mesh with its rod hidden; the featureless placements stay case A or B
/// and bit-equal to the flag off; no panic.
#[test]
fn steady_case_decision_survives_odd_inputs() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let sep = samples::dome_antenna_with(Antenna::Separate, r, h);
    let two_materials = {
        let mut raw = with_rod(&sep, r, |t| t.material = 1);
        let mut m = raw.materials[0].clone();
        m.name = "Rod".to_owned();
        raw.materials.push(m);
        raw
    };
    let no_uv = with_rod(&sep, r, |t| t.uvs = None);
    let doubled = RawMesh { triangles: sep.triangles.iter().flat_map(|t| [t.clone(), t.clone()]).collect(), materials: sep.materials.clone() };
    let plain = Model::new(sep.clone(), 256);
    let base_cases = s2_placements(&plain, Antenna::Separate, r, h, false);
    let mut runs = 0;
    for (name, raw) in [("separate rod", sep.clone()), ("rod in a second material", two_materials), ("rod without UVs", no_uv), ("every face doubled", doubled)] {
        let model = Model::new(raw, 256);
        // The same mesh with its rod hidden: the reference (a doubled dome is laid worse than a single one by the
        // legacy layout too, 0.87 against 1.00 at the tip: not the case decision's doing).
        let alone = {
            let hide = TriMask::from_fn(model.mesh.tri_count(), |t| on_rod(&model.mesh, t, r));
            Model { mesh: model.mesh.clone(), bvh: model.bvh.with_hidden(Some(std::sync::Arc::new(hide))), maps: model.maps.clone() }
        };
        for (what, p) in &base_cases {
            if *what != "tip" && *what != "side" {
                continue;
            }
            let lift = Projector { origin: p.origin + p.axes().2 * 1e-7, ..*p };
            assert_ne!(lift.origin, p.origin, "1e-7 is lost in the origin's rounding");
            for (how, q) in [("as placed", *p), ("1e-7 above", lift)] {
                let q = steady(q);
                let w = model.param(&src, &q).expect("a parameterization");
                let cov = dome_coverage(&model.mesh, &w, q.half_size, r);
                let w0 = alone.param(&src, &at_o_star(&model, &q, testkit::reach(&w))).expect("the dome alone");
                let cov0 = dome_coverage(&alone.mesh, &w0, q.half_size, r);
                println!("{name}, {what}, {how}: case {:?}, {:?}, dome coverage {cov:.4} (the same mesh's dome alone {cov0:.4})", w.steady_case(), w.steady_info());
                assert_eq!(w.steady_case(), Some(SteadyCase::D), "{name}, {what}, {how}");
                assert!(w.steady_info().steady_anchor, "{name}, {what}, {how}");
                assert!(cov >= 0.95 * cov0 && cov0 > 0.5, "{name}, {what}, {how}: dome coverage {cov} against {cov0}");
                runs += 1;
            }
        }
    }
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    for (name, raw, at, n) in [
        ("flat grid", samples::bumpy_plate(16, 0.0), Vec3::new(0.05, -0.02, 0.0), Vec3::Z),
        ("uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0), ball_dir, ball_dir),
    ] {
        let model = Model::new(raw, 256);
        let diag = model.mesh.diag() as f64;
        // hw such that the picture's along extent (hw plus one source texel) is the bucket value diag x 1.25^-6.
        let edge = (diag * 1.25f64.powi(-6) / (1.0 + 2.0 / src.size()[0] as f64)) as f32;
        for hw in [edge, f32::from_bits(edge.to_bits() - 1), f32::from_bits(edge.to_bits() + 1)] {
            for lift in [0.0f32, 1e-7] {
                let p = wrapped(at + n * lift, n, Vec3::Y, Vec2::new(hw, 0.5 * hw));
                // S3: against the legacy collect and anchor relaxed to convergence (the ball is relaxed).
                let (legacy, st) = (converged_legacy(&model, &src, &p).expect("legacy"), model.param(&src, &steady(p)).expect("steady"));
                println!("{name}, hw {hw:e}, lift {lift:e}: reach {:?}, case {:?}, {:?}", testkit::reach(&st), st.steady_case(), st.steady_info());
                assert!(matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{name}, hw {hw}, lift {lift}");
                assert_eq!(layout_print(&st), layout_print(&legacy), "{name}, hw {hw}, lift {lift}");
                runs += 1;
            }
        }
    }
    assert_eq!(runs, 16 + 12);
}

/// Checker of S2 (plan S2's checker list: "a 3,000,000-triangle limit case is not run but the query radius is compared
/// with the legacy collect radius (the count must not exceed 2 x)"). A dense plane (`rough_field(300, 0)`: 180,000
/// triangles of side 1) under a square picture (half 10 x 10), an 8 : 1 one (40 x 5) and two 40 : 1 text lines (80 x 2,
/// 200 x 5),
/// the stamp's axis across the plane and lying in it (an old stamp's edge-on frame: the capsule runs along the
/// surface), Jump small gaps off and on: the triangles the base fit's sphere queries return (both passes, every query
/// counted) are at most 2 x the legacy collect's candidates of the same placement, and the gathered capsule is the
/// brute-force one. (Before the check's fix a capsule longer than 64 r_f took one sphere round it: 4.43 x on the text
/// line across the plane.)
#[test]
fn steady_capsule_query_stays_within_twice_the_legacy_collect() {
    let src = cells();
    let model = Model::new(rough_field(300, 0.0, 1), 64);
    let mut worst = 0.0f64;
    // The last one is a 40 : 1 line whose capsule is several quads wide, so the brute-force comparison sees a sphere
    // too small for it.
    for half in [Vec2::new(10.0, 10.0), Vec2::new(40.0, 5.0), Vec2::new(80.0, 2.0), Vec2::new(200.0, 5.0)] {
        for (axis, n, up) in [("across the plane", Vec3::Z, Vec3::Y), ("in the plane", Vec3::X, Vec3::Z)] {
            for jump in [false, true] {
                let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..wrapped(Vec3::new(0.3, 0.2, 0.0), n, up, half) };
                let _ = base::capsule_hits::take();
                let legacy = model.param(&src, &p).map(|w| w.stats().tris);
                let candidates = crate::wrap_param::phase_times::last_candidates();
                assert_eq!(base::capsule_hits::take(), 0, "a legacy build queried the capsule");
                let st = model.param(&src, &steady(p));
                let hits = base::capsule_hits::take();
                let ratio = hits as f64 / candidates.max(1) as f64;
                worst = worst.max(ratio);
                println!(
                    "half {half}, axis {axis}, Jump {jump}: legacy candidates {candidates} (laid {legacy:?}), capsule query hits {hits} ({ratio:.2} x), case {:?}",
                    st.as_ref().and_then(|w| w.steady_case())
                );
                assert!(candidates > 0, "half {half}, {axis}: no legacy collect");
                assert!(ratio <= 2.0, "half {half}, axis {axis}, Jump {jump}: the capsule's queries return {hits} triangles, {ratio:.2} x the legacy collect's {candidates}");
                // The gathered capsule is the brute-force one (the long capsule's wider spheres miss nothing).
                let f = fit_of(&model, &steady(p), testkit::reach(st.as_ref().expect("a steady parameterization")));
                if !f.near.is_empty() {
                    let own = own_pass(&model.mesh, f.origin, f.frame, f.r_f, f.len).expect("the own capsule").0;
                    assert_eq!(f.near.iter().map(|n| n.t).collect::<Vec<_>>(), own, "half {half}, axis {axis}: another capsule");
                }
            }
        }
    }
    println!("worst capsule query / legacy collect: {worst:.2} x");
}

/// A flat grid of `n x n` quads from `(x0, y0)` with side `size` at height `z`, facing +Z, UVs in `uv` (u0, u1, v0, v1).
fn flat_grid_at(x0: f32, y0: f32, size: f32, n: u32, z: f32, uv: [f32; 4]) -> Vec<crate::mesh::RawTriangle> {
    let mut out = Vec::new();
    let d = size / n as f32;
    for j in 0..n {
        for i in 0..n {
            let (xa, xb, ya, yb) = (x0 + d * i as f32, x0 + d * (i + 1) as f32, y0 + d * j as f32, y0 + d * (j + 1) as f32);
            let (ua, ub) = (uv[0] + (uv[1] - uv[0]) * i as f32 / n as f32, uv[0] + (uv[1] - uv[0]) * (i + 1) as f32 / n as f32);
            let (va, vb) = (uv[2] + (uv[3] - uv[2]) * j as f32 / n as f32, uv[2] + (uv[3] - uv[2]) * (j + 1) as f32 / n as f32);
            pl_quad(&mut out, [Vec3::new(xa, ya, z), Vec3::new(xb, ya, z), Vec3::new(xb, yb, z), Vec3::new(xa, yb, z)], [ua, ub, va, vb]);
        }
    }
    out
}

/// The largest distance between the surface points of a 16 x 16 grid of picture points within `half` under two
/// parameterizations, over `half.x`, and how many of them lie on the surface under one only.
fn picture_offset(mesh: &MeshData, a: &WrapParam, b: &WrapParam, half: Vec2) -> (f32, usize) {
    let (mut worst, mut lost) = (0.0f32, 0);
    for k in 0..256 {
        let q = Vec2::new(-half.x + (2 * (k % 16) + 1) as f32 * half.x / 16.0, -half.y + (2 * (k / 16) + 1) as f32 * half.y / 16.0);
        match (a.surface_of(mesh, q), b.surface_of(mesh, q)) {
            (Some(x), Some(y)) => worst = worst.max(x.position.distance(y.position) / half.x),
            (None, None) => {}
            _ => lost += 1,
        }
    }
    (worst, lost)
}

/// Checker of S2 (check-S2.md finding 2): a picture centred on a separate raised plate (a decal panel 4 x 4 picture
/// sizes, 0.7 - 7 % of the picture's half size in front of a body, its own part, not welded; 12 x 12, 7 x 7, 2 x 2
/// quads and a single quad) stays on the plate. With a fine plate both layers lie in the base fit's capsule and are
/// inliers of the fit between them, and before the fix the base was grown from the triangle nearest the axis, which lay
/// on the hidden body behind the plate for 4 to 8 of 16 centres; with a one-quad plate the fit sees only the body.
/// Either way Lg (on the plate) was off the base on another part: case D laid the whole picture on the body behind the
/// plate (Jump small gaps off: none of it on the plate). Now Lg is the seed when it is an unflagged inlier, and case D
/// needs Lg's part to lie inside the capsule (a small part, decision D6): case B, the legacy layout bit for bit, every
/// picture point on the plate (Jump off), for every centre, gap and tessellation, Jump off and on.
#[test]
fn steady_a_raised_plate_keeps_its_picture() {
    let src = ring_src();
    let (mut builds, mut smooth, mut worst) = (0, 0, 0.0f32);
    for (gap, plate_n, body_n) in [(0.02f32, 12u32, 40u32), (0.005, 12, 40), (0.02, 7, 40), (0.05, 12, 33), (0.02, 1, 40), (0.02, 2, 40)] {
        let mut tris = flat_grid_at(-2.0, -2.0, 4.0, body_n, 0.0, [0.01, 0.49, 0.01, 0.99]);
        tris.extend(flat_grid_at(-0.6, -0.6, 1.2, plate_n, gap, [0.51, 0.99, 0.01, 0.99]));
        let model = Model::new(pl_textured("Body", tris), 256);
        for jump in [false, true] {
            for (ox, oy) in [(0.0f32, 0.0f32), (0.013, 0.007), (0.05, 0.031), (0.11, -0.04), (-0.2, 0.17), (0.031, -0.093), (0.07, 0.07), (-0.033, 0.021)] {
                let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..wrapped(Vec3::new(ox, oy, gap), Vec3::Z, Vec3::Y, Vec2::splat(0.3)) };
                let legacy = model.param(&src, &p).expect("legacy");
                let st = model.param(&src, &steady(p)).expect("steady");
                let on_plate = (0..256)
                    .filter(|k| {
                        let q = Vec2::new(-0.3 + (2 * (k % 16) + 1) as f32 * 0.3 / 16.0, -0.3 + (2 * (k / 16) + 1) as f32 * 0.3 / 16.0);
                        st.surface_of(&model.mesh, q).is_some_and(|sp| sp.position.z > 0.5 * gap)
                    })
                    .count();
                let what = format!("gap {gap}, plate {plate_n}, Jump {jump}, centre ({ox}, {oy})");
                assert!(matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: case {:?}", st.steady_case());
                // The base is grown from the plate the centre lies on (the legacy anchor), not from the hidden body
                // behind it, wherever the plate's triangles are in the capsule (S3 presses islands of that base).
                let lg = cast(&model, &Ray::new(Vec3::new(ox, oy, 1.0), Vec3::NEG_Z)).expect("the plate").tri;
                let an = base::analyse(&model.mesh, &model.bvh, &WrapMesh::build(&model.mesh), &steady(p), testkit::reach(&st), Some(lg));
                // S3 (the base fit's robust start, build-S3.md): the fit may take the body behind as the base (the larger
                // layer in the capsule) and the plate as an outlier; the plate then runs out of the capsule, so the case
                // is B and the layout the legacy one (asserted below).
                if let (Some(feat), true) = (an.features.as_ref(), plate_n >= 7) {
                    let seed = feat.seed.expect("a seed");
                    let on_plate = an.fit.near[seed].t == lg && feat.base[seed];
                    assert!(on_plate || !an.lg_part_inside, "{what}: the base's seed {} is not the plate's triangle {lg}, and the plate is taken for a small part", an.fit.near[seed].t);
                }
                assert!(!an.lg_part_inside, "{what}: the plate is taken for a small part inside the capsule");
                // Smooth over facets: a build the smooth surface lays (the plate and the body behind under one picture,
                // Jump on) puts the picture where the legacy layout does (within a tolerance); every other is bit-equal.
                if st.steady_info().smooth_surface {
                    let (dev, lost) = picture_offset(&model.mesh, &st, &legacy, Vec2::splat(0.3));
                    println!("{what}: laid by the smooth surface ({:?}), picture points {dev:.5} hw from the legacy layout's, {lost} of 256 on one side only", crate::wrap_param::proxy_record::take());
                    smooth += 1;
                    worst = worst.max(dev);
                    assert!(lost == 0, "{what}: {lost} picture points on one side only");
                } else {
                    assert_eq!(layout_print(&st), layout_print(&legacy), "{what}: the steady layout differs from the legacy one");
                }
                if !jump {
                    assert_eq!(on_plate, 256, "{what}: {on_plate} of 256 picture points on the plate");
                }
                builds += 1;
            }
        }
    }
    println!("{smooth} builds laid by the smooth surface, worst offset {worst:.5} hw");
    assert!(worst <= 0.05, "the smooth surface puts the picture {worst} hw off the legacy layout's");
    assert_eq!(builds, 96);
}

/// Checker of S2 (plan S2's checker list: "confirms case B is entered on the 17-model sweep wherever no island exists
/// and that those models' metrics equal the flag-off run"). The sweep's own steady and legacy runs place different
/// stamps (the footprint probe, S1, gives the steady stamp another normal), so this rebuilds each steady step (10)
/// placement from its logged bits with the flag on and off: per placement the case, `SteadyInfo` and whether the layout
/// is the legacy one. Env `WTE_S2_SWEEP`: a file of lines `model|origin;rotation;half (f32 bits)|jump|flip_x|flip_y|steady`.
/// `cargo test -p wte_core --lib measure_check_s2_sweep17 -- --ignored --nocapture`.
#[test]
#[ignore = "S2 check measurement (needs the sweep's models)"]
fn measure_check_s2_sweep17() {
    use crate::doc_build::TextureChoice;
    let Ok(list) = std::env::var("WTE_S2_SWEEP") else {
        eprintln!("WTE_S2_SWEEP not set, skipped");
        return;
    };
    let src = cells();
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let model = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = model.mesh.sets.len();
            let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(|g| g.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect()).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: f[2] == "true", overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        let maps = doc.texel_maps();
        let on = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &steady(p));
        let off = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &Projector { steady: false, ..p });
        let (a, b) = (on.as_ref().map(layout_print), off.as_ref().map(layout_print));
        let aspect = p.half_size.y.abs() / p.half_size.x.abs();
        println!(
            "{} Jump {}: case {:?}, {:?}, aspect {aspect:.3}, layout {} the flag-off one",
            std::path::Path::new(path).file_name().unwrap().to_string_lossy(),
            f[2],
            on.as_ref().and_then(|w| w.steady_case()),
            on.as_ref().map(|w| w.steady_info()),
            if a == b { "EQUALS" } else { "differs from" }
        );
    }
}

/// S6 (plan 5 S6 (c)): the 17-model sweep's steady run places its stamps through the footprint probe, so its metrics
/// differ from the legacy run's by the placement as well as by the layout. This rebuilds each steady step (10)
/// placement (the list of `measure_check_s2_sweep17`, env `WTE_S6_SWEEP`) with the flag on and off on the same
/// placement and prints the size-dependent statistics of both (`stats_for`: covered, seams, flipped, lost_cut, shown,
/// relaxed, cut triangles) and the steady case, so a difference can be put down to the layout or to the placement.
/// The stored lock's view is not in the log: the steady builds here have none (S4's levelling about `out`).
/// check-S6: the view is not a rigid turn of the same relaxed shape (it sets the anchor axes, so the spine and the
/// whole relaxation change); `measure_check_s6_sweep17_with_view` rebuilds with the click's view and matches the app.
/// `cargo test -p wte_core --lib measure_s6_sweep17_like_for_like -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "S6 measurement (needs the sweep's models)"]
fn measure_s6_sweep17_like_for_like() {
    use crate::doc_build::TextureChoice;
    let Ok(list) = std::env::var("WTE_S6_SWEEP") else {
        eprintln!("WTE_S6_SWEEP not set, skipped");
        return;
    };
    let src = cells();
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    println!("| model | Jump | case | covered off / on | seams off / on | flipped off / on | lost_cut off / on | shown off / on | relaxed off / on |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let model = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = model.mesh.sets.len();
            let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(|g| g.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect()).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: f[2] == "true", overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        let maps = doc.texel_maps();
        let on = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &steady(p));
        let off = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &Projector { steady: false, ..p });
        let (Some(on), Some(off)) = (on, off) else {
            println!("| {path} | {} | no parameterization | | | | | | |", f[2]);
            continue;
        };
        let (a, b) = (off.stats_for(&p), on.stats_for(&steady(p)));
        println!(
            "| {} | {} | {:?}, islands {} | {:.4} / {:.4} | {} / {} | {} / {} | {:.4} / {:.4} | {:.4} / {:.4} | {} / {} |",
            std::path::Path::new(path).file_name().unwrap().to_string_lossy(),
            f[2],
            on.steady_case(),
            on.steady_info().islands,
            a.covered,
            b.covered,
            a.seams,
            b.seams,
            a.flipped,
            b.flipped,
            a.lost_cut,
            b.lost_cut,
            a.shown,
            b.shown,
            a.relaxed,
            b.relaxed
        );
    }
}

/// Checker of S6 (check-S6.md, 17-model sweep): `measure_s6_sweep17_like_for_like` rebuilds the steady placements
/// without the lock's view, but the view is not only a rigid turn: it sets the anchor axes (`anchor_axes` ->
/// `base::oblique_axes`), hence the spine and the whole relaxed layout. This one also rebuilds each placement with the
/// view the app stored: the click's ray of the sweep's step (10), from the default camera framed on the model
/// (`OrbitCamera::default()`: yaw 0.6, pitch 0.35, fov 45 degrees, distance = half diagonal / sin(fov / 2) x 1.15,
/// target = the bounds' centre) to the legacy run's origin (the raw hit; the 7th field of each line of `WTE_S6_SWEEP`).
/// Prints, per model and Jump: off (legacy) / on without a view / on with the view: case, seams, flipped, lost_cut,
/// shown, covered, cg iterations and the levelling turn; the "with the view" column is what the app laid (its seams
/// equal the steady run's log where the reconstruction is exact).
/// `cargo test -p wte_core --lib measure_check_s6_sweep17_with_view -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "check-S6 measurement (needs the sweep's models)"]
fn measure_check_s6_sweep17_with_view() {
    use crate::doc_build::TextureChoice;
    let Ok(list) = std::env::var("WTE_S6_SWEEP") else {
        eprintln!("WTE_S6_SWEEP not set, skipped");
        return;
    };
    let src = cells();
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    println!("| model | Jump | case off / on / view | seams | flipped | lost_cut | shown | covered | cg | level (on / view) |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    let bits3 = |s: &str| -> Vec<f32> { s.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect() };
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let model = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = model.mesh.sets.len();
            let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(bits3).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: f[2] == "true", overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        // The default camera framed on the model (`OrbitCamera::default`, `OrbitCamera::frame`); the click's ray from
        // the eye to the legacy run's origin (the raw hit of the same click).
        let b = doc.mesh.bounds;
        let r = b.diagonal() * 0.5;
        let distance = r / (std::f32::consts::FRAC_PI_4 * 0.5).sin() * 1.15;
        let (sy, cy) = 0.6f32.sin_cos();
        let (sp, cp) = 0.35f32.sin_cos();
        let eye = b.center() + distance * Vec3::new(cp * sy, sp, cp * cy);
        let view = f.get(6).copied().map(bits3).map(|o| (Vec3::new(o[0], o[1], o[2]) - eye).normalize());
        let maps = doc.texel_maps();
        let build = |q: &Projector| crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), q);
        let off_p = Projector { steady: false, lock_view: None, ..p };
        let on_p = Projector { steady: true, lock_view: None, ..p };
        let view_p = Projector { steady: true, lock_view: view, ..p };
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        let (Some(off), Some(on), Some(with)) = (build(&off_p), build(&on_p), build(&view_p)) else {
            println!("| {name} | {} | no parameterization | | | | | | | |", f[2]);
            continue;
        };
        let (a, b2, c) = (off.stats_for(&off_p), on.stats_for(&on_p), with.stats_for(&view_p));
        println!(
            "| {name} | {} | {:?} / {:?} / {:?} | {} / {} / {} | {} / {} / {} | {:.4} / {:.4} / {:.4} | {:.4} / {:.4} / {:.4} | {:.4} / {:.4} / {:.4} | {} / {} / {} | {:.2} / {:.2} |",
            f[2],
            off.steady_case(),
            on.steady_case(),
            with.steady_case(),
            a.seams,
            b2.seams,
            c.seams,
            a.flipped,
            b2.flipped,
            c.flipped,
            a.lost_cut,
            b2.lost_cut,
            c.lost_cut,
            a.shown,
            b2.shown,
            c.shown,
            a.covered,
            b2.covered,
            c.covered,
            a.cg_iters,
            b2.cg_iters,
            c.cg_iters,
            on.steady_info().level_deg,
            with.steady_info().level_deg
        );
    }
}

/// Checker of S6 (check-S6.md, 17-model sweep): how far the sweep's metrics move when only the frame's angle changes.
/// Each steady placement of `WTE_S6_SWEEP` (with the 7th field, as `measure_check_s6_sweep17_with_view`) is turned
/// about its normal by -6 .. 6 degrees in steps of 2 and laid by the legacy layout, the steady one without a view and
/// the steady one with the click's view; prints the seams / flipped of every turn and min .. max of seams, flipped,
/// lost_cut, shown and covered over the seven turns, the noise band
/// a frame turned by the screen lock and the levelling moves a metric within.
/// `cargo test -p wte_core --lib measure_check_s6_sweep17_turn_band -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "check-S6 measurement (needs the sweep's models)"]
fn measure_check_s6_sweep17_turn_band() {
    use crate::doc_build::TextureChoice;
    let Ok(list) = std::env::var("WTE_S6_SWEEP") else {
        eprintln!("WTE_S6_SWEEP not set, skipped");
        return;
    };
    let src = cells();
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    println!("| model | Jump | layout | seams | flipped | lost_cut | shown | covered |");
    println!("|---|---|---|---|---|---|---|---|");
    let bits3 = |s: &str| -> Vec<f32> { s.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect() };
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let model = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = model.mesh.sets.len();
            let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(bits3).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: f[2] == "true", overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        let b = doc.mesh.bounds;
        let distance = b.diagonal() * 0.5 / (std::f32::consts::FRAC_PI_4 * 0.5).sin() * 1.15;
        let (sy, cy) = 0.6f32.sin_cos();
        let (sp, cp) = 0.35f32.sin_cos();
        let eye = b.center() + distance * Vec3::new(cp * sy, sp, cp * cy);
        let view = f.get(6).copied().map(bits3).map(|o| (Vec3::new(o[0], o[1], o[2]) - eye).normalize());
        let maps = doc.texel_maps();
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        for (what, steady, with_view) in [("legacy", false, false), ("steady, no view", true, false), ("steady + view", true, true)] {
            let mut rows: Vec<(u32, u32, f32, f32, f32)> = Vec::new();
            for k in -3i32..=3 {
                let q = Projector { steady, lock_view: if with_view { view } else { None }, ..p.rotated((2.0 * k as f32).to_radians()) };
                if let Some(w) = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &q) {
                    let s = w.stats_for(&q);
                    rows.push((s.seams, s.flipped, s.lost_cut, s.shown, s.covered));
                }
            }
            if rows.is_empty() {
                println!("| {name} | {} | {what} | no parameterization | | | | |", f[2]);
                continue;
            }
            let span_u = |sel: fn(&(u32, u32, f32, f32, f32)) -> u32| {
                let v: Vec<u32> = rows.iter().map(sel).collect();
                format!("{} .. {}", v.iter().min().unwrap(), v.iter().max().unwrap())
            };
            let span_f = |sel: fn(&(u32, u32, f32, f32, f32)) -> f32| {
                let v: Vec<f32> = rows.iter().map(sel).collect();
                format!("{:.4} .. {:.4}", v.iter().copied().fold(f32::INFINITY, f32::min), v.iter().copied().fold(f32::NEG_INFINITY, f32::max))
            };
            let per_turn: Vec<String> = rows.iter().map(|r| format!("{}/{}", r.0, r.1)).collect();
            println!(
                "| {name} | {} | {what} ({} turns; seams / flipped per turn {}) | {} | {} | {} | {} | {} |",
                f[2],
                rows.len(),
                per_turn.join(" "),
                span_u(|r| r.0),
                span_u(|r| r.1),
                span_f(|r| r.2),
                span_f(|r| r.3),
                span_f(|r| r.4)
            );
        }
    }
}

/// Fixer of S6 (check-S6.md, "Fixer"): what the lock's view does on the models outside the noise of the 17-model sweep.
/// Each placement of `WTE_S6_SWEEP` (with the 7th field, as `measure_check_s6_sweep17_with_view`) whose path contains
/// one of the comma-separated `WTE_S6_ONLY` substrings (all when unset), Jump small gaps off only, turned about its
/// normal by -8 .. 8 degrees in steps of 2, laid steady without and with the click's view. Per turn: the anchor facet
/// (the triangle under the origin along `out`) - its tilt from `out`, the view's facing of it and the in-plane angle of
/// the carried up (`oblique_axes`' formula) from the shortest arc's; the levelling's mean angle before, its turn and the
/// mean angle after (`level_knob`, degrees); covered and shown with the levelling and with it switched off (the same
/// layout, unturned); seams by rule, flipped and CG iterations.
/// `cargo test -p wte_core --lib measure_fixer_s6_view_mechanism -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "fixer-S6 measurement (needs the sweep's models)"]
fn measure_fixer_s6_view_mechanism() {
    use crate::doc_build::TextureChoice;
    use base::level_knob;
    let Ok(list) = std::env::var("WTE_S6_SWEEP") else {
        eprintln!("WTE_S6_SWEEP not set, skipped");
        return;
    };
    let only: Vec<String> = std::env::var("WTE_S6_ONLY").map(|s| s.split(',').map(str::to_owned).collect()).unwrap_or_default();
    let src = cells();
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    let bits3 = |s: &str| -> Vec<f32> { s.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect() };
    println!("| model | turn | layout | facet tilt / facing / carry - arc | level before / turn / after | covered / shown | unturned covered / shown | seams (by rule) | flipped | cg |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if f[2] == "true" || !(only.is_empty() || only.iter().any(|o| path.contains(o.as_str()))) {
            continue;
        }
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let model = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = model.mesh.sets.len();
            let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(bits3).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: false, overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        let b = doc.mesh.bounds;
        let distance = b.diagonal() * 0.5 / (std::f32::consts::FRAC_PI_4 * 0.5).sin() * 1.15;
        let (sy, cy) = 0.6f32.sin_cos();
        let (sp, cp) = 0.35f32.sin_cos();
        let eye = b.center() + distance * Vec3::new(cp * sy, sp, cp * cy);
        let Some(view) = f.get(6).copied().map(bits3).map(|o| (Vec3::new(o[0], o[1], o[2]) - eye).normalize()) else { continue };
        let maps = doc.texel_maps();
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        let diag = doc.mesh.diag();
        for k in -4i32..=4 {
            let turned = p.rotated((2.0 * k as f32).to_radians());
            // The anchor facet: the triangle under the origin along `out` (case B lays from the legacy anchor there).
            let (right, up, out) = turned.axes();
            let (right, up, out) = (right.as_dvec3(), up.as_dvec3(), out.as_dvec3());
            let ray = Ray::new(turned.origin + out.as_vec3() * (1e-3 * diag), -out.as_vec3());
            let facet = doc.bvh.raycast(&doc.mesh, &ray, 0.0, f32::INFINITY, Cull::None).map(|h| {
                let [a, b2, c] = doc.mesh.tri_positions(h.tri);
                let nu = (b2 - a).cross(c - a).as_dvec3().normalize();
                let nu = if nu.dot(out) < 0.0 { -nu } else { nu };
                let v = view.as_dvec3();
                let carried = {
                    let u = up - v * (up.dot(nu) / v.dot(nu));
                    (u - nu * u.dot(nu)).normalize()
                };
                let arc_right = glam::DQuat::from_rotation_arc(out, nu) * right;
                let arc_up = nu.cross(arc_right);
                let carry_arc = arc_up.cross(carried).dot(nu).atan2(arc_up.dot(carried)).to_degrees();
                (nu.dot(out).clamp(-1.0, 1.0).acos().to_degrees(), v.dot(nu).abs(), carry_arc)
            });
            let facet = facet.map_or_else(|| "no hit".to_owned(), |(tilt, facing, ca)| format!("{tilt:.1} / {facing:.3} / {ca:+.2}"));
            // S4c: the S4b rule (c761b18: the carry on every facet) and option (b) next to the production path; S4c2:
            // option (e) without the coverage guard (S4c as built) and the production path (S4c2 = (e) + guard).
            for (what, lock_view, rule) in [
                ("steady, no view", None, SeedRule::E),
                ("steady + view, S4b rule", Some(view), SeedRule::S4b),
                ("steady + view, (b)", Some(view), SeedRule::B),
                ("steady + view, (e)", Some(view), SeedRule::EUnguarded),
                ("steady + view (S4c2 = (e) + guard)", Some(view), SeedRule::E),
            ] {
                let q = Projector { steady: true, lock_view, ..turned };
                let build = |off: bool| {
                    level_knob::set_off(off);
                    let _ = level_knob::take();
                    let w = with_rule(rule, || crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), &q));
                    level_knob::set_off(false);
                    (w, level_knob::take())
                };
                let _ = crate::wrap_param::seed_turn_knob::take_guard();
                let (Some(w), rec) = build(false) else {
                    println!("| {name} | {} | {what} | {facet} | no parameterization | | | | | |", 2 * k);
                    continue;
                };
                // S4c2: what the build compared where its carried layout clamped (the footprint's covered shares).
                let guard = crate::wrap_param::seed_turn_knob::take_guard();
                let (Some(u), _) = build(true) else { continue };
                let (s, su) = (w.stats_for(&q), u.stats_for(&q));
                let level = rec.map_or_else(
                    || "not levelled".to_owned(),
                    |(before, theta, after)| format!("{:+.2} / {:+.2} / {:+.2}", before.phi.to_degrees(), theta.to_degrees(), after.phi.to_degrees()),
                );
                let level = if w.steady_info().arc_seed { format!("{level} (arc seed)") } else { level };
                let level = match guard {
                    Some(g) => format!("{level}; compared: left {:.2} / {:.2} deg, footprint covered {:.4} / {:.4} (carry / arc)", g.residual[0].to_degrees(), g.residual[1].to_degrees(), g.covered[0], g.covered[1]),
                    None => level,
                };
                println!(
                    "| {name} | {} | {what} | {facet} | {level} | {:.4} / {:.4} | {:.4} / {:.4} | {} {:?} | {} | {} |",
                    2 * k,
                    s.covered,
                    s.shown,
                    su.covered,
                    su.shown,
                    s.seams,
                    s.seams_by_rule,
                    s.flipped,
                    s.cg_iters
                );
            }
        }
    }
}

/// Fixer of S6 (check-S6.md "Fixer"), the acceptance test of S4c (the main session's decision on check-S6 finding 1,
/// acceptance a.): the sweep's `noisy400` without its 21 MB model. A 60 x 60 field of unit cells with heights within
/// +-0.5 (`rough_field(60, 0.5, 11)`, the facets tilted up to about 45 degrees) seen as the default camera sees an XY
/// plane (yaw 0.6, pitch 0.35, Y up: the view about 39 degrees off the normal); a 28 x 14 picture whose up is the
/// screen's up carried along the view (as the lock makes it), at nine points round the centre, Steady wrap on with the
/// view as its lock. Asserted (the user's D1 and the coverage the sweep asks for): after the levelling the picture's mean
/// up seen along the view within `NOISY_FIELD_LIMIT_DEG` (2.0) degrees of the screen's up at all nine points, and at
/// least 0.95 covered. Prints, per point, the levelling's mean angle before / turn / after (`level_knob`) and covered for
/// S4c (the production path, option (e): `arc` where the carried layout's levelling clamped and the layout laid again by
/// the shortest arc was kept), for S4b's rule (c761b18: the frame carried on every facet; red: before +20.90 / -17.94,
/// turn -+14.83 (the clamp), after +7.16 / -4.36 at 2 of 9 points) and without a view (S4's levelling about `out`, its
/// own measure).
/// `cargo test -p wte_core --lib steady_view_keeps_a_picture_upright_on_a_noisy_field -- --nocapture`.
#[test]
fn steady_view_keeps_a_picture_upright_on_a_noisy_field() {
    use base::level_knob;
    let src = cells();
    let (model, v, cases) = noisy_field_cases();
    let mut bad = Vec::new();
    println!("| point | S4c2 = (e) + guard: level before / turn / after | covered / unturned | (e) without the guard | covered | S4b rule: level before / turn / after | covered | no view: level before / turn / after | covered |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for ((x, y), base_p) in cases {
        let build = |q: &Projector, off: bool, rule: SeedRule| {
            level_knob::set_off(off);
            let _ = level_knob::take();
            let w = with_rule(rule, || model.param(&src, q));
            level_knob::set_off(false);
            (w.as_ref().map(|w| w.stats_for(q).covered), level_knob::take(), w.is_some_and(|w| w.steady_info().arc_seed))
        };
        let deg = |r: Option<level_knob::Record>| r.map(|(b, t, a)| (b.phi.to_degrees(), t.to_degrees(), a.phi.to_degrees()));
        let with = Projector { steady: true, lock_view: Some(v), ..base_p };
        let without = Projector { steady: true, lock_view: None, ..base_p };
        let (covered, rec, arc) = build(&with, false, SeedRule::E);
        let (unturned, _, _) = build(&with, true, SeedRule::E);
        let (covered_e, rec_e, arc_e) = build(&with, false, SeedRule::EUnguarded);
        let (covered_b, rec_b, _) = build(&with, false, SeedRule::S4b);
        let (covered_nv, rec_nv, _) = build(&without, false, SeedRule::E);
        let (lv, le, lb, lnv) = (deg(rec), deg(rec_e), deg(rec_b), deg(rec_nv));
        let fmt = |l: Option<(f64, f64, f64)>| l.map_or_else(|| "not levelled".to_owned(), |(b, t, a)| format!("{b:+.2} / {t:+.2} / {a:+.2}"));
        println!(
            "| ({x}, {y}) | {}{} | {:.4} / {:.4} | {}{} | {:.4} | {} | {:.4} | {} | {:.4} |",
            fmt(lv),
            if arc { " (arc)" } else { "" },
            covered.unwrap_or(f32::NAN),
            unturned.unwrap_or(f32::NAN),
            fmt(le),
            if arc_e { " (arc)" } else { "" },
            covered_e.unwrap_or(f32::NAN),
            fmt(lb),
            covered_b.unwrap_or(f32::NAN),
            fmt(lnv),
            covered_nv.unwrap_or(f32::NAN)
        );
        // check:S4c2: a point left without a levelling record is a miss (its mean up was not measured; before, it
        // counted as 0 degrees). All nine are relaxed and levelled today; an exact shortest-arc build left unlevelled
        // (S4c decision: it must be levelled) would have passed here.
        let Some(after) = lv.map(|l| l.2) else {
            bad.push(format!("({x}, {y}): not levelled (no record), covered {covered:?}"));
            continue;
        };
        if after.abs() > NOISY_FIELD_LIMIT_DEG || !covered.is_some_and(|c| c >= 0.95) {
            bad.push(format!("({x}, {y}): after {after:+.2} degrees, covered {covered:?}"));
        }
    }
    assert!(bad.is_empty(), "a steady picture with its view left turned on the screen or uncovered at {} of 9 points: {bad:?}", bad.len());
}

/// The limit of `steady_view_keeps_a_picture_upright_on_a_noisy_field` (degrees; the main session's S4c decision,
/// acceptance a.): the mean up after the levelling within this of the screen's up.
const NOISY_FIELD_LIMIT_DEG: f64 = 2.0;

/// One placement of `noisy_field_cases`: the grid point and the projector.
type NoisyCase = ((f32, f32), Projector);

/// The fixture of `steady_view_keeps_a_picture_upright_on_a_noisy_field`: the field, the view (unit, into the screen)
/// and the nine placements (point, legacy-flag projector without a view) whose up is the screen's up carried along it.
fn noisy_field_cases() -> (Model, Vec3, Vec<NoisyCase>) {
    let model = Model::new(rough_field(60, 0.5, 11), 128);
    let (sy, cy) = 0.6f32.sin_cos();
    let (sp, cp) = 0.35f32.sin_cos();
    // The default camera's eye direction in a Y-up world, the XY field's normal taken as the world's Z.
    let v = -Vec3::new(cp * sy, sp, cp * cy);
    let screen_right = v.cross(Vec3::Y).normalize();
    let screen_up = screen_right.cross(v);
    let up = (screen_up - v * (screen_up.z / v.z)).normalize();
    let half = Vec2::new(14.0, 7.0);
    let mut cases = Vec::new();
    for (x, y) in [(-4.0f32, -4.0f32), (0.0, -4.0), (4.0, -4.0), (-4.0, 0.0), (0.0, 0.0), (4.0, 0.0), (-4.0, 4.0), (0.0, 4.0), (4.0, 4.0)] {
        let at = Vec3::new(x + 0.37, y + 0.21, 0.0);
        let hit = cast(&model, &Ray::new(at - v * 50.0, v)).expect("the field");
        cases.push(((x, y), wrapped(hit.position, Vec3::Z, up, half)));
    }
    (model, v, cases)
}

/// Fixer of S6 (check-S6.md "Fixer", option (d) for the main session; not built): a steady build with a view whose
/// levelling clamps is laid again with the carried anchor frame turned by minus the mean angle it measured
/// (`seed_turn_knob`), and once more by the second build's own mean angle when that one clamps too; the last build's
/// levelling takes the rest. Prints per placement the first and the re-seeded builds' level before / turn / after,
/// covered, seams, flipped and parameterization time (test profile), the no-view build's for comparison and the check's
/// option (b) on these relaxed builds: the view kept, the anchor frame laid by the shortest arc (`set_arc`). Fixtures:
/// the noisy field's nine points, and with `WTE_S6_SWEEP` (as `measure_fixer_s6_view_mechanism`, `WTE_S6_ONLY`, Jump
/// off) the sweep's placements turned by -8 .. 8 degrees.
/// `cargo test -p wte_core --lib measure_fixer_s6_reseed_when_clamped -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "fixer-S6 measurement"]
fn measure_fixer_s6_reseed_when_clamped() {
    use crate::doc_build::TextureChoice;
    use crate::wrap_param::seed_turn_knob;
    use base::level_knob;
    type Row = (Option<(f64, f64, f64)>, f32, u32, u32, f64);
    let run = |build: &dyn Fn(&Projector) -> Option<WrapParam>, q: &Projector, seed_deg: f64, arc: bool| -> Option<Row> {
        seed_turn_knob::set(seed_deg);
        seed_turn_knob::set_arc(arc);
        let _ = level_knob::take();
        let w = build(q);
        seed_turn_knob::set(0.0);
        seed_turn_knob::set_arc(false);
        let rec = level_knob::take().map(|(b, t, a)| (b.phi.to_degrees(), t.to_degrees(), a.phi.to_degrees()));
        let w = w?;
        let s = w.stats_for(q);
        Some((rec, s.covered, s.seams, s.flipped, s.micros as f64 / 1e3))
    };
    let fmt = |r: &Option<Row>| match r {
        None => "no parameterization".to_owned(),
        Some((l, c, s, f, ms)) => format!(
            "{} cov {c:.4} seams {s} flip {f} {ms:.0} ms",
            l.map_or_else(|| "not levelled".to_owned(), |(b, t, a)| format!("{b:+.2} / {t:+.2} / {a:+.2}"))
        ),
    };
    let clamped = |r: &Option<Row>| r.as_ref().and_then(|r| r.0).filter(|l| l.2.abs() > 0.5).map(|l| l.0);
    let case = |name: &str, build: &dyn Fn(&Projector) -> Option<WrapParam>, p: &Projector, view: Vec3| {
        let with = Projector { steady: true, lock_view: Some(view), ..*p };
        let first = run(build, &with, 0.0, false);
        let no_view = run(build, &Projector { steady: true, lock_view: None, ..*p }, 0.0, false);
        let arc = run(build, &with, 0.0, true);
        let mut line = format!("| {name} | {} | {} | {} |", fmt(&first), fmt(&no_view), fmt(&arc));
        let mut seed = 0.0;
        let mut last = first;
        for _ in 0..2 {
            let Some(before) = clamped(&last) else { break };
            seed -= before;
            last = run(build, &with, seed, false);
            line.push_str(&format!(" seed {seed:+.1}: {} |", fmt(&last)));
        }
        println!("{line}");
    };
    println!("| placement | view (level before / turn / after) | no view | (b): shortest arc, view levelling | re-seeded ... |");
    println!("|---|---|---|---|---|");
    let src = cells();
    let (model, v, cases) = noisy_field_cases();
    for ((x, y), p) in &cases {
        case(&format!("noisy field ({x}, {y})"), &|q| model.param(&src, q), p, v);
    }
    let Ok(list) = std::env::var("WTE_S6_SWEEP") else {
        return;
    };
    let only: Vec<String> = std::env::var("WTE_S6_ONLY").map(|s| s.split(',').map(str::to_owned).collect()).unwrap_or_default();
    let bits3 = |s: &str| -> Vec<f32> { s.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect() };
    let mut loaded: Option<(String, crate::document::Document, WrapMesh)> = None;
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let path = f[0];
        if f[2] == "true" || !(only.is_empty() || only.iter().any(|o| path.contains(o.as_str()))) {
            continue;
        }
        if loaded.as_ref().is_none_or(|l| l.0 != path) {
            let m = crate::import::import_from_path(std::path::Path::new(path), &Default::default(), &crate::progress::NoProgress).expect("the model");
            let n = m.mesh.sets.len();
            let doc = crate::document::Document::from_import(m, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
            let graph = WrapMesh::build(&doc.mesh);
            loaded = Some((path.to_owned(), doc, graph));
        }
        let (_, doc, graph) = loaded.as_ref().unwrap();
        let g: Vec<Vec<f32>> = f[1].split(';').map(bits3).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: false, overlap: false };
        p.flip_x = f[3] == "true";
        p.flip_y = f[4] == "true";
        let b = doc.mesh.bounds;
        let distance = b.diagonal() * 0.5 / (std::f32::consts::FRAC_PI_4 * 0.5).sin() * 1.15;
        let (sy, cy) = 0.6f32.sin_cos();
        let (sp, cp) = 0.35f32.sin_cos();
        let eye = b.center() + distance * Vec3::new(cp * sy, sp, cp * cy);
        let Some(view) = f.get(6).copied().map(bits3).map(|o| (Vec3::new(o[0], o[1], o[2]) - eye).normalize()) else { continue };
        let maps = doc.texel_maps();
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        let build = |q: &Projector| crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, graph, &maps, src.size(), q);
        for k in -4i32..=4 {
            case(&format!("{name} turn {}", 2 * k), &build, &p.rotated((2.0 * k as f32).to_radians()), view);
        }
    }
}

/// Checker of S2 (check-S2.md finding 2, the sweep's `tiles300`: 90,000 separate quads with gaps): a picture over a
/// floor of separate tiles (24 x 24 tiles of 0.09 with gaps of 0.01, each its own part), centred on a tile and in a
/// gap, Jump small gaps off and on, stays case B with the legacy layout. With the builder's seed rule the triangle
/// nearest the axis could lie on a neighbouring tile: case D grew the layout from that tile and moved it by a "hole
/// offset" through the gap (`tiles300`, Jump on: covered 0.852 against the legacy 0.937, `anchor_shift` 0.148; here
/// the centre (0.095, 0.03), Jump off, was case D).
#[test]
fn steady_separate_tiles_keep_the_legacy_layout() {
    let src = ring_src();
    let mut tris = Vec::new();
    for j in 0..24 {
        for i in 0..24 {
            let (x0, y0) = (-1.2 + 0.1 * i as f32, -1.2 + 0.1 * j as f32);
            let (u0, v0) = (0.01 + 0.04 * i as f32, 0.01 + 0.04 * j as f32);
            tris.extend(flat_grid_at(x0, y0, 0.09, 2, 0.0, [u0, u0 + 0.035, v0, v0 + 0.035]));
        }
    }
    let model = Model::new(pl_textured("Tiles", tris), 256);
    let mut builds = 0;
    for jump in [false, true] {
        for (ox, oy) in [(0.045f32, 0.045f32), (0.095, 0.03), (0.0, 0.0), (-0.004, 0.071), (0.013, -0.097), (0.33, 0.21), (-0.27, -0.13), (0.049, 0.051)] {
            let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..wrapped(Vec3::new(ox, oy, 0.0), Vec3::Z, Vec3::Y, Vec2::new(0.3, 0.2)) };
            let legacy = model.param(&src, &p).expect("legacy");
            let st = model.param(&src, &steady(p)).expect("steady");
            let what = format!("Jump {jump}, centre ({ox}, {oy})");
            println!("tiles, {what}: case {:?}, {:?}", st.steady_case(), st.steady_info());
            assert!(matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: case {:?}", st.steady_case());
            assert_eq!(layout_print(&st), layout_print(&legacy), "{what}: the steady layout differs from the legacy one");
            builds += 1;
        }
    }
    assert_eq!(builds, 16);
}

// ======================================================================================================================
// S3 (STEADY_WRAP_PLAN 5 S3, the main session's decisions of 2026-11-30 / 2026-12-01 in steady_s3_decision.txt):
// islands pressed onto the base, the anchor off the islands, the converged relaxation of every steady build, the hole
// the axis runs through filled for S5, the owner test skipped on pressed triangles.
// ======================================================================================================================

use crate::wrap_param::converge_knob;

/// A legacy build of `p` relaxed to convergence as a steady build is (`converge_knob`): the legacy collect and anchor
/// with the steady relaxation, the reference of every steady case A / B build.
pub(crate) fn converged_legacy(model: &Model, src: &PremulMips, p: &Projector) -> Option<WrapParam> {
    converge_knob::set(true);
    let w = model.param(src, &Projector { steady: false, ..*p });
    converge_knob::set(false);
    w
}

/// The dome alone of `dome_antenna_seg(_, r, h, seg)`: the `Separate` model with its rod hidden (`dome_alone` for any
/// tessellation).
pub(crate) fn dome_alone_seg(r: f32, h: f32, seg: u32) -> Model {
    let model = Model::new(samples::dome_antenna_seg(Antenna::Separate, r, h, seg), 256);
    let hide = TriMask::from_fn(model.mesh.tri_count(), |t| on_rod(&model.mesh, t, r));
    Model { mesh: model.mesh.clone(), bvh: model.bvh.with_hidden(Some(std::sync::Arc::new(hide))), maps: model.maps.clone() }
}

/// The steady placements of the ring picture (half 0.35) on `dome_antenna_seg(kind, r, h, _)` for S3: "tip" (the
/// cursor on the rod's tip from straight above, where the probe keeps the tip: origin on the tip, out +Y), "side" (the
/// cursor on the rod's side 0.15 up from 45 degrees: origin on the side, the probe's normal), "side, probe" (the same
/// cursor through the whole probe: the origin dropped to the rod's foot), "beside" (the cursor 0.25 hw from the axis
/// from above). A placement whose aim misses (no rod) is left out.
pub(crate) fn s3_placements(model: &Model, kind: Antenna, r: f32, h: f32, jump: bool) -> Vec<(&'static str, Projector)> {
    s3_placements_at(model, kind, r, h, jump, 0.35)
}

/// `s3_placements` with the picture's half size `half` (hand test 27).
pub(crate) fn s3_placements_at(model: &Model, kind: Antenna, r: f32, h: f32, jump: bool, half: f32) -> Vec<(&'static str, Projector)> {
    let mut out: Vec<(&'static str, Projector)> = s2_placements_at(model, kind, r, h.clamp(0.15, 0.3), jump, half).into_iter().filter(|e| e.0 != "side, old").collect();
    if let Some((p, _, _)) = ring_placement_at(model, kind, r, h, Aim::Beside, jump, half) {
        out.push(("beside", p));
    }
    // "tip" with the rod's real height (s2_placements aims at foot + h).
    if let Some((p, _, _)) = ring_placement_at(model, kind, r, h, Aim::Tip, jump, half) {
        out.retain(|e| e.0 != "tip");
        out.insert(0, ("tip", p));
    }
    out.into_iter().map(|(w, p)| (w, steady(p))).collect()
}

/// One S3 ring row: the steady build of `p` on `model` against the converged dome alone `alone` centred on O*, both
/// measured about the dome's radius through O* (`ring_about`).
#[derive(Clone, Debug)]
pub(crate) struct RingRow {
    pub(crate) case: Option<SteadyCase>,
    pub(crate) info: SteadyInfo,
    pub(crate) stats: WrapStats,
    pub(crate) ring: [Ring; 2],
    pub(crate) alone: [Ring; 2],
    pub(crate) o_star: DVec3,
    pub(crate) ms: f64,
}

pub(crate) fn ring_row(model: &Model, alone: &Model, src: &PremulMips, p: &Projector, r: f32) -> RingRow {
    let started = Instant::now();
    let w = model.param(src, p).expect("a parameterization");
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let o_star = fit_of(model, p, testkit::reach(&w)).o_star;
    let q = Projector { origin: o_star.as_vec3(), ..*p };
    let w0 = alone.param(src, &q).expect("the dome alone");
    let c = o_star.normalize();
    let hw = p.half_size.x.abs();
    let ring = [0.5f32, 0.8].map(|rho| ring_about(&model.mesh, &w, hw, rho, r, c));
    let alone_ring = [0.5f32, 0.8].map(|rho| ring_about(&alone.mesh, &w0, hw, rho, r, c));
    RingRow { case: w.steady_case(), info: w.steady_info(), stats: w.stats(), ring, alone: alone_ring, o_star, ms }
}

/// S3 measurement: the ring rows of every fixture of `steady_ring_is_round_over_an_antenna` with the timings.
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_rings() {
    let src = ring_src();
    let r: f32 = std::env::var("WTE_S3_R").ok().and_then(|v| v.parse().ok()).unwrap_or(0.04);
    println!("| seg | kind | h | Jump | aim | case | islands (tris) | refused | shift | roundness 0.5 / 0.8 | alone 0.5 / 0.8 | mean / alone 0.5 / 0.8 | centre off 0.5 / 0.8 | none | rod | seams | flipped | cg | ms | legacy roundness 0.5 / 0.8 (none+rod) |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    let segs: Vec<u32> = std::env::var("WTE_S3_SEGS").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![48]);
    let heights: Vec<f32> = std::env::var("WTE_S3_HEIGHTS").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![0.3]);
    for &seg in &segs {
        for &h in &heights {
            let alone = dome_alone_seg(r, h, seg);
            for kind in [Antenna::Welded, Antenna::Separate] {
                let model = Model::new(samples::dome_antenna_seg(kind, r, h, seg), 256);
                let only = |v: &str, x: &str| std::env::var(v).map_or(true, |f| f == x);
                if !only("WTE_S3_KIND", &format!("{kind:?}")) {
                    continue;
                }
                for jump in [false, true] {
                    if !only("WTE_S3_JUMP", &jump.to_string()) {
                        continue;
                    }
                    for (what, p) in s3_placements(&model, kind, r, h, jump) {
                        if !only("WTE_S3_AIM", what) {
                            continue;
                        }
                        let row = ring_row(&model, &alone, &src, &p, r);
                        let legacy = model.param(&src, &Projector { steady: false, ..p }).expect("legacy");
                        let (l5, l8) = (ring_stats(&model.mesh, &legacy, 0.35, 0.5, r), ring_stats(&model.mesh, &legacy, 0.35, 0.8, r));
                        println!(
                            "| {seg} | {kind:?} | {h} | {jump} | {what} | {:?} | {} ({}) | {} | {:.4} | {:.4} / {:.4} | {:.4} / {:.4} | {:+.4} / {:+.4} | {:.4} / {:.4} | {} / {} | {} / {} | {} {:?} | {} | {} | {:.1} | {:.3} / {:.3} ({} / {}) |",
                            row.case,
                            row.info.islands,
                            row.info.island_tris,
                            row.info.refused,
                            row.info.anchor_shift,
                            row.ring[0].roundness,
                            row.ring[1].roundness,
                            row.alone[0].roundness,
                            row.alone[1].roundness,
                            row.ring[0].mean / row.alone[0].mean - 1.0,
                            row.ring[1].mean / row.alone[1].mean - 1.0,
                            row.ring[0].centre_off,
                            row.ring[1].centre_off,
                            row.ring[0].none,
                            row.ring[1].none,
                            row.ring[0].on_rod,
                            row.ring[1].on_rod,
                            row.stats.seams,
                            row.stats.seams_by_rule,
                            row.stats.flipped,
                            row.stats.cg_iters,
                            row.ms,
                            l5.roundness,
                            l8.roundness,
                            l5.none + l5.on_rod,
                            l8.none + l8.on_rod,
                        );
                    }
                }
            }
        }
    }
}

/// One timed build: (param ms from `WrapStats::micros`, relax-phase ms from `phase_times`, CG iterations).
fn timed(model: &Model, src: &PremulMips, p: &Projector) -> Option<(f64, f64, u32)> {
    let _ = crate::wrap_param::phase_times::take();
    let w = model.param(src, p)?;
    let phases = crate::wrap_param::phase_times::take();
    Some((w.stats().micros as f64 / 1e3, phases[2] as f64 / 1e3, w.stats().cg_iters))
}

/// One timed build's (total ms, relax-phase ms, CG iterations).
type Timed = (f64, f64, u32);

/// Best of `n` interleaved (legacy, steady) runs: ((legacy total, relax, cg), (steady total, relax, cg)).
fn best_pair(model: &Model, src: &PremulMips, p: &Projector, n: u32) -> Option<(Timed, Timed)> {
    let sp = steady(*p);
    let lp = Projector { steady: false, ..*p };
    let (mut l, mut s) = ((f64::INFINITY, f64::INFINITY, 0u32), (f64::INFINITY, f64::INFINITY, 0u32));
    for _ in 0..n {
        let a = timed(model, src, &lp)?;
        let b = timed(model, src, &sp)?;
        l = (l.0.min(a.0), l.1.min(a.1), a.2);
        s = (s.0.min(b.0), s.1.min(b.1), b.2);
    }
    Some((l, s))
}

/// The dome fixtures of S3's timing table: the plain dome at its pole, the welded and the separate rod (r 0.04, h 0.3)
/// with the centre on the tip, through the probe at the side and beside, Jump off and on.
fn s3_dome_timing_cases() -> Vec<(String, Model, Vec<Projector>)> {
    let (r, h) = (0.04f32, 0.3f32);
    let mut out = Vec::new();
    let none = Model::new(samples::dome_antenna_with(Antenna::None, r, h), 256);
    let pole: Vec<Projector> = [false, true].iter().map(|&j| Projector { wrap: WrapOptions { jump_gaps: j, overlap: false }, ..wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)) }).collect();
    out.push(("dome alone (None), pole".to_owned(), none, pole));
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 256);
        let mut ps = Vec::new();
        for jump in [false, true] {
            ps.extend(s3_placements(&model, kind, r, h, jump).into_iter().filter(|e| e.0 != "side").map(|e| Projector { steady: false, ..e.1 }));
        }
        out.push((format!("dome {kind:?}"), model, ps));
    }
    out
}

/// S3 timing (decision: steady builds relax to convergence; the user accepted about 2x the wrap time on curved surfaces;
/// the worst case is capped at 2.5x): per mesh of the perf list (WA7's and check:A's) and the dome fixtures, the worst
/// steady / legacy ratio of the parameterization time and of the relax phase, best of three interleaved runs, and the
/// totals. Serial: `cargo test -p wte_core --lib measure_s3_times -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_times() {
    let src = cells();
    let ring = ring_src();
    let mut lists = s3_dome_timing_cases().into_iter().map(|e| (e.0, e.1, e.2, true)).collect::<Vec<_>>();
    if std::env::var("WTE_S3_DOME_ONLY").is_err() {
        lists.extend(perf_list().into_iter().map(|e| (e.0, e.1, e.2, false)));
    }
    println!("| mesh | placements | relaxed | legacy ms (sum) | steady ms (sum) | ratio | worst total ratio (legacy / steady ms) | worst relax ratio (legacy / steady relax ms, cg) |");
    println!("|---|---|---|---|---|---|---|---|");
    let (mut all_l, mut all_s) = (0.0, 0.0);
    let mut worst_total = (0.0f64, String::new());
    let mut worst_relax = (0.0f64, String::new());
    for (name, model, ps, dome) in lists {
        let pic = if dome { &ring } else { &src };
        let (mut sl, mut ss, mut relaxed) = (0.0, 0.0, 0);
        let mut wt = (0.0f64, 0.0, 0.0);
        let mut wr = (0.0f64, 0.0, 0.0, 0u32, 0u32);
        for p in &ps {
            let Some((l, s)) = best_pair(&model, pic, p, 3) else { continue };
            sl += l.0;
            ss += s.0;
            if l.1 > 0.0 || s.1 > 0.0 {
                relaxed += 1;
            }
            let rt = s.0 / l.0;
            if rt > wt.0 {
                wt = (rt, l.0, s.0);
            }
            // The relax ratio only where the legacy relax phase took at least 1 ms (below that the clock's noise).
            if l.1 >= 1.0 {
                let rr = s.1 / l.1;
                if rr > wr.0 {
                    wr = (rr, l.1, s.1, l.2, s.2);
                }
            }
            if rt > worst_total.0 {
                worst_total = (rt, format!("{name} {:?} {:?}: {:.2} / {:.2} ms", p.half_size, p.wrap, l.0, s.0));
            }
            if l.1 >= 1.0 && s.1 / l.1 > worst_relax.0 {
                worst_relax = (s.1 / l.1, format!("{name} {:?} {:?}: relax {:.2} / {:.2} ms, cg {} / {}", p.half_size, p.wrap, l.1, s.1, l.2, s.2));
            }
        }
        all_l += sl;
        all_s += ss;
        println!(
            "| {name} | {} | {relaxed} | {sl:.1} | {ss:.1} | {:.3} | {:.2} ({:.2} / {:.2}) | {:.2} ({:.2} / {:.2}, {} / {}) |",
            ps.len(),
            ss / sl,
            wt.0,
            wt.1,
            wt.2,
            wr.0,
            wr.1,
            wr.2,
            wr.3,
            wr.4
        );
    }
    println!("all: legacy {all_l:.1} ms, steady {all_s:.1} ms ({:.3} x)", all_s / all_l);
    println!("worst total ratio {:.2}: {}", worst_total.0, worst_total.1);
    println!("worst relax ratio {:.2}: {}", worst_relax.0, worst_relax.1);
}

/// S3 measurement: the steady ring at the pole of the plain dome (`dome_antenna_seg(None, ..)`, the decision's new
/// test) on 48 / 64 / 96 segments and two frame orientations: roundness at 0.5 / 0.8, CG iterations and the
/// parameterization's time (run it with the `WTE_TEST_STEADY_*` knobs to see the convergence), the legacy ring next to it.
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_dome_alone() {
    let src = ring_src();
    println!("| seg | frame up | steady roundness 0.5 / 0.8 | cg | ms | relax ms | legacy roundness 0.5 / 0.8 | legacy ms |");
    println!("|---|---|---|---|---|---|---|---|");
    for seg in [48u32, 64, 96] {
        let model = Model::new(samples::dome_antenna_seg(Antenna::None, 0.04, 0.3, seg), 256);
        for up in [Vec3::NEG_Z, Vec3::new(1.0, 0.0, -1.0).normalize()] {
            let p = steady(wrapped(Vec3::Y, Vec3::Y, up, Vec2::splat(0.35)));
            let (mut best, mut relax_ms) = (f64::INFINITY, f64::INFINITY);
            let mut w = None;
            for _ in 0..3 {
                let _ = crate::wrap_param::phase_times::take();
                let x = model.param(&src, &p).expect("steady");
                relax_ms = relax_ms.min(crate::wrap_param::phase_times::take()[2] as f64 / 1e3);
                best = best.min(x.stats().micros as f64 / 1e3);
                w = Some(x);
            }
            let w = w.unwrap();
            let lp = Projector { steady: false, ..p };
            let mut lbest = f64::INFINITY;
            let mut l = None;
            for _ in 0..3 {
                let x = model.param(&src, &lp).expect("legacy");
                lbest = lbest.min(x.stats().micros as f64 / 1e3);
                l = Some(x);
            }
            let l = l.unwrap();
            let c = DVec3::Y;
            let (a, b) = (ring_about(&model.mesh, &w, 0.35, 0.5, 0.04, c), ring_about(&model.mesh, &w, 0.35, 0.8, 0.04, c));
            let (la, lb) = (ring_about(&model.mesh, &l, 0.35, 0.5, 0.04, c), ring_about(&model.mesh, &l, 0.35, 0.8, 0.04, c));
            println!(
                "| {seg} | {up:.2} | {:.4} / {:.4} | {} | {best:.1} | {relax_ms:.1} | {:.4} / {:.4} | {lbest:.1} |",
                a.roundness,
                b.roundness,
                w.stats().cg_iters,
                la.roundness,
                lb.roundness
            );
        }
    }
}

/// `p` turned by `deg` degrees about its own `out` axis (the second frame orientation of the S3 rows).
pub(crate) fn turned(p: Projector, deg: f32) -> Projector {
    let out = p.axes().2;
    Projector { rotation: (glam::Quat::from_axis_angle(out, deg.to_radians()) * p.rotation).normalize(), ..p }
}

/// Runs `f` over `items` on up to 8 scoped threads (test-side only: each row is an independent parameterization; the
/// results come back in the items' order).
fn par_rows<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = items.len();
    let threads = 8usize.min(n.max(1));
    let mut out: Vec<Option<R>> = (0..n).map(|_| None).collect();
    std::thread::scope(|s| {
        let f = &f;
        let chunks: Vec<_> = out.chunks_mut(n.div_ceil(threads).max(1)).zip(items.chunks(n.div_ceil(threads).max(1))).collect();
        for (o, it) in chunks {
            s.spawn(move || {
                for (slot, item) in o.iter_mut().zip(it) {
                    *slot = Some(f(item));
                }
            });
        }
    });
    out.into_iter().map(|r| r.expect("a row")).collect()
}

/// `steady_ring_is_round_over_an_antenna` (plan S3; limits of the main session's decision): the ring picture (half
/// 0.35) on a dome with a rod, the centre on the rod's tip, on its side (the probe's normal, the origin on the side and
/// dropped to the foot) and beside it, at 0.5 and 0.8 of the half size: roundness at most the converged same-mesh dome
/// alone's + 0.02, the mean radius within 2 %, no sample off the surface or on the rod, no seam. Rows: the welded and
/// the separate rod x Jump small gaps off / on x the four aims on the 48-segment dome (r 0.04, h 0.3); and the welded rod
/// (Jump off) and the separate rod (Jump on) x 48 / 64 / 96 segments x h / r 7.5 (r 0.04) and 25 (r 0.012, h 0.3: a
/// rod of r 0.04 and h 1.0 is taller than the base fit's capsule and is not an island, build-S3.md) x both frame
/// orientations (as placed and turned by 45 degrees) x tip, side through the probe, beside. Old path (E0 row 5: the old
/// placements on the tip and the side with the legacy layout): roundness at least 2 x (the dome alone's + 0.02) at both
/// radii, or no ring sample on the dome at a radius.
#[test]
fn steady_ring_is_round_over_an_antenna() {
    let src = ring_src();
    struct Row {
        what: String,
        model: usize,
        alone: usize,
        r: f32,
        p: Projector,
    }
    let mut models: Vec<Model> = Vec::new();
    let mut alones: Vec<Model> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let h = 0.3f32;
    let add = |seg: u32, r: f32, kinds: &[(Antenna, bool)], aims: &[&str], frames: &[f32], models: &mut Vec<Model>, alones: &mut Vec<Model>, rows: &mut Vec<Row>| {
        alones.push(dome_alone_seg(r, h, seg));
        let a = alones.len() - 1;
        for &(kind, jump) in kinds {
            let model = Model::new(samples::dome_antenna_seg(kind, r, h, seg), 256);
            let placements = s3_placements(&model, kind, r, h, jump);
            models.push(model);
            let m = models.len() - 1;
            for (what, p) in placements {
                if !aims.contains(&what) {
                    continue;
                }
                for &deg in frames {
                    rows.push(Row { what: format!("{seg} seg, r {r}, {kind:?}, Jump {jump}, {what}, frame +{deg}"), model: m, alone: a, r, p: turned(p, deg) });
                }
            }
        }
    };
    let all_aims = ["tip", "side", "side, probe", "beside"];
    add(48, 0.04, &[(Antenna::Welded, false), (Antenna::Welded, true), (Antenna::Separate, false), (Antenna::Separate, true)], &all_aims, &[0.0], &mut models, &mut alones, &mut rows);
    for seg in [48u32, 64, 96] {
        for r in [0.04f32, 0.012] {
            add(seg, r, &[(Antenna::Welded, false), (Antenna::Separate, true)], &["tip", "side, probe", "beside"], &[0.0, 45.0], &mut models, &mut alones, &mut rows);
        }
    }
    let results = par_rows(&rows, |row| ring_row(&models[row.model], &alones[row.alone], &src, &row.p, row.r));
    let mut failures: Vec<String> = Vec::new();
    let mut worst = (f64::NEG_INFINITY, String::new());
    for (row, res) in rows.iter().zip(&results) {
        for (k, rho) in [0.5f32, 0.8].iter().enumerate() {
            let (a, b) = (res.ring[k], res.alone[k]);
            let over = a.roundness - b.roundness;
            if over > worst.0 {
                worst = (over, format!("{} ring {rho}", row.what));
            }
            if over > 0.02 {
                failures.push(format!("{} ring {rho}: roundness {:.4} against the dome alone's {:.4}", row.what, a.roundness, b.roundness));
            }
            if (a.mean / b.mean - 1.0).abs() > 0.02 {
                failures.push(format!("{} ring {rho}: mean {:.4} against {:.4}", row.what, a.mean, b.mean));
            }
            if a.none > 0 || a.on_rod > 0 {
                failures.push(format!("{} ring {rho}: {} off the surface, {} on the rod", row.what, a.none, a.on_rod));
            }
        }
        if res.stats.seams > 0 {
            failures.push(format!("{}: seams {:?}", row.what, res.stats.seams_by_rule));
        }
        let pressed = row.what.contains("Welded") || row.what.contains("Separate, Jump true");
        if pressed && (res.case != Some(SteadyCase::C) || res.info.islands != 1) {
            failures.push(format!("{}: case {:?}, {:?} (an island pressed expected)", row.what, res.case, res.info));
        }
    }
    println!("{} rows; the worst roundness over the dome alone: {:+.4} ({})", rows.len(), worst.0, worst.1);
    // Old path: the old placements (`ring_placement`, the legacy layout) on the 48-segment fixture, h / r 7.5.
    let (r, h) = (0.04f32, 0.3f32);
    let alone = dome_alone_seg(r, h, 48);
    for (kind, jump) in [(Antenna::Welded, false), (Antenna::Separate, false), (Antenna::Separate, true)] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 256);
        for aim in [Aim::Tip, Aim::Side] {
            let (old, _, _) = ring_placement(&model, kind, r, h, aim, jump).expect("a placement");
            let w = model.param(&src, &old).expect("legacy");
            let st = model.param(&src, &steady(old)).expect("steady");
            let o_star = fit_of(&model, &steady(old), testkit::reach(&st)).o_star;
            let w0 = alone.param(&src, &Projector { origin: o_star.as_vec3(), ..steady(old) }).expect("the dome alone");
            for rho in [0.5f32, 0.8] {
                let a = ring_stats(&model.mesh, &w, 0.35, rho, r);
                let b = ring_about(&alone.mesh, &w0, 0.35, rho, r, o_star.normalize());
                let gone = a.none + a.on_rod == 64;
                println!("old path, {kind:?}, Jump {jump}, {aim:?}, ring {rho}: roundness {:.3} (limit >= {:.3}), off the dome {}", a.roundness, 2.0 * (b.roundness + 0.02), a.none + a.on_rod);
                if !(gone || a.roundness >= 2.0 * (b.roundness + 0.02)) {
                    failures.push(format!("old path {kind:?} Jump {jump} {aim:?} {rho}: roundness {} (dome alone {})", a.roundness, b.roundness));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// `steady_dome_alone_ring_is_round` (the main session's decision: "circles must come out round on domes WITH OR WITHOUT
/// a raised bit"): the ring picture centred on the plain dome's pole (`dome_antenna_seg(None, ..)`), 48 / 64 / 96
/// segments, both frame orientations: the steady ring's roundness at 0.5 and 0.8 is at most 0.05. Old path: the legacy
/// layout of the 48-segment dome at least 0.10 (E0: 0.31; the 64- and 96-segment legacy rings are printed).
#[test]
fn steady_dome_alone_ring_is_round() {
    let src = ring_src();
    let mut failures: Vec<String> = Vec::new();
    for seg in [48u32, 64, 96] {
        let model = Model::new(samples::dome_antenna_seg(Antenna::None, 0.04, 0.3, seg), 256);
        for up in [Vec3::NEG_Z, Vec3::new(1.0, 0.0, -1.0).normalize()] {
            let p = wrapped(Vec3::Y, Vec3::Y, up, Vec2::splat(0.35));
            let st = model.param(&src, &steady(p)).expect("steady");
            let legacy = model.param(&src, &p).expect("legacy");
            for rho in [0.5f32, 0.8] {
                let (a, b) = (ring_about(&model.mesh, &st, 0.35, rho, 0.04, DVec3::Y), ring_about(&model.mesh, &legacy, 0.35, rho, 0.04, DVec3::Y));
                println!("dome alone, {seg} segments, up {up:.2}, ring {rho}: steady {:.4} (case {:?}, cg {}), legacy {:.4}", a.roundness, st.steady_case(), st.stats().cg_iters, b.roundness);
                if a.roundness > 0.05 || a.none > 0 {
                    failures.push(format!("{seg} {up:?} {rho}: steady roundness {} ({} off the surface)", a.roundness, a.none));
                }
                if seg == 48 && b.roundness < 0.10 {
                    failures.push(format!("{seg} {up:?} {rho}: the old path's roundness is only {}", b.roundness));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// `steady_dome_layout_equals_the_dome_alone` (plan S3; limits of the main session's decision): every dome vertex beyond
/// the rod's radius + 10 % laid by both, the steady layout against the converged same-mesh dome alone centred on O*:
/// p95 at most 0.05 hw, max at most 0.10 hw (the converged noise floor at a 0.01 centre shift is 0.050). Welded rod (Jump
/// off) and separate rod (Jump on), the centre on the tip, through the probe at the side and beside, 48 / 64 / 96
/// segments. Old path (the old tip placement, the legacy layout, against the same dome alone): p95 at least 0.10 hw.
#[test]
fn steady_dome_layout_equals_the_dome_alone() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let mut failures: Vec<String> = Vec::new();
    for seg in [48u32, 64, 96] {
        let alone = dome_alone_seg(r, h, seg);
        for (kind, jump) in [(Antenna::Welded, false), (Antenna::Separate, true)] {
            let model = Model::new(samples::dome_antenna_seg(kind, r, h, seg), 256);
            for (what, p) in s3_placements(&model, kind, r, h, jump) {
                if what == "side" {
                    continue;
                }
                let w = model.param(&src, &p).expect("steady");
                let q = Projector { origin: fit_of(&model, &p, testkit::reach(&w)).o_star.as_vec3(), ..p };
                let w0 = alone.param(&src, &q).expect("the dome alone");
                let (p95, max, n) = dome_layout_diff(&model.mesh, &w, &alone.mesh, &w0, r, 0.35);
                println!("{seg} segments, {kind:?}, Jump {jump}, {what}: dome layout against the dome alone p95 {p95:.4} / max {max:.4} hw ({n} vertices)");
                if !(p95 <= 0.05 && max <= 0.10 && n > 100) {
                    failures.push(format!("{seg} {kind:?} {jump} {what}: p95 {p95} max {max} ({n})"));
                }
                if seg == 48 && what == "tip" {
                    let old = model.param(&src, &Projector { steady: false, ..p }).expect("legacy");
                    let (o95, omax, on) = dome_layout_diff(&model.mesh, &old, &alone.mesh, &w0, r, 0.35);
                    println!("  old path: p95 {o95:.4} / max {omax:.4} hw ({on} vertices; limit p95 >= 0.10)");
                    if !(o95 >= 0.10 || on == 0) {
                        failures.push(format!("old path {kind:?} {jump}: p95 {o95}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The ring's angle at local `(x, 0)`: the chord from the centre `c` (a point of the unit dome) to the surface point of
/// `(x, 0)` (reversed for `x < 0`), in the tangent plane at `c`, as an angle (degrees) about `c` from the frame's right
/// axis `right` (0 for a layout that keeps the picture's x axis); `None` off the surface or on the rod.
fn ring_angle(mesh: &MeshData, w: &WrapParam, x: f32, c: DVec3, right: DVec3, r: f32) -> Option<f64> {
    let sp = w.surface_of(mesh, Vec2::new(x, 0.0))?;
    if on_rod(mesh, sp.tri, r) {
        return None;
    }
    let v = (sp.position.as_dvec3() - c) * f64::from(x.signum());
    let v = v - c * v.dot(c);
    let rx = (right - c * right.dot(c)).normalize();
    let ry = c.cross(rx);
    (v.length() > 1e-9).then(|| v.dot(ry).atan2(v.dot(rx)).to_degrees())
}

/// `steady_centre_moves_do_not_reshape` (plan S3): the cursor at 9 points on and round the welded rod (from straight
/// above: the axis, 0.02 off it in four directions on the rod's top, 0.1 off it in four diagonal directions on the dome),
/// each through the probe (the Stamp tool's placement): the ring's centre within 0.02 hw of the probe's origin (about
/// the dome's radius through it), and the ring's angle (`ring_angle`: the chords from the centre to the picture's x axis
/// at -0.8 hw and +0.8 hw, in the tangent plane, against the frame's right axis) within 2 degrees over the 9
/// placements.
#[test]
fn steady_centre_moves_do_not_reshape() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 256);
    let cam = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
    let mut angles: Vec<f64> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let d = 0.02f32;
    let s = 0.1 / 2.0f32.sqrt();
    for off in [(0.0f32, 0.0f32), (d, 0.0), (-d, 0.0), (0.0, d), (0.0, -d), (s, s), (-s, s), (s, -s), (-s, -s)] {
        let at = Vec3::new(off.0, 2.0, off.1);
        let ray = cam.ray_through(at, 1.0);
        let probe = crate::footprint::footprint_probe_by(&|ray: &Ray| cast(&model, ray), &ray, cam.right, cam.up, 0.35).expect("a probe");
        let p = steady(wrapped(probe.origin, probe.normal, cam.up, Vec2::splat(0.35)));
        let w = model.param(&src, &p).expect("steady");
        let c = probe.origin.as_dvec3().normalize();
        let ring = ring_about(&model.mesh, &w, 0.35, 0.8, r, c);
        let right = p.axes().0.as_dvec3();
        let ang: Vec<f64> = [-0.8f32, 0.8].iter().filter_map(|&x| ring_angle(&model.mesh, &w, x * 0.35, c, right, r)).collect();
        println!("cursor {off:?}: origin {:?}, case {:?}, islands {}, ring centre {:.4} hw off the origin's radius, angles {ang:.3?}", probe.origin, w.steady_case(), w.steady_info().islands, ring.centre_off);
        if ring.centre_off > 0.02 {
            failures.push(format!("{off:?}: centre {} hw off", ring.centre_off));
        }
        if ang.len() != 2 {
            failures.push(format!("{off:?}: no ring angle"));
        }
        angles.extend(ang);
    }
    let spread = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max) - angles.iter().copied().fold(f64::INFINITY, f64::min);
    println!("ring angle spread over the 9 placements: {spread:.3} degrees (limit 2)");
    if spread > 2.0 {
        failures.push(format!("angle spread {spread}"));
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The rod's texels under the picture (owner a rod triangle, not gutter, picture point inside the rectangle): how many,
/// how many carry ink in `image`, and the largest distance of their picture points from the picture's centre.
fn rod_texels(model: &Model, w: &WrapParam, image: &PixelBuf, half: Vec2, r: f32) -> (usize, usize, f32) {
    let map = &model.maps[0];
    let (mut under, mut inked, mut far) = (0, 0, 0.0f32);
    for y in 0..map.height {
        for x in 0..map.width {
            let Some((tri, false)) = map.owner(x, y) else { continue };
            if !on_rod(&model.mesh, tri, r) {
                continue;
            }
            let Some(sp) = map.locate(&model.mesh, x, y) else { continue };
            let Some(q) = w.local_of(sp.tri, sp.bary) else { continue };
            if q.x.abs() <= half.x && q.y.abs() <= half.y {
                under += 1;
                inked += usize::from(image.get(x, y)[3] > 0);
                far = far.max(q.length());
            }
        }
    }
    (under, inked, far)
}

/// `steady_the_antenna_shows_the_middle_of_the_picture` (plan S3, D5): the welded rod (Jump off) and the separate rod
/// (Jump on), h / r 7.5 (r 0.04) and 25 (r 0.012), h 0.3, the centre on the tip (the steady build centres it on O*): at
/// least 0.98 of the rod's texels under the picture carry ink, their picture points lie within 1.5 r of the centre, and
/// the owner test drops none of them (the bake without owner grids inks the same texels: plan 3.5 item 7). Old path
/// (legacy, the centre 0.15 hw beside the welded rod, the same fixtures): the rod's ink share under 0.98 at h / r 7.5
/// (E0: 0.596) and a bare slit (`lost_cut` > 0) at h / r 25 or a share under 0.98 there.
#[test]
fn steady_the_antenna_shows_the_middle_of_the_picture() {
    let src = cells();
    let half = Vec2::splat(0.35);
    let h = 0.3f32;
    let mut failures: Vec<String> = Vec::new();
    for r in [0.04f32, 0.012] {
        for (kind, jump) in [(Antenna::Welded, false), (Antenna::Separate, true)] {
            let model = Model::new(samples::dome_antenna_with(kind, r, h), 1024);
            let (p, _, _) = ring_placement(&model, kind, r, h, Aim::Tip, jump).expect("the tip");
            let p = steady(p);
            let mut w = model.param(&src, &p).expect("steady");
            let image = model.bake(&w, &src, &p, BakeQuality::Full).remove(0);
            let (under, inked, far) = rod_texels(&model, &w, &image, half, r);
            for l in &mut w.layers {
                l.owner = None;
            }
            let free = model.bake(&w, &src, &p, BakeQuality::Full).remove(0);
            let (_, inked_free, _) = rod_texels(&model, &w, &free, half, r);
            let share = inked as f64 / under.max(1) as f64;
            println!("h / r {:.1}, {kind:?}, Jump {jump}: case {:?}, {:?}; rod texels under the picture {under}, inked {inked} ({share:.4}), without the owner test {inked_free}; farthest picture point {far:.4} (1.5 r = {:.4})", h / r, w.steady_case(), w.steady_info(), 1.5 * r);
            if !(under > 50 && share >= 0.98 && far <= 1.5 * r && inked == inked_free) {
                failures.push(format!("h/r {} {kind:?} {jump}: under {under}, inked {inked}, free {inked_free}, far {far}", h / r));
            }
        }
        // Old path.
        let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 1024);
        let x = 0.15 * half.x;
        let q = Vec3::new(x, (1.0 - x * x).sqrt(), 0.0);
        let p = wrapped(q, q, Vec3::NEG_Z, half);
        let w = model.param(&src, &p).expect("legacy");
        let image = model.bake(&w, &src, &p, BakeQuality::Full).remove(0);
        let (under, inked, _) = rod_texels(&model, &w, &image, half, r);
        let share = inked as f64 / under.max(1) as f64;
        println!("old path, h / r {:.1}, beside 0.15 hw: rod ink {share:.4} ({inked} of {under}), lost_cut {:.4}", h / r, w.stats().lost_cut);
        let failed = share < 0.98 || w.stats().lost_cut > 0.0;
        if !failed {
            failures.push(format!("old path h/r {}: share {share}, lost_cut {}", h / r, w.stats().lost_cut));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// S3 debugging: one ring row from the environment (`WTE_S3_SEG`, `WTE_S3_R`, `WTE_S3_KIND` Welded / Separate,
/// `WTE_S3_JUMP`, `WTE_S3_AIM`, `WTE_S3_DEG`).
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_case() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.to_owned());
    let seg: u32 = env("WTE_S3_SEG", "48").parse().unwrap();
    let r: f32 = env("WTE_S3_R", "0.04").parse().unwrap();
    let deg: f32 = env("WTE_S3_DEG", "0").parse().unwrap();
    let jump = env("WTE_S3_JUMP", "false") == "true";
    let kind = if env("WTE_S3_KIND", "Welded") == "Welded" { Antenna::Welded } else { Antenna::Separate };
    let aim = env("WTE_S3_AIM", "tip");
    let h = 0.3f32;
    let src = ring_src();
    let model = Model::new(samples::dome_antenna_seg(kind, r, h, seg), 256);
    let alone = dome_alone_seg(r, h, seg);
    for (what, p) in s3_placements(&model, kind, r, h, jump) {
        if what != aim {
            continue;
        }
        let p = turned(p, deg);
        let row = ring_row(&model, &alone, &src, &p, r);
        println!("{what}: case {:?}, {:?}\n  stats {:?}\n  ring {:?}\n  alone {:?}", row.case, row.info, row.stats, row.ring, row.alone);
        let w = model.param(&src, &p).unwrap();
        let w0 = alone.param(&src, &Projector { origin: row.o_star.as_vec3(), ..p }).unwrap();
        let (la, lb) = (dome_layout(&model.mesh, &w, r), dome_layout(&alone.mesh, &w0, r));
        let mut d: Vec<(f32, [u32; 3], Vec2, Vec2)> = la.iter().filter_map(|(k, a)| lb.get(k).map(|b| (a.distance(*b) / 0.35, *k, *a, *b))).collect();
        d.sort_by(|a, b| b.0.total_cmp(&a.0));
        for e in d.iter().take(6) {
            let pos = Vec3::from_array(e.1.map(f32::from_bits));
            println!("  diff {:.4} hw at {pos:?} (radius {:.4}): steady {:?}, alone {:?}", e.0, Vec2::new(pos.x, pos.z).length(), e.2, e.3);
        }
    }
}

/// A copy of `wrap_tests::cone_fan` (private to that module): a cone of radius 0.5 and height 1 about +Y, `seg` fan
/// triangles to the tip, one UV island.
fn s3_cone_fan(seg: u32) -> RawMesh {
    let ring = |i: u32| {
        let a = std::f32::consts::TAU * (i % seg) as f32 / seg as f32;
        (Vec3::new(0.5 * a.cos(), 0.0, -0.5 * a.sin()), Vec2::new(0.5 + 0.45 * a.cos(), 0.5 + 0.45 * a.sin()))
    };
    let tip = (Vec3::Y, Vec2::splat(0.5));
    let triangles = (0..seg)
        .map(|i| {
            let (a, b) = (ring(i), ring(i + 1));
            pl_tri([a.0, b.0, tip.0], [a.1, b.1, tip.1])
        })
        .collect();
    pl_textured("Cone", triangles)
}

/// `steady_cone_tip_and_cube_corner_keep_legacy_layout` (plan S3; WA23's fixtures): a cone tip and a cube corner under a
/// steady stamp are no islands (`islands == 0`, case A or B); the layout is the legacy collect and anchor relaxed the
/// same way (`converged_legacy`; bit-equal to the plain legacy layout where the seed is exact), and WA23's limits hold
/// with the flag on (one cut from the tip / corner, smear at most 0.5 %, the reachable coverage, at most 8 cut
/// triangles).
#[test]
fn steady_cone_tip_and_cube_corner_keep_legacy_layout() {
    let src = cells();
    let cases: Vec<(&str, RawMesh, Projector)> = vec![
        ("cone tip", s3_cone_fan(48), wrapped(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.4, 0.4))),
        ("cube corner", samples::seam_cube(1.5), wrapped(Vec3::new(0.55, 0.55, 0.75), Vec3::Z, Vec3::Y, Vec2::new(0.45, 0.45))),
    ];
    for (what, raw, p) in cases {
        let p = steady(p);
        let model = Model::new(raw.clone(), 256);
        let w = model.param(&src, &p).expect("steady");
        let converged = converged_legacy(&model, &src, &p).expect("legacy");
        println!("{what}: case {:?}, {:?}, relaxed {}", w.steady_case(), w.steady_info(), w.stats().relaxed);
        assert_eq!(w.steady_info().islands, 0, "{what}");
        assert!(matches!(w.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: {:?}", w.steady_case());
        assert_eq!(layout_print(&w), layout_print(&converged), "{what}: not the legacy collect and anchor");
        assert!(testkit::pressed(&w).iter().all(|l| l.is_empty()), "{what}: a layer without islands has no pressed flags");
        if !w.stats().relaxed {
            let plain = model.param(&src, &Projector { steady: false, ..p }).expect("legacy");
            assert_eq!(layout_print(&w), layout_print(&plain), "{what}: an exact seed is the legacy layout");
        }
        let (q, s, ink, doc, id) = crate::wrap_tests::r8_measure(raw, SIDE, p);
        let mut smear = (0usize, 0usize);
        for (set, layer) in doc.stamp_layers(id) {
            let st = doc.set(set).unwrap();
            let (a, b) = crate::wrap_tests::smear_counts(&doc.layer(layer).unwrap().to_dense(st.width, st.height));
            smear.0 += a;
            smear.1 += b;
        }
        let share = smear.1 as f64 / smear.0.max(1) as f64;
        println!("  WA23 with Steady wrap: {}, seams {:?}, smear {:.3} %, relaxed {}", crate::wrap_tests::r8_line(what, &q, &s, ink), s.seams_by_rule, 100.0 * share, s.relaxed);
        assert!(s.seams_by_rule[3] >= 1 || (!s.relaxed && s.cut_tris >= 1), "{what}: no cut from the tip: {s:?}");
        let reachable = if what == "cone tip" { 0.95 * 0.5 / 1.25f64.sqrt() } else { 0.70 };
        assert!(share <= 0.005 && s.covered as f64 >= reachable && s.cut_tris <= 8, "{what}: {s:?}");
    }
}

/// The picture's row direction at local `(x, y)` on the surface of a document's stamp (`stamp_wrap_surface` at
/// `x -+ d`), projected onto the plane across `n`, as an angle (degrees) about `n` from `refx`.
fn doc_row_angle(doc: &crate::document::Document, id: crate::ids::StampId, x: f32, y: f32, d: f32, n: DVec3, refx: DVec3) -> Option<f64> {
    let a = doc.stamp_wrap_surface(id, Vec2::new(x - d, y))?.position.as_dvec3();
    let b = doc.stamp_wrap_surface(id, Vec2::new(x + d, y))?.position.as_dvec3();
    let v = b - a;
    let v = v - n * v.dot(n);
    let ry = n.cross(refx);
    (v.length() > 0.5 * d as f64).then(|| v.dot(ry).atan2(v.dot(refx)).to_degrees())
}

/// `steady_riveted_plate` (plan S3; WA33's plate, the centre on the middle rivet's tip): the rivets under the picture are
/// pressed (islands), the ink lies in 0.95-1.10 of the picture's area, the picture's rows run along +X within 2 degrees
/// (a 5 x 5 grid of row samples between the rivets), no seam.
#[test]
fn steady_riveted_plate() {
    let h = 0.012f32;
    let p = steady(wrapped(Vec3::new(0.0, 0.0, h), Vec3::Z, Vec3::Y, Vec2::new(0.3, 0.3)));
    let (q, s, ink, doc, id) = crate::wrap_tests::r8_measure(samples::riveted_plate(h), SIDE, p);
    let info = doc.stamp_wrap_steady(id).expect("steady info");
    let mut worst = 0.0f64;
    for j in 0..5 {
        for i in 0..5 {
            let (x, y) = (-0.25 + 0.125 * i as f32 + 0.05, -0.25 + 0.125 * j as f32 + 0.05);
            if let Some(a) = doc_row_angle(&doc, id, x, y, 0.01, DVec3::Z, DVec3::X) {
                worst = worst.max(a.abs());
            }
        }
    }
    println!("riveted plate, steady: {}, {info:?}, seams {:?}, rows within {worst:.3} degrees of +X", crate::wrap_tests::r8_line("rivet tip", &q, &s, ink), s.seams_by_rule);
    assert!(info.islands >= 1, "{info:?}");
    assert!((0.95..=1.10).contains(&ink), "ink {ink}");
    assert!(worst <= 2.0, "rows {worst} degrees off");
    assert_eq!(s.seams, 0, "{s:?}");
}

/// A plane (outer radius 2, `y = 0`, facing +Y) with a welded bump of rim radius `rim` and height `h` at its middle,
/// lathed with `seg` segments; `top` = 0 for a cone (to the apex), else a flat top (a plateau). Profile steps at most
/// 0.05.
fn plane_with_bump(rim: f32, h: f32, top: bool, seg: u32) -> RawMesh {
    let mut profile: Vec<(f32, f32)> = Vec::new();
    let line = |out: &mut Vec<(f32, f32)>, a: (f32, f32), b: (f32, f32), first: bool| {
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let n = (len / 0.05).ceil().max(1.0) as u32;
        if first {
            out.push(a);
        }
        for k in 1..=n {
            let t = k as f32 / n as f32;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    };
    line(&mut profile, (2.0, 0.0), (rim, 0.0), true);
    if top {
        line(&mut profile, (rim, 0.0), (rim, h), false);
        line(&mut profile, (rim, h), (0.0, h), false);
    } else {
        line(&mut profile, (rim, 0.0), (0.0, h), false);
    }
    samples::lathe(&profile, seg, "Bump")
}

/// `steady_ledge_wall_and_big_cone_are_not_islands` (plan S3, D6): a step (`step_corner`: the picture on the floor next to
/// the block, whose top is a ledge running out of the picture), a wall at the picture's edge (the same block's wall 0.05
/// inside the picture, 0.05 from its border) and a cone covering 40 % of the picture: no island is pressed, and where
/// a part is flagged on a usable base fit (`base::features`) it is counted as refused.
#[test]
fn steady_ledge_wall_and_big_cone_are_not_islands() {
    let src = cells();
    let hw = 0.5f32;
    let cone_rim = hw * (0.4f32 * 4.0 / std::f32::consts::PI).sqrt();
    let cases: Vec<(&str, RawMesh, Projector)> = vec![
        ("step: the floor next to the block", samples::step_corner(), wrapped(Vec3::new(-0.1, 0.0, -0.1), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.3, 0.3))),
        ("a wall at the picture's edge", samples::step_corner(), wrapped(Vec3::new(-0.25, 0.0, 0.5), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.3, 0.3))),
        ("a cone covering 40 % of the picture", plane_with_bump(cone_rim, 0.3, false, 64), wrapped(Vec3::new(0.0, 0.3, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::splat(hw))),
    ];
    for (what, raw, p) in cases {
        let model = Model::new(raw, 256);
        let p = steady(p);
        let w = model.param(&src, &p).expect("steady");
        let info = w.steady_info();
        let fit = fit_of(&model, &p, testkit::reach(&w));
        let flagged = if fit.ok { base::features(&fit, &WrapMesh::build(&model.mesh), testkit::reach(&w), None).flagged.iter().filter(|&&f| f).count() } else { 0 };
        println!("{what}: case {:?}, {info:?}, flagged {flagged}", w.steady_case());
        assert_eq!(info.islands, 0, "{what}");
        assert!(matches!(w.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: {:?}", w.steady_case());
        if info.base_ok && flagged > 0 {
            assert!(info.refused >= 1, "{what}: the flagged part is not counted as refused");
        }
    }
}

/// A flat grid plate (`n x n` quads over -1..1, facing +Z) whose vertices inside a five-pointed star (outer radius
/// `outer`, inner radius `inner`, about the origin) are raised by `h`: a welded rod with a star-shaped section and five
/// deep notches.
fn star_plate(n: u32, outer: f32, inner: f32, h: f32) -> RawMesh {
    let star = |x: f32, y: f32| -> bool {
        let (r, a) = ((x * x + y * y).sqrt(), y.atan2(x));
        let sector = std::f32::consts::TAU / 5.0;
        let t = ((a.rem_euclid(sector)) / sector - 0.5).abs() * 2.0; // 0 at a point, 1 at a notch
        r <= outer + (inner - outer) * t
    };
    let at = |i: u32, j: u32| {
        let (x, y) = (-1.0 + 2.0 * i as f32 / n as f32, -1.0 + 2.0 * j as f32 / n as f32);
        Vec3::new(x, y, if star(x, y) { h } else { 0.0 })
    };
    let uv = |i: u32, j: u32| Vec2::new(0.02 + 0.96 * i as f32 / n as f32, 0.98 - 0.96 * j as f32 / n as f32);
    let mut tris = Vec::new();
    for j in 0..n {
        for i in 0..n {
            pl_quad_uv(&mut tris, [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], [uv(i, j), uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1)]);
        }
    }
    pl_textured("Star", tris)
}

fn pl_quad_uv(out: &mut Vec<crate::mesh::RawTriangle>, p: [Vec3; 4], q: [Vec2; 4]) {
    out.push(pl_tri([p[0], p[1], p[2]], [q[0], q[1], q[2]]));
    out.push(pl_tri([p[0], p[2], p[3]], [q[0], q[2], q[3]]));
}

/// `steady_a_folding_rim_is_refused` (plan S3, 3.5 item 5): a welded rod with a star-shaped section (five deep notches) on
/// a plate, the picture centred on it: no pressed triangle is ever stored folded (every stored pressed triangle has the
/// orientation of the island's majority in the layout); when the embedding would fold, the island is refused and the
/// build is the legacy collect and anchor (`converged_legacy`).
#[test]
fn steady_a_folding_rim_is_refused() {
    let src = cells();
    for (outer, inner, h) in [(0.3f32, 0.08f32, 0.3f32), (0.3, 0.03, 0.3)] {
        let model = Model::new(star_plate(96, outer, inner, h), 256);
        let p = steady(wrapped(Vec3::new(0.0, 0.0, h), Vec3::Z, Vec3::Y, Vec2::splat(0.7)));
        let w = model.param(&src, &p).expect("steady");
        let info = w.steady_info();
        let (mut pos, mut neg) = (0usize, 0usize);
        for ((tris, corners), pressed) in testkit::layers(&w).into_iter().zip(testkit::pressed(&w)) {
            for (k, c) in corners.iter().enumerate() {
                if !pressed.get(k).copied().unwrap_or(false) {
                    continue;
                }
                let _ = tris[k];
                let q = c.map(Vec2::from);
                let a = (q[1] - q[0]).perp_dot(q[2] - q[0]);
                if a > 0.0 {
                    pos += 1;
                } else if a < 0.0 {
                    neg += 1;
                }
            }
        }
        println!("star rod {outer} / {inner}, h {h}: case {:?}, {info:?}, pressed triangles laid {pos} one way, {neg} the other", w.steady_case());
        if info.islands > 0 {
            assert!(pos.min(neg) == 0, "a pressed triangle is stored folded: {pos} / {neg}");
        } else {
            assert!(info.refused >= 1 || !info.base_ok, "{info:?}");
            let legacy = converged_legacy(&model, &src, &p).expect("legacy");
            assert_eq!(layout_print(&w), layout_print(&legacy), "a refused island lays the legacy collect and anchor");
        }
    }
}

/// The dome of `dome_antenna_seg` with a welded well instead of a rod: the profile runs in to radius `r`, down `depth`
/// and over the well's bottom to the axis (the antenna's profile mirrored inward), `seg` segments.
fn dome_dimple(r: f32, depth: f32, seg: u32) -> RawMesh {
    let span = std::f32::consts::PI / 3.0;
    let n = (span / 0.04).ceil() as u32;
    let rings: Vec<(f32, f32)> = (0..=n).rev().map(|k| { let t = span * k as f32 / n as f32; (t.sin(), t.cos()) }).collect();
    let step = span / n as f32;
    let foot = (1.0 - r * r).sqrt();
    let mut profile: Vec<(f32, f32)> = rings.iter().copied().filter(|q| q.0 > r + 0.25 * step).collect();
    let line = |out: &mut Vec<(f32, f32)>, a: (f32, f32), b: (f32, f32), st: f32| {
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let k = (len / st).ceil().max(1.0) as u32;
        for s in 1..=k {
            let t = s as f32 / k as f32;
            out.push(if s == k { b } else { (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) });
        }
    };
    let last = *profile.last().unwrap();
    line(&mut profile, last, (r, foot), 0.04);
    line(&mut profile, (r, foot), (r, foot - depth), 0.05);
    line(&mut profile, (r, foot - depth), (0.0, foot - depth), 0.04);
    samples::lathe(&profile, seg, "Dome")
}

/// `steady_sunken_island` (plan S3): a well (the antenna's profile mirrored inward: r 0.04, 0.3 deep) in the dome, the
/// ring picture with the centre on the well's bottom and beside it: the well is pressed (an island), and the ring is as
/// round as on the plain dome (`dome_antenna_seg(None, ..)`: the same dome rings, the same reach bucket) relaxed the
/// same way: roundness at most + 0.02, mean within 2 %, no sample off the surface or
/// in the well, no seam.
#[test]
fn steady_sunken_island() {
    let src = ring_src();
    let r = 0.04f32;
    let foot = (1.0 - r * r).sqrt();
    let model = Model::new(dome_dimple(r, 0.3, 48), 256);
    let plain = Model::new(samples::dome_antenna_seg(Antenna::None, r, 0.3, 48), 256);
    let probe = steady(wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)));
    let (ra, rb) = (testkit::reach(&model.param(&src, &probe).unwrap()), testkit::reach(&plain.param(&src, &probe).unwrap()));
    let diag_ratio = model.mesh.diag() as f64 / plain.mesh.diag() as f64;
    assert!((ra[0] / rb[0] / diag_ratio - 1.0).abs() < 1e-6, "the same reach bucket: {ra:?} against {rb:?}");
    let x = 0.25 * 0.35;
    let mut failures: Vec<String> = Vec::new();
    for (what, at, n) in [("bottom", Vec3::new(0.0, foot - 0.3, 0.0), Vec3::Y), ("beside", Vec3::new(x, (1.0 - x * x).sqrt(), 0.0), Vec3::new(x, (1.0 - x * x).sqrt(), 0.0))] {
        let p = steady(wrapped(at, n, Vec3::NEG_Z, Vec2::splat(0.35)));
        let row = ring_row(&model, &plain, &src, &p, r);
        println!("well, {what}: case {:?}, {:?}, rings {:?}, plain {:?}, seams {}", row.case, row.info, row.ring.map(|g| (g.roundness, g.mean, g.none, g.on_rod)), row.alone.map(|g| (g.roundness, g.mean)), row.stats.seams);
        if row.info.islands != 1 {
            failures.push(format!("{what}: {:?}", row.info));
        }
        for k in 0..2 {
            let (a, b) = (row.ring[k], row.alone[k]);
            if a.roundness > b.roundness + 0.02 || (a.mean / b.mean - 1.0).abs() > 0.02 || a.none > 0 || a.on_rod > 0 {
                failures.push(format!("{what} ring {k}: {a:?} against {b:?}"));
            }
        }
        if row.stats.seams > 0 {
            failures.push(format!("{what}: seams {:?}", row.stats.seams_by_rule));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// `steady_island_size_limit` (plan S3, D6): a welded plateau on a plane under a square picture (half 0.5) whose rim
/// encloses 19 % of the picture's bucketed footprint `4 reach[0] reach[1]` is pressed, one of 21 % is refused; no
/// flicker: over 48 centres on a small circle on the plateau (one reach bucket) it is pressed in all or in none.
#[test]
fn steady_island_size_limit() {
    let src = cells();
    let half = Vec2::splat(0.5);
    let h = 0.1f32;
    let probe = Model::new(plane_with_bump(0.25, h, true, 96), 256);
    let w = probe.param(&src, &steady(wrapped(Vec3::new(0.0, h, 0.0), Vec3::Y, Vec3::NEG_Z, half))).expect("steady");
    let reach = testkit::reach(&w);
    let footprint = 4.0 * reach[0] * reach[1];
    for (share, pressed) in [(0.19f64, true), (0.21, false)] {
        // The rim polygon (96 segments) encloses (96 / 2) R^2 sin(2 pi / 96).
        let poly = 48.0 * (std::f64::consts::TAU / 96.0).sin();
        let rim = (share * footprint / poly).sqrt() as f32;
        let model = Model::new(plane_with_bump(rim, h, true, 96), 256);
        let mut counts = [0usize; 2];
        for k in 0..48 {
            let a = std::f32::consts::TAU * k as f32 / 48.0;
            let at = Vec3::new(0.05 * a.cos(), h, 0.05 * a.sin());
            let p = steady(wrapped(at, Vec3::Y, Vec3::NEG_Z, half));
            let w = model.param(&src, &p).expect("steady");
            assert_eq!(testkit::reach(&w), reach, "one reach bucket");
            counts[usize::from(w.steady_info().islands > 0)] += 1;
            if k == 0 {
                println!("plateau at {:.0} % of the footprint (rim {rim:.4}): case {:?}, {:?}", 100.0 * share, w.steady_case(), w.steady_info());
            }
        }
        println!("  pressed at {} of 48 centres", counts[1]);
        assert_eq!(counts[1], if pressed { 48 } else { 0 }, "share {share}: pressed at {} of 48", counts[1]);
    }
}

/// A cylinder (r 1, height 2: `cylinder(64, 1, 2)` subdivided three times, 512 columns of 8 rows) with one vertex of its
/// side pushed out by `bump` (a rivet), the vertex nearest `(1, 0, 0)`.
fn riveted_cylinder(bump: f32) -> (RawMesh, Vec3) {
    let mut raw = subdivide(&samples::cylinder(64, 1.0, 2.0), 3);
    let target = raw.triangles.iter().flat_map(|t| t.positions).min_by(|a, b| a.distance(Vec3::X).total_cmp(&b.distance(Vec3::X))).unwrap();
    let moved = target + Vec3::new(target.x, 0.0, target.z).normalize() * bump;
    for t in &mut raw.triangles {
        for q in &mut t.positions {
            if *q == target {
                *q = moved;
            }
        }
    }
    (raw, moved)
}

/// `steady_overlap_and_closed_spines_with_an_island` (plan S3): a rivet on a cylinder under a picture longer than the
/// way round (Ends meet: 1.1 x, Overlap: 1.6 x the perimeter): no panic, the rivet pressed, no coverage lost beyond 2 %
/// against the flag off (WA16 / WA18's measure, `covered`; the converged relaxation may lay more), no hole offset (a
/// closed spine keeps the picture's centre at A).
#[test]
fn steady_overlap_and_closed_spines_with_an_island() {
    let src = cells();
    let (raw, tip) = riveted_cylinder(0.04);
    let model = Model::new(raw, 256);
    let n = Vec3::new(tip.x, 0.0, tip.z).normalize();
    let per = std::f32::consts::TAU;
    for (what, along, overlap) in [("Ends meet", 0.55 * per, false), ("Overlap", 0.8 * per, true)] {
        let p = Projector { wrap: WrapOptions { jump_gaps: false, overlap }, ..wrapped(tip, n, Vec3::Y, Vec2::new(along, 0.4)) };
        let legacy = model.param(&src, &p).expect("legacy");
        let st = model.param(&src, &steady(p)).expect("steady");
        let (sl, ss) = (legacy.stats(), st.stats());
        println!("{what}: case {:?}, {:?}; covered {:.4} (flag off {:.4}), turns {} ({}), met_itself {} / passed {}", st.steady_case(), st.steady_info(), ss.covered, sl.covered, ss.turns, sl.turns, ss.met_itself, ss.passed);
        assert!(st.steady_info().islands >= 1, "{what}: the rivet is not pressed");
        assert!(ss.covered >= sl.covered - 0.02, "{what}: covered {} against {}", ss.covered, sl.covered);
        assert!(ss.met_itself || ss.passed, "{what}: the spine did not close");
        assert_eq!(st.steady_info().anchor_shift, 0.0, "{what}: a closed spine takes no hole offset");
    }
}

/// The S3 fixtures with an island for the reuse, determinism and hidden-object tests: the welded rod (Jump off and on;
/// tip and beside), the separate rod and the rod in a hole with Jump small gaps on (tip, side through the probe).
fn s3_feature_cases() -> Vec<(String, RawMesh, Projector)> {
    let (r, h) = (0.04f32, 0.3f32);
    let mut out = Vec::new();
    for (kind, jumps) in [(Antenna::Welded, [false, true].as_slice()), (Antenna::Separate, [true].as_slice()), (Antenna::SeparateInHole, [true].as_slice())] {
        let raw = samples::dome_antenna_with(kind, r, h);
        let model = Model::new(raw.clone(), 64);
        for &jump in jumps {
            for (what, p) in s3_placements(&model, kind, r, h, jump) {
                if what == "side" {
                    continue;
                }
                out.push((format!("{kind:?}, Jump {jump}, {what}"), raw.clone(), p));
            }
        }
    }
    out
}

/// `steady_reuse_equals_fresh_with_an_island` (plan S3: S2's test extended to the welded fixture and Jump on): 5 sizes in
/// one reach bucket reuse the parameterization, and the reused bake, statistics and `SteadyInfo` equal a fresh build's.
#[test]
fn steady_reuse_equals_fresh_with_an_island() {
    use crate::document::Commit;
    use crate::history::testkit::doc_state;
    use crate::stamp::Placement;
    let no_time = |s: WrapStats| WrapStats { micros: 0, ..s };
    let cases = s3_feature_cases().into_iter().filter(|c| c.0.ends_with("tip") || c.0.ends_with("beside"));
    let mut runs = 0;
    for (what, raw, p) in cases {
        let (doc0, id0) = crate::wrap_tests::doc_with_stamp(raw.clone(), 256, p);
        let info0 = doc0.stamp_wrap_steady(id0).expect("steady info");
        println!("{what}: {info0:?}");
        assert!(info0.islands >= 1, "{what}: no island");
        for f in [0.99f32, 1.03, 1.08, 1.15, 1.2] {
            let (mut doc, id) = crate::wrap_tests::doc_with_stamp(raw.clone(), 256, p);
            let (first, _) = doc.wrap_cache_probe(id);
            let first = first.expect("a cached parameterization");
            let scaled = Projector { half_size: p.half_size * f, ..p };
            doc.set_stamp_placement(id, Placement::Projected(scaled), Commit::Final).unwrap();
            let (now, _) = doc.wrap_cache_probe(id);
            assert!(now.is_some_and(|w| std::sync::Arc::ptr_eq(&w, &first)), "{what} x {f}: not reused (out of the bucket)");
            let (stats, info) = (doc.stamp_wrap_stats(id).expect("stats"), doc.stamp_wrap_steady(id).expect("info"));
            let bake = doc_state(&mut doc);
            let (mut fresh, fid) = crate::wrap_tests::doc_with_stamp(raw.clone(), 256, scaled);
            assert_eq!(doc_state(&mut fresh).sets, bake.sets, "{what} x {f}: the reused and the fresh parameterization bake differently");
            assert_eq!(no_time(stats), no_time(fresh.stamp_wrap_stats(fid).expect("stats")), "{what} x {f}: other stats");
            assert_eq!(info, fresh.stamp_wrap_steady(fid).expect("info"), "{what} x {f}: other SteadyInfo");
            assert_eq!(info, info0);
            runs += 1;
        }
    }
    assert_eq!(runs, 5 * 8);
}

/// `steady_serial_equals_parallel_with_an_island` (plan S3: S2's test extended): every fixture of `s3_feature_cases`, the
/// riveted plate, the well and the riveted cylinder give the same layout, `SteadyInfo`, `pressed` and bakes (Preview and
/// Full) on 1 and 8 threads and in a second run.
#[test]
fn steady_serial_equals_parallel_with_an_island() {
    let src = cells();
    let pools: Vec<rayon::ThreadPool> = [1, 8].iter().map(|&n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
    let snap = |model: &Model, p: &Projector, quality: BakeQuality| -> (u64, Vec<Vec<u8>>) {
        let w = model.param(&src, p).expect("a parameterization");
        (steady_fingerprint(&w), model.bake(&w, &src, p, quality).into_iter().map(|b| b.data).collect())
    };
    let mut cases = s3_feature_cases();
    cases.push(("riveted plate".to_owned(), samples::riveted_plate(0.012), steady(wrapped(Vec3::new(0.0, 0.0, 0.012), Vec3::Z, Vec3::Y, Vec2::new(0.3, 0.3)))));
    let foot = (1.0f32 - 0.04 * 0.04).sqrt();
    cases.push(("well".to_owned(), dome_dimple(0.04, 0.3, 48), steady(wrapped(Vec3::new(0.0, foot - 0.3, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)))));
    let (cyl, tip) = riveted_cylinder(0.04);
    let n = Vec3::new(tip.x, 0.0, tip.z).normalize();
    cases.push(("riveted cylinder, Overlap".to_owned(), cyl, steady(Projector { wrap: WrapOptions { jump_gaps: false, overlap: true }, ..wrapped(tip, n, Vec3::Y, Vec2::new(5.0, 0.4)) })));
    for (what, raw, p) in cases {
        let model = Model::new(raw, 256);
        for quality in [BakeQuality::Preview, BakeQuality::Full] {
            let a = snap(&model, &p, quality);
            for pool in &pools {
                assert!(pool.install(|| snap(&model, &p, quality)) == a, "{what}, {quality:?}: depends on the thread count");
            }
            assert!(snap(&model, &p, quality) == a, "{what}, {quality:?}: depends on the run");
        }
    }
}

/// `steady_never_sees_a_hidden_island` (plan S3: S2's hidden-object test with Jump on): the separate rod with Jump small
/// gaps on is a projected island while shown; hidden, the build is case B, no feature, the legacy collect and anchor
/// with the rod hidden (`converged_legacy`), and no rod triangle is stored or pressed.
#[test]
fn steady_never_sees_a_hidden_island() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Separate, r, h), 256);
    let rod_hidden = Model {
        mesh: model.mesh.clone(),
        bvh: model.bvh.with_hidden(Some(std::sync::Arc::new(TriMask::from_fn(model.mesh.tri_count(), |t| on_rod(&model.mesh, t, r))))),
        maps: model.maps.clone(),
    };
    for (what, p) in s3_placements(&model, Antenna::Separate, r, h, true) {
        let shown = model.param(&src, &p).expect("shown");
        let hidden = rod_hidden.param(&src, &p).expect("hidden");
        println!("{what}: shown {:?} {:?}; hidden {:?} {:?}", shown.steady_case(), shown.steady_info(), hidden.steady_case(), hidden.steady_info());
        assert_eq!(shown.steady_info().islands, 1, "{what}: the shown rod is a projected island");
        assert_eq!(hidden.steady_case(), Some(SteadyCase::B), "{what}");
        assert_eq!(hidden.steady_info(), SteadyInfo { base_ok: true, smooth_surface: true, ..SteadyInfo::default() }, "{what}: the hidden rod is no feature");
        let legacy = converged_legacy(&rod_hidden, &src, &p).expect("legacy");
        // S4c's path: the legacy layout.
        let fallback = with_surface("off", false, || rod_hidden.param(&src, &p)).expect("hidden");
        assert_eq!(fallback.steady_info(), SteadyInfo { base_ok: true, ..SteadyInfo::default() }, "{what}: S4c's path: the hidden rod is no feature");
        assert_eq!(layout_print(&fallback), layout_print(&legacy), "{what}");
        for (tris, _) in testkit::layers(&hidden) {
            assert!(tris.iter().all(|&t| !on_rod(&model.mesh, t, r)), "{what}: a hidden rod triangle stored");
        }
        assert!(testkit::pressed(&hidden).iter().all(|l| l.is_empty()), "{what}: pressed flags without an island");
    }
}

/// S3 debugging: the features of a plateau (`plane_with_bump`) under a square picture (`WTE_S3_RIM`, half 0.5).
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_plateau() {
    let rim: f32 = std::env::var("WTE_S3_RIM").ok().and_then(|v| v.parse().ok()).unwrap_or(0.3);
    let h = 0.1f32;
    let model = Model::new(plane_with_bump(rim, h, true, 96), 256);
    let p = steady(wrapped(Vec3::new(0.0, h, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.5)));
    let w = model.param(&cells(), &p).unwrap();
    let reach = testkit::reach(&w);
    let g = WrapMesh::build(&model.mesh);
    let fit = base::base_fit(&model.mesh, &model.bvh, &g, &p, reach);
    let f = base::features(&fit, &g, reach, None);
    let flagged = f.flagged.iter().filter(|&&x| x).count();
    let comps: Vec<usize> = f.refused_comps.iter().map(|c| c.len()).collect();
    let far = f.refused_comps.iter().flat_map(|c| c.iter()).map(|&i| DVec2::new(fit.near[i].c.x, fit.near[i].c.z).length()).fold(0.0f64, f64::max);
    println!("rim {rim}: reach {reach:?}, r_f {:.4}, case {:?}, {:?}; near {}, flagged {flagged}, islands {:?}, refused components {comps:?} (farthest centroid {far:.4}), sigma_h {:.2e}", fit.r_f, w.steady_case(), w.steady_info(), fit.near.len(), f.islands.iter().map(|c| c.len()).collect::<Vec<_>>(), fit.sigma_h);
}

/// `ring_angle` for a document's stamp (`stamp_wrap_surface`).
fn doc_ring_angle(doc: &crate::document::Document, id: crate::ids::StampId, x: f32, c: DVec3, right: DVec3, r: f32) -> Option<f64> {
    let sp = doc.stamp_wrap_surface(id, Vec2::new(x, 0.0))?;
    if on_rod(&doc.mesh, sp.tri, r) {
        return None;
    }
    let v = (sp.position.as_dvec3() - c) * f64::from(x.signum());
    let v = v - c * v.dot(c);
    let rx = (right - c * right.dot(c)).normalize();
    let ry = c.cross(rx);
    (v.length() > 1e-9).then(|| v.dot(ry).atan2(v.dot(rx)).to_degrees())
}

/// `ring_about` for a document's stamp: 64 samples at `rho x hw` about the dome's radius through `c`.
fn doc_ring_about(doc: &crate::document::Document, id: crate::ids::StampId, hw: f32, rho: f32, r: f32, c: DVec3) -> Ring {
    let mut out = Ring::default();
    let (mut lo, mut hi, mut sum, mut n) = (f64::INFINITY, 0.0f64, 0.0f64, 0u32);
    for k in 0..64 {
        let a = std::f32::consts::TAU * k as f32 / 64.0;
        let Some(sp) = doc.stamp_wrap_surface(id, Vec2::new(a.cos(), a.sin()) * rho * hw) else {
            out.none += 1;
            continue;
        };
        if on_rod(&doc.mesh, sp.tri, r) {
            out.on_rod += 1;
        }
        let d = sp.position.as_dvec3().normalize().dot(c).clamp(-1.0, 1.0).acos();
        lo = lo.min(d);
        hi = hi.max(d);
        sum += d;
        n += 1;
    }
    if n > 0 {
        out.mean = sum / n as f64;
        out.roundness = (hi - lo) / out.mean.max(1e-12);
    }
    out
}

/// `steady_text_and_sticker_stamps_over_an_antenna` (plan S3, D12): through the document, on the welded rod (r 0.04, h
/// 0.3) with the centre at the rod's foot:
/// - a text stamp ("STEADY", half 1.0 x 0.3): the rod is pressed (`islands == 1`), and the text's baseline runs
///   straight over it: the chords from the centre to the baseline at -+0.2 .. 0.8 hw, in the tangent plane, keep the
///   frame's right axis within a spread of 2 degrees (the legacy layout's spread is printed). (A thinner line, half
///   height 0.15, is case A: the base fit's RMS over its whole fit set counts the rod's top against a capsule of radius
///   0.17 and refuses the fit, build-S3.md; it keeps the legacy layout.);
/// - a sticker stamp (the ring picture with a 12-px outside stroke, half 0.35): its parameterization is made for the
///   bake placement (the stroke grows it), the rod is pressed, and the ring at 0.5 and 0.8 of the stored half size is
///   as round as the same sticker on the dome alone (the same document's dome with the rod object hidden, centred on the
///   pole): roundness at most + 0.02, the mean within 2 %, no sample off the surface or on the rod.
#[test]
fn steady_text_and_sticker_stamps_over_an_antenna() {
    use crate::ids::TextureSetId;
    use crate::stamp::{Placement, StampSource};
    use crate::sticker::style::{Stroke, StrokePos, StyleStack};
    let (r, h) = (0.04f32, 0.3f32);
    let foot = (1.0f32 - r * r).sqrt();
    let c = DVec3::Y;
    let mut failures: Vec<String> = Vec::new();
    // The text.
    for st in [true, false] {
        let mut doc = crate::testutil::doc_from_raw(samples::dome_antenna_with(Antenna::Welded, r, h), 512);
        let spec = crate::text::TextSpec::new("STEADY", doc.default_font());
        let p = Projector { steady: st, ..wrapped(Vec3::new(0.0, foot, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::new(1.0, 0.3)) };
        let id = doc.add_stamp("Text", StampSource::Text(spec), Placement::Projected(p), TextureSetId(0)).unwrap();
        doc.ensure_wrap_param(id).expect("a parameterization");
        let placed = match doc.stamp(id).unwrap().placement {
            Placement::Projected(q) => q,
            Placement::Uv(_) => unreachable!(),
        };
        let hw = placed.half_size.x.abs();
        let right = placed.axes().0.as_dvec3();
        let angles: Vec<f64> = [-0.8f32, -0.6, -0.4, -0.2, 0.2, 0.4, 0.6, 0.8].iter().filter_map(|&x| doc_ring_angle(&doc, id, x * hw, c, right, r)).collect();
        let spread = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max) - angles.iter().copied().fold(f64::INFINITY, f64::min);
        let info = doc.stamp_wrap_steady(id).unwrap();
        println!("text, steady {st}: half {:?}, {info:?}, baseline angles {angles:.3?}, spread {spread:.3} degrees", placed.half_size);
        if st && (info.islands != 1 || angles.len() < 8 || spread > 2.0) {
            failures.push(format!("text: {info:?}, {} angles, spread {spread}", angles.len()));
        }
    }
    // The sticker, and the same sticker on the dome alone.
    let styles = StyleStack { stroke: Some(Stroke { on: true, width: 12.0, position: StrokePos::Outside, color: [0, 0, 0, 255], opacity: 1.0 }), ..StyleStack::default() };
    let ring_png = crate::wrap_tests::png_of(&samples::ring_picture(256));
    let make = |doc: &mut crate::document::Document, at: Vec3| -> crate::ids::StampId {
        let blob = doc.add_image_blob("ring.png", ring_png.clone()).unwrap();
        let p = steady(wrapped(at, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)));
        let id = doc.add_stamp_styled("Ring", StampSource::Image { blob }, Placement::Projected(p), TextureSetId(0), styles.clone()).unwrap();
        doc.ensure_wrap_param(id).expect("a parameterization");
        id
    };
    let mut doc = crate::testutil::doc_from_raw(samples::dome_antenna_with(Antenna::Welded, r, h), 512);
    let id = make(&mut doc, Vec3::new(0.0, foot, 0.0));
    let (raw, objects, _) = dome_and_rod_objects();
    let mut alone = crate::testutil::doc_from_raw_objects(raw, &objects, 512);
    alone.set_hidden_objects(&[false, true]).unwrap();
    let aid = make(&mut alone, Vec3::Y);
    let bake = match doc.bake_placement(id).unwrap() {
        Placement::Projected(q) => q,
        Placement::Uv(_) => unreachable!(),
    };
    let info = doc.stamp_wrap_steady(id).unwrap();
    println!("sticker: stored half 0.35, bake half {:?}, {info:?}", bake.half_size);
    if !(bake.half_size.x > 0.35 && info.islands == 1) {
        failures.push(format!("sticker: bake half {:?}, {info:?}", bake.half_size));
    }
    for rho in [0.5f32, 0.8] {
        let (a, b) = (doc_ring_about(&doc, id, 0.35, rho, r, c), doc_ring_about(&alone, aid, 0.35, rho, r, c));
        println!("sticker ring {rho}: roundness {:.4} (dome alone {:.4}), mean {:.4} ({:.4}), none {}, on the rod {}", a.roundness, b.roundness, a.mean, b.mean, a.none, a.on_rod);
        if a.roundness > b.roundness + 0.02 || (a.mean / b.mean - 1.0).abs() > 0.02 || a.none > 0 || a.on_rod > 0 {
            failures.push(format!("sticker ring {rho}: {a:?} against {b:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// S3 measurement (the main session's decision: "the preview while dragging updates less often"): the work of one drag
/// Preview (a fresh parameterization plus the Preview bake, as the drag's preview job does per new position) along 24
/// positions of a drag line, legacy against steady, best of three per position: on the plain dome (pole to 0.5 off),
/// on the welded dome across the rod, and on the Sphere sample (`uv_sphere(64, 32)`). Prints the median and the largest
/// time per Preview. `cargo test -p wte_core --lib measure_s3_drag_cadence -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "S3 measurement"]
fn measure_s3_drag_cadence() {
    let ring = ring_src();
    let fixtures: Vec<(&str, RawMesh)> = vec![
        ("plain dome", samples::dome_antenna(Antenna::None)),
        ("welded dome", samples::dome_antenna(Antenna::Welded)),
        ("Sphere sample", samples::uv_sphere(64, 32, 1.0)),
    ];
    println!("| fixture | legacy median / max ms | steady median / max ms | ratio of medians |");
    println!("|---|---|---|---|");
    for (name, raw) in fixtures {
        let model = Model::new(raw, 1024);
        let cam = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
        let hits = drag_line(&|ray: &Ray| cast(&model, ray), &cam, Vec3::new(-0.25, 2.0, -0.1), Vec3::new(0.25, 2.0, 0.1), 24);
        let (mut lt, mut st) = (Vec::new(), Vec::new());
        for (_, hit) in &hits {
            let p = wrapped(hit.position, hit.normal, cam.up, Vec2::splat(0.35));
            for (steady_on, out) in [(false, &mut lt), (true, &mut st)] {
                let q = Projector { steady: steady_on, ..p };
                let mut best = f64::INFINITY;
                for _ in 0..3 {
                    let t = Instant::now();
                    let w = model.param(&ring, &q).expect("a parameterization");
                    let _ = model.bake(&w, &ring, &q, BakeQuality::Preview);
                    best = best.min(t.elapsed().as_secs_f64() * 1e3);
                }
                out.push(best);
            }
        }
        let med = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() - 1])
        };
        let (lm, lx) = med(&mut lt);
        let (sm, sx) = med(&mut st);
        println!("| {name} ({} positions) | {lm:.1} / {lx:.1} | {sm:.1} / {sx:.1} | {:.2} |", hits.len(), sm / lm);
    }
}

/// S3 measurement (the decision's ABeautifulGame line): placements from a sweep's logs (`WTE_S3_REBUILD`, the list
/// format of `measure_check_s2_sweep17`) rebuilt with Steady wrap off and on, best of three each: the case, the
/// parameterization's time and the CG steps (test profile: the ratio is the number to read).
#[test]
#[ignore = "S3 measurement (needs the sweep's models)"]
fn measure_s3_rebuild() {
    use crate::doc_build::TextureChoice;
    let Ok(list) = std::env::var("WTE_S3_REBUILD") else {
        eprintln!("WTE_S3_REBUILD not set, skipped");
        return;
    };
    let src = cells();
    for line in std::fs::read_to_string(list).expect("the list").lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        let model = crate::import::import_from_path(std::path::Path::new(f[0]), &Default::default(), &crate::progress::NoProgress).expect("the model");
        let n = model.mesh.sets.len();
        let doc = crate::document::Document::from_import(model, vec![TextureChoice::Detected; n], &crate::progress::NoProgress).expect("a document");
        let graph = WrapMesh::build(&doc.mesh);
        let g: Vec<Vec<f32>> = f[1].split(';').map(|g| g.split(',').map(|v| f32::from_bits(v.trim().parse::<u32>().unwrap())).collect()).collect();
        let mut p = wrapped(Vec3::ZERO, Vec3::Y, Vec3::X, Vec2::ONE);
        p.origin = Vec3::new(g[0][0], g[0][1], g[0][2]);
        p.rotation = glam::Quat::from_xyzw(g[1][0], g[1][1], g[1][2], g[1][3]);
        p.half_size = Vec2::new(g[2][0], g[2][1]);
        p.wrap = WrapOptions { jump_gaps: f[2] == "true", overlap: false };
        let maps = doc.texel_maps();
        let run = |q: &Projector| -> (f64, Option<WrapParam>) {
            let mut best = (f64::INFINITY, None);
            for _ in 0..3 {
                let t = Instant::now();
                let w = crate::wrap_param::wrap_param_in(&doc.mesh, &doc.bvh, &graph, &maps, src.size(), q);
                let ms = t.elapsed().as_secs_f64() * 1e3;
                if ms < best.0 {
                    best = (ms, w);
                }
            }
            best
        };
        let (off_ms, off) = run(&Projector { steady: false, ..p });
        let (on_ms, on) = run(&steady(p));
        println!(
            "{} Jump {}: legacy {off_ms:.1} ms (cg {}), steady {on_ms:.1} ms (cg {}, case {:?}, relaxed {}) = {:.2} x",
            std::path::Path::new(f[0]).file_name().unwrap().to_string_lossy(),
            f[2],
            off.as_ref().map_or(0, |w| w.stats().cg_iters),
            on.as_ref().map_or(0, |w| w.stats().cg_iters),
            on.as_ref().and_then(|w| w.steady_case()),
            on.as_ref().is_some_and(|w| w.stats().relaxed),
            on_ms / off_ms
        );
    }
}

// ======================================================================================================================
// check-S3 (the S3 checker, docs/notes/wraplock/check-S3.md): attempts to break the islands, the anchor off the islands
// and the converged relaxation, as the plan's S3 checker paragraph asks.
// ======================================================================================================================

/// A flat grid plate (`n x n` quads over -1..1, facing +Z) whose vertex at `(x, y)` is lifted by `lift(x, y)`; the
/// triangles whose centroid fails `keep` are left out.
fn lifted_plate(n: u32, lift: impl Fn(f32, f32) -> f32, keep: impl Fn(Vec3) -> bool) -> RawMesh {
    let at = |i: u32, j: u32| {
        let (x, y) = (-1.0 + 2.0 * i as f32 / n as f32, -1.0 + 2.0 * j as f32 / n as f32);
        Vec3::new(x, y, lift(x, y))
    };
    let uv = |i: u32, j: u32| Vec2::new(0.02 + 0.96 * i as f32 / n as f32, 0.98 - 0.96 * j as f32 / n as f32);
    let mut tris = Vec::new();
    for j in 0..n {
        for i in 0..n {
            pl_quad_uv(&mut tris, [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], [uv(i, j), uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1)]);
        }
    }
    tris.retain(|t| keep((t.positions[0] + t.positions[1] + t.positions[2]) / 3.0));
    pl_textured("Plate", tris)
}

/// A plateau of radius `rim` and height `h` centred at `(cx, cy)` (a lift for `lifted_plate`).
fn plateau(cx: f32, cy: f32, rim: f32, h: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| if Vec2::new(x - cx, y - cy).length() <= rim { h } else { 0.0 }
}

/// The base (unlifted) picture points of `w` on the plate `z = 0` against the identity map of the plane: the largest
/// distance between the surface point of picture point `q` and `origin + q` over a 21 x 21 grid inside `0.9 half`
/// (points on a lifted triangle or off the surface are skipped), and how many were measured.
fn plane_identity_error(mesh: &MeshData, w: &WrapParam, origin: Vec3, half: Vec2) -> (f32, usize) {
    let (mut worst, mut n) = (0.0f32, 0usize);
    for j in 0..21 {
        for i in 0..21 {
            let q = Vec2::new(-0.9 + 1.8 * i as f32 / 20.0, -0.9 + 1.8 * j as f32 / 20.0) * half;
            let Some(sp) = w.surface_of(mesh, q) else { continue };
            if mesh.tri_positions(sp.tri).iter().any(|p| p.z.abs() > 1e-5) {
                continue;
            }
            worst = worst.max(sp.position.truncate().distance(origin.truncate() + q));
            n += 1;
        }
    }
    (worst, n)
}

/// check-S3: two welded plateaus under one picture (on a plane): both are pressed, no pressed triangle is stored folded,
/// and the plane round them is laid exactly as the plane (the identity map within 1e-4 of the picture's half size),
/// which the legacy layout (the plateaus' walls unrolled into the picture) is not. The centre between the plateaus and
/// on one plateau's top; serial and parallel builds agree.
#[test]
fn check_s3_two_islands_under_one_picture() {
    let src = cells();
    let (h, rim) = (0.1f32, 0.05f32);
    let a = plateau(-0.1, 0.0, rim, h);
    let b = plateau(0.1, 0.0, rim, h);
    let model = Model::new(lifted_plate(96, |x, y| a(x, y) + b(x, y), |_| true), 256);
    let half = Vec2::splat(0.35);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    for (what, at) in [("between", Vec3::ZERO), ("on a plateau", Vec3::new(0.1, 0.0, h))] {
        let p = steady(wrapped(at, Vec3::Z, Vec3::Y, half));
        let w = model.param(&src, &p).expect("steady");
        let info = w.steady_info();
        let (err, n) = plane_identity_error(&model.mesh, &w, Vec3::new(at.x, at.y, 0.0), half);
        let legacy = model.param(&src, &Projector { steady: false, ..p }).expect("legacy");
        let (lerr, ln) = plane_identity_error(&model.mesh, &legacy, Vec3::new(at.x, at.y, 0.0), half);
        let (mut pos, mut neg) = (0usize, 0usize);
        for ((_, corners), pressed) in testkit::layers(&w).into_iter().zip(testkit::pressed(&w)) {
            for (k, c) in corners.iter().enumerate() {
                if pressed.get(k).copied().unwrap_or(false) {
                    let q = c.map(Vec2::from);
                    let s = (q[1] - q[0]).perp_dot(q[2] - q[0]);
                    pos += usize::from(s > 0.0);
                    neg += usize::from(s < 0.0);
                }
            }
        }
        println!(
            "two plateaus, {what}: case {:?}, {info:?}, relaxed {}; plane identity error {err:.2e} ({n} points), legacy {lerr:.4} ({ln}); pressed {pos} / {neg}",
            w.steady_case(),
            w.stats().relaxed
        );
        assert_eq!(w.steady_case(), Some(SteadyCase::C), "{what}");
        assert_eq!(info.islands, 2, "{what}: {info:?}");
        // The anchor off the islands (the main session's decision): on the plateau's top the anchor lies on its rim.
        let want_shift = if at.z > 0.0 { rim } else { 0.0 };
        assert!((info.anchor_shift - want_shift).abs() <= 0.1 * rim, "{what}: anchor_shift {} against {want_shift}", info.anchor_shift);
        assert!(pos.min(neg) == 0 && pos.max(neg) > 0, "{what}: pressed {pos} / {neg}");
        assert!(n > 200 && err <= 1e-4 * half.x, "{what}: the plane round the plateaus is not laid as the plane: {err} ({n})");
        assert!(lerr >= 10.0 * 1e-4 * half.x, "{what}: the legacy layout is as exact ({lerr}): the fixture shows nothing");
        let serial = pool.install(|| model.param(&src, &p)).expect("serial");
        assert_eq!(steady_fingerprint(&serial), steady_fingerprint(&w), "{what}: serial and parallel differ");
    }
}

/// check-S3: islands that must be refused and leave the legacy collect and anchor (relaxed the same way): a plateau
/// half outside the base fit's capsule (on the picture's border), a plateau cut by the plate's edge (its rim on a mesh
/// boundary), a non-manifold fin (a wall standing on plate edges that two plate triangles share), and a mushroom (a rod
/// with an overhanging cap: its underside leaves the feature set). No panic; `islands == 0`; no `pressed` flag.
#[test]
fn check_s3_refused_islands_keep_the_legacy_layout() {
    let src = cells();
    let half = Vec2::splat(0.35);
    let mut cases: Vec<(&str, RawMesh, Projector)> = Vec::new();
    let border = plateau(0.35, 0.0, 0.06, 0.1);
    cases.push(("a plateau on the picture's border", lifted_plate(96, border, |_| true), wrapped(Vec3::ZERO, Vec3::Z, Vec3::Y, half)));
    let cut = plateau(0.1, 0.0, 0.06, 0.1);
    cases.push(("a plateau cut by the plate's edge", lifted_plate(96, cut, |c| c.x < 0.1), wrapped(Vec3::new(-0.05, 0.0, 0.0), Vec3::Z, Vec3::Y, half)));
    // A fin: 8 quads standing on the plate's grid line y = 0 from x = -0.08 to 0.08 (non-manifold edges).
    let mut fin = lifted_plate(100, |_, _| 0.0, |_| true);
    for k in 0..8 {
        let (x0, x1) = (-0.08 + 0.02 * k as f32, -0.06 + 0.02 * k as f32);
        let (u0, u1) = (0.3 + 0.02 * k as f32, 0.32 + 0.02 * k as f32);
        pl_quad_uv(
            &mut fin.triangles,
            [Vec3::new(x0, 0.0, 0.0), Vec3::new(x1, 0.0, 0.0), Vec3::new(x1, 0.0, 0.1), Vec3::new(x0, 0.0, 0.1)],
            [Vec2::new(u0, 0.99), Vec2::new(u1, 0.99), Vec2::new(u1, 0.985), Vec2::new(u0, 0.985)],
        );
    }
    cases.push(("a non-manifold fin", fin, wrapped(Vec3::new(0.0, -0.01, 0.0), Vec3::Z, Vec3::Y, half)));
    let mut profile: Vec<(f32, f32)> = Vec::new();
    for k in 0..=39 {
        profile.push((2.0 - (2.0 - 0.02) * k as f32 / 39.0, 0.0));
    }
    // A low mushroom (stem r 0.02 up to 0.06, cap r 0.05, top at 0.08), so that the base fit takes it (a tall one is
    // refused by the fit's RMS rule already: case A).
    for (r, y) in [(0.02f32, 0.03f32), (0.02, 0.06), (0.035, 0.06), (0.05, 0.06), (0.05, 0.08), (0.025, 0.08), (0.0, 0.08)] {
        profile.push((r, y));
    }
    let mushroom = samples::lathe(&profile, 48, "Mushroom");
    cases.push(("a mushroom, the centre on its cap", mushroom.clone(), wrapped(Vec3::new(0.0, 0.08, 0.0), Vec3::Y, Vec3::NEG_Z, half)));
    cases.push(("a mushroom, the centre beside it", mushroom, wrapped(Vec3::new(0.1, 0.0, 0.0), Vec3::Y, Vec3::NEG_Z, half)));
    for (what, raw, p) in cases {
        let model = Model::new(raw, 256);
        let p = steady(p);
        let w = model.param(&src, &p).expect("steady");
        let info = w.steady_info();
        println!("{what}: case {:?}, {info:?}, relaxed {}, seams {}", w.steady_case(), w.stats().relaxed, w.stats().seams);
        assert_eq!(info.islands, 0, "{what}");
        // Smooth over facets: the smooth surface presses facets steep against it (a mushroom cap's rim) as the antenna's
        // sides; S4c's path keeps the legacy collect and anchor.
        assert!(info.smooth_surface || testkit::pressed(&w).iter().all(|l| l.is_empty()), "{what}: pressed flags without an island");
        assert!(matches!(w.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: {:?}", w.steady_case());
        let fallback = with_surface("off", false, || model.param(&src, &p)).expect("steady");
        assert!(testkit::pressed(&fallback).iter().all(|l| l.is_empty()), "{what}: S4c's path: pressed flags without an island");
        let legacy = converged_legacy(&model, &src, &p).expect("legacy");
        assert_eq!(layout_print(&fallback), layout_print(&legacy), "{what}: not the legacy collect and anchor");
    }
}

/// check-S3: a field of 100 rivets (10 x 10 single raised vertices, 0.04 apart, inside the base fit's capsule) under one picture: every rivet is
/// pressed, the plate is laid as the plane, and the steady build costs at most 2.5 x the legacy one (the decision's
/// cap; best of three each, interleaved).
#[test]
fn check_s3_a_hundred_rivets() {
    let src = cells();
    let lift = |x: f32, y: f32| {
        let on = |v: f32| {
            let k = ((v + 0.18) / 0.04).round();
            (0.0..=9.0).contains(&k) && (v - (-0.18 + 0.04 * k)).abs() < 1e-4
        };
        if on(x) && on(y) { 0.012 } else { 0.0 }
    };
    let model = Model::new(lifted_plate(200, lift, |_| true), 256);
    let half = Vec2::splat(0.35);
    let p = steady(wrapped(Vec3::ZERO, Vec3::Z, Vec3::Y, half));
    let (mut best_s, mut best_l) = (f64::INFINITY, f64::INFINITY);
    let mut w = None;
    for _ in 0..3 {
        let t = Instant::now();
        w = model.param(&src, &p);
        best_s = best_s.min(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let _ = model.param(&src, &Projector { steady: false, ..p });
        best_l = best_l.min(t.elapsed().as_secs_f64() * 1e3);
    }
    let w = w.expect("steady");
    let info = w.steady_info();
    let (err, n) = plane_identity_error(&model.mesh, &w, Vec3::ZERO, half);
    println!(
        "100 rivets: case {:?}, {info:?}, relaxed {}; steady {best_s:.1} ms, legacy {best_l:.1} ms ({:.2} x); plane identity error {err:.2e} ({n} points)",
        w.steady_case(),
        w.stats().relaxed,
        best_s / best_l
    );
    assert_eq!(info.islands, 100, "{info:?}");
    assert!(n > 200 && err <= 1e-4 * half.x, "plane identity error {err} ({n})");
    assert!(best_s <= 2.5 * best_l + 5.0, "steady {best_s} ms against legacy {best_l} ms");
}

/// check-S3: a plateau under a picture scaled in 120 small steps (half 0.2 .. 0.6, the centre on the plateau): the
/// island's acceptance (and the case) changes only where the reach bucket changes, never inside one (no flicker while
/// a picture is scaled), and it is pressed at some size.
#[test]
fn check_s3_islands_change_only_with_the_reach_bucket() {
    let src = cells();
    let h = 0.1f32;
    let model = Model::new(lifted_plate(96, plateau(0.0, 0.0, 0.12, h), |_| true), 256);
    let mut seen: Vec<([u64; 2], u32, Option<SteadyCase>)> = Vec::new();
    for k in 0..=120 {
        let s = 0.2 + 0.4 * k as f32 / 120.0;
        let p = steady(wrapped(Vec3::new(0.0, 0.0, h), Vec3::Z, Vec3::Y, Vec2::splat(s)));
        let w = model.param(&src, &p).expect("steady");
        let r = testkit::reach(&w);
        seen.push(([r[0].to_bits(), r[1].to_bits()], w.steady_info().islands, w.steady_case()));
    }
    let mut buckets: std::collections::BTreeMap<[u64; 2], (u32, Option<SteadyCase>)> = std::collections::BTreeMap::new();
    for (r, islands, case) in &seen {
        let e = buckets.entry(*r).or_insert((*islands, *case));
        assert_eq!(*e, (*islands, *case), "the island flickers inside one reach bucket {:?}", r.map(f64::from_bits));
    }
    let answers: Vec<u32> = seen.iter().map(|e| e.1).collect();
    println!("{} sizes, {} reach buckets, islands per size {answers:?}", seen.len(), buckets.len());
    assert!(answers.contains(&1), "the plateau is never pressed");
}

/// check-S3: the rod object hidden between a Preview and its Final (ARCHITECTURE 6.5a first paragraph: the job's cache
/// rule): the Final is built without the rod (no island) and bakes as a fresh document with the rod hidden; shown
/// again, the rod is a projected island again.
#[test]
fn check_s3_hiding_the_rod_between_a_preview_and_its_final() {
    use crate::document::Commit;
    use crate::history::testkit::doc_state;
    use crate::stamp::{Placement, StampSource};
    let (raw, objects, _) = dome_and_rod_objects();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(raw.clone(), 64);
    let p = s3_placements(&model, Antenna::Separate, r, h, true).into_iter().find(|e| e.0 == "tip").expect("the tip").1;
    let make = |hidden: bool, p: Projector| {
        let mut doc = crate::testutil::doc_from_raw_objects(raw.clone(), &objects, 64);
        if hidden {
            doc.set_hidden_objects(&[false, true]).unwrap();
        }
        let blob = doc.add_image_blob("cells.png", crate::wrap_tests::png_of(&samples::cells_picture(64, 32))).unwrap();
        let id = doc.add_stamp("Cells", StampSource::Image { blob }, Placement::Projected(p), crate::ids::TextureSetId(0)).unwrap();
        (doc, id)
    };
    let (mut doc, id) = make(false, p);
    assert_eq!(doc.stamp_wrap_steady(id).expect("info").islands, 1, "the shown rod is a projected island");
    let moved = Projector { half_size: p.half_size * 1.01, ..p };
    doc.set_stamp_placement(id, Placement::Projected(moved), Commit::Preview).unwrap();
    assert_eq!(doc.stamp_wrap_steady(id).expect("info").islands, 1);
    doc.set_hidden_objects(&[false, true]).unwrap();
    doc.set_stamp_placement(id, Placement::Projected(moved), Commit::Final).unwrap();
    let info = doc.stamp_wrap_steady(id).expect("info");
    println!("after hiding the rod between the Preview and the Final: {info:?}");
    assert_eq!(info.islands, 0, "the Final saw the hidden rod");
    let (mut fresh, _) = make(true, moved);
    assert!(doc_state(&mut doc).sets == doc_state(&mut fresh).sets, "the Final bakes otherwise than a fresh document with the rod hidden");
    doc.set_hidden_objects(&[false, false]).unwrap();
    doc.set_stamp_placement(id, Placement::Projected(p), Commit::Final).unwrap();
    assert_eq!(doc.stamp_wrap_steady(id).expect("info").islands, 1, "shown again: the rod is an island again");
}

/// check-S3: a separate rod floating above the dome (its lowest point 0.9 x and 1.1 x the jump gap above the dome's
/// top) with Jump small gaps on and the centre on its tip. At 0.9 x the gap the rod is a projected island (case C, one
/// island, the dome covered as by the same stamp with Jump off). At 1.1 x the seeded patch does not reach the rod: the
/// build is decided again without the island, case D as with Jump off (the steady anchor on the dome, the rod counted
/// as refused, the dome covered at least 0.95 x as much as with Jump off). Before check-S3's fix it was case B: the
/// legacy layout from the rod's tip (the picture round the rod, the dome bare: coverage 0).
#[test]
fn check_s3_a_rod_near_the_jump_gap() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let half = Vec2::splat(0.35);
    let base = samples::dome_antenna_with(Antenna::Separate, r, h);
    let diag = Model::new(base.clone(), 64).mesh.diag();
    let foot = (1.0f32 - r * r).sqrt();
    // The rod's triangles (sides, top and the bottom inside the dome), as `dome_and_rod_objects` finds them.
    let on_rod_raw = |t: &crate::mesh::RawTriangle| {
        let top = t.positions.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
        t.positions.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * 1.0001) && (top > 1.0 + 1e-4 || top < foot - 0.004)
    };
    let low = base.triangles.iter().filter(|t| on_rod_raw(t)).flat_map(|t| t.positions).map(|q| q.y).fold(f32::INFINITY, f32::min);
    let tip = base.triangles.iter().filter(|t| on_rod_raw(t)).flat_map(|t| t.positions).map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
    for factor in [0.9f32, 1.1] {
        let lift = 1.0 + factor * crate::wrap_param::GAP_JUMP as f32 * diag - low;
        let mut raw = base.clone();
        for t in &mut raw.triangles {
            if on_rod_raw(t) {
                for q in &mut t.positions {
                    q.y += lift;
                }
            }
        }
        let model = Model::new(raw, 256);
        let at = wrapped(Vec3::new(0.0, tip + lift, 0.0), Vec3::Y, Vec3::NEG_Z, half);
        let p = steady(Projector { wrap: WrapOptions { jump_gaps: true, overlap: false }, ..at });
        let w = model.param(&src, &p).expect("steady");
        let off = model.param(&src, &steady(at)).expect("steady, Jump off");
        let info = w.steady_info();
        let on_rod_lifted = |mesh: &MeshData, t: TriId| {
            let p = mesh.tri_positions(t);
            p.iter().all(|q| Vec2::new(q.x, q.z).length() <= r * 1.0001) && p.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max) > 1.0 + 1e-4
        };
        let cover = |w: &WrapParam| {
            let mut n = 0;
            for j in 0..32 {
                for i in 0..32 {
                    let q = Vec2::new(-half.x + (2 * i + 1) as f32 * half.x / 32.0, -half.y + (2 * j + 1) as f32 * half.y / 32.0);
                    n += usize::from(w.surface_of(&model.mesh, q).is_some_and(|sp| !on_rod_lifted(&model.mesh, sp.tri)));
                }
            }
            n as f64 / 1024.0
        };
        let (cov, cov_off) = (cover(&w), cover(&off));
        println!(
            "rod {factor} x the gap above the dome (lift {lift:.4}): case {:?}, {info:?}, seams {}; dome coverage {cov:.4} (Jump off: case {:?}, {cov_off:.4})",
            w.steady_case(),
            w.stats().seams,
            off.steady_case()
        );
        assert_eq!(off.steady_case(), Some(SteadyCase::D), "{factor}: Jump off");
        if factor < 1.0 {
            assert_eq!((w.steady_case(), info.islands), (Some(SteadyCase::C), 1), "{factor}");
        } else {
            assert_eq!(w.steady_case(), Some(SteadyCase::D), "{factor}: the rod out of reach");
            assert!(info.steady_anchor && info.islands == 0 && info.refused >= 1, "{factor}: {info:?}");
        }
        assert!(cov >= 0.95 * cov_off, "{factor}: dome coverage {cov} against {cov_off} with Jump off");
    }
}

/// check-S3 (look at it): the welded rod and the separate rod with Jump on (r 0.04, h 0.3), the cells picture centred on
/// the tip, steady and legacy, baked Full at 1024 and 4096 texels a side, written to `target/wraplock/check-s3/`.
#[test]
#[ignore = "check-S3 pictures (look at them)"]
fn check_s3_rod_pictures() {
    let src = cells();
    let (r, h) = (0.04f32, 0.3f32);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wraplock/check-s3");
    std::fs::create_dir_all(&dir).unwrap();
    for side in [1024u32, 4096] {
        for (kind, jump) in [(Antenna::Welded, false), (Antenna::Separate, true)] {
            let model = Model::new(samples::dome_antenna_with(kind, r, h), side);
            let (p, _, _) = ring_placement(&model, kind, r, h, Aim::Tip, jump).expect("the tip");
            for steady_on in [true, false] {
                let q = if steady_on { steady(p) } else { p };
                let w = model.param(&src, &q).expect("a parameterization");
                let image = model.bake(&w, &src, &q, BakeQuality::Full).remove(0);
                let name = format!("{kind:?}_{side}_{}.png", if steady_on { "steady" } else { "legacy" });
                std::fs::write(dir.join(&name), &*crate::wrap_tests::png_of(&image)).unwrap();
                println!("{name}: case {:?}, {:?}", w.steady_case(), w.steady_info());
            }
        }
    }
}


/// check-S3 (build-S3.md Deviation 4: the hole offset keeps the reuse key's reach and stop, one collect): the largest
/// island D6 lets in (a plateau whose rim encloses 19 % of the picture's bucketed footprint) with the picture's centre
/// on the plateau's top, 0, 0.25 and 0.5 of the plateau's radius off its middle (farther off, the plateau runs out of
/// the base fit's capsule): the plateau is pressed, the anchor lies on the plateau's rim (`anchor_shift` = the distance
/// to the rim within 10 %), and the whole picture is still laid: every one of the 21 x 21 picture points inside 0.9 of
/// the half size that is not on the plateau lands on the plane exactly where the plane's identity map puts it (within
/// 1e-4 of the half size), none is off the surface.
#[test]
fn check_s3_a_big_island_keeps_the_picture_whole() {
    let src = cells();
    let half = Vec2::splat(0.5);
    let h = 0.1f32;
    let probe = Model::new(plane_with_bump(0.25, h, true, 96), 256);
    let reach = testkit::reach(&probe.param(&src, &steady(wrapped(Vec3::new(0.0, h, 0.0), Vec3::Y, Vec3::NEG_Z, half))).expect("steady"));
    let poly = 48.0 * (std::f64::consts::TAU / 96.0).sin();
    let rim = (0.19 * 4.0 * reach[0] * reach[1] / poly).sqrt() as f32;
    // `plane_with_bump` faces +Y; the plane's identity map is checked in its (x, -z) frame (right +X, up -Z).
    let model = Model::new(plane_with_bump(rim, h, true, 96), 256);
    for k in [0.0f32, 0.25, 0.5] {
        let at = Vec3::new(k * rim, h, 0.0);
        let p = steady(wrapped(at, Vec3::Y, Vec3::NEG_Z, half));
        let w = model.param(&src, &p).expect("steady");
        let info = w.steady_info();
        let (mut worst, mut n, mut none) = (0.0f32, 0usize, 0usize);
        for j in 0..21 {
            for i in 0..21 {
                let q = Vec2::new(-0.9 + 1.8 * i as f32 / 20.0, -0.9 + 1.8 * j as f32 / 20.0) * half;
                let Some(sp) = w.surface_of(&model.mesh, q) else {
                    none += 1;
                    continue;
                };
                if model.mesh.tri_positions(sp.tri).iter().any(|v| v.y.abs() > 1e-5) {
                    continue;
                }
                let want = Vec3::new(at.x + q.x, 0.0, -q.y);
                worst = worst.max(sp.position.distance(want));
                n += 1;
            }
        }
        let to_rim = rim - k * rim;
        println!("a 19 % plateau (rim {rim:.4}), the centre {k} of its radius off: case {:?}, {info:?}, relaxed {}; {n} plane points, worst {worst:.2e}, {none} off the surface (distance to the rim {to_rim:.4})", w.steady_case(), w.stats().relaxed);
        assert_eq!((w.steady_case(), info.islands), (Some(SteadyCase::C), 1), "{k}");
        assert!((info.anchor_shift - to_rim).abs() <= 0.1 * rim, "{k}: anchor_shift {} against {to_rim}", info.anchor_shift);
        assert_eq!(none, 0, "{k}: picture points off the surface");
        assert!(n > 200 && worst <= 1e-4 * half.x, "{k}: the plane is not laid as the plane ({worst}, {n} points)");
    }
}

/// check-S3 (plan 3.5 item 5; mutation M12 of check-S3.md: without `Patch::refresh_around` every other test stayed
/// green): after the pressing the patch's derived data match its positions: every triangle's `geo` is the normal of its
/// corners as `tri_geo` computes it, every vertex's `min_edge` / `max_edge` are the shortest and longest edge at it, and
/// vertices were moved (the welded rod pressed: case C). Read by a test hook after the collect and the pressing.
#[test]
fn check_s3_a_pressed_patch_keeps_its_invariants() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    // (patches seen, triangles with a stale geo, vertices with stale edge lengths, vertices moved off the mesh)
    let report = std::sync::Arc::new(std::sync::Mutex::new([0usize; 4]));
    let rep = report.clone();
    patch_hook::install(Box::new(move |e: &mut PatchEdit<'_>| {
        let (pos, tv) = (e.pos(), e.tv());
        let geo = |p: [DVec3; 3]| {
            let [a, b, d] = p;
            let g = (b - a).cross(d - a);
            let len = g.length();
            let scale = (b - a).length_squared().max((d - a).length_squared()).max((d - b).length_squared());
            if len > 1e-12 * scale && len.is_finite() { g / len } else { DVec3::ZERO }
        };
        let mut out = [1usize, 0, 0, 0];
        let mut real = vec![None::<DVec3>; pos.len()];
        for (t, c) in tv.iter().enumerate() {
            if e.geo()[t] != geo(c.map(|v| pos[v as usize])) {
                out[1] += 1;
            }
            let m = e.mesh.tri_positions(e.tris()[t]);
            for k in 0..3 {
                real[c[k] as usize] = Some(m[k].as_dvec3());
            }
        }
        for v in 0..pos.len() as u32 {
            let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
            for &t in e.vtris(v) {
                let c = tv[t as usize];
                for k in 0..3 {
                    let (a, b) = (c[k], c[(k + 1) % 3]);
                    if a != v && b != v {
                        continue;
                    }
                    let l3 = pos[a as usize].distance(pos[b as usize]);
                    if l3 > 0.0 {
                        lo = lo.min(l3);
                        hi = hi.max(l3);
                    }
                }
            }
            if e.min_edge()[v as usize] != lo || e.max_edge()[v as usize] != hi {
                out[2] += 1;
            }
            if real[v as usize].is_some_and(|q| q.distance(pos[v as usize]) > 1e-6) {
                out[3] += 1;
            }
        }
        let mut s = rep.lock().unwrap();
        for k in 0..4 {
            s[k] += out[k];
        }
        None
    }));
    let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 256);
    let mut cases = 0;
    for (what, p) in s3_placements(&model, Antenna::Welded, r, h, false) {
        let w = model.param(&src, &p).expect("steady");
        println!("{what}: case {:?}, {:?}", w.steady_case(), w.steady_info());
        cases += usize::from(w.steady_case() == Some(SteadyCase::C));
    }
    patch_hook::clear();
    let s = *report.lock().unwrap();
    println!("patches {}, stale geo {}, stale edge lengths {}, vertices moved {}", s[0], s[1], s[2], s[3]);
    assert!(cases >= 2 && s[3] > 0, "nothing pressed ({cases} case C builds, {} vertices moved)", s[3]);
    assert_eq!((s[1], s[2]), (0, 0), "the pressed patch's geo / edge lengths do not match its positions");
}

/// check-S3 (the main session's decision "anchor off the island"; mutation M3 of check-S3.md: with the anchor allowed on
/// a pressed triangle every other test stayed green): with the centre on the welded rod's tip (O* on the axis) the anchor
/// is the base triangle nearest O*, on the rod's foot ring, so the hole-style offset is the rod's radius (within 10 %);
/// beside the rod (the centre on the dome) there is no offset.
#[test]
fn check_s3_the_anchor_is_off_the_island() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        let src = ring_src();
        let h = 0.3f32;
        for r in [0.04f32, 0.012] {
            let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 256);
            for (what, p) in s3_placements(&model, Antenna::Welded, r, h, false) {
                if what != "tip" && what != "beside" {
                    continue;
                }
                let w = model.param(&src, &p).expect("steady");
                let info = w.steady_info();
                println!("r {r}, {what}: case {:?}, {info:?}", w.steady_case());
                assert_eq!((w.steady_case(), info.islands), (Some(SteadyCase::C), 1), "r {r}, {what}");
                if what == "tip" {
                    assert!((info.anchor_shift - r).abs() <= 0.1 * r, "r {r}: anchor_shift {} against the rod's radius", info.anchor_shift);
                } else {
                    assert_eq!(info.anchor_shift, 0.0, "r {r}, beside");
                }
            }
        }
    });
}

/// check-S3 (hard rule 2: legacy builds bake exactly as before; mutation M11 of check-S3.md: a legacy build relaxed to
/// convergence turned only one unit test red, through its old-path check): the layouts of legacy builds of the S3 dome
/// fixtures are frozen (`layout_print`; the same four values on ef2d378, before S3, and on eb5bbdd, S3): the
/// plain dome's pole (relaxed), the welded rod's tip (relaxed, seams), the separate rod's tip with Jump small gaps on and
/// the rod in a hole with Jump off.
#[test]
fn check_s3_legacy_layouts_are_frozen() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let mut prints: Vec<(String, u64)> = Vec::new();
    let none = Model::new(samples::dome_antenna_with(Antenna::None, r, h), 256);
    let w = none.param(&src, &wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35))).expect("legacy");
    prints.push(("dome pole".to_owned(), layout_print(&w)));
    for (kind, jump) in [(Antenna::Welded, false), (Antenna::Separate, true), (Antenna::SeparateInHole, false)] {
        let model = Model::new(samples::dome_antenna_with(kind, r, h), 256);
        let (p, _, _) = ring_placement(&model, kind, r, h, Aim::Tip, jump).expect("the tip");
        let w = model.param(&src, &Projector { steady: false, ..p }).expect("legacy");
        prints.push((format!("{kind:?} tip, Jump {jump}"), layout_print(&w)));
    }
    println!("{prints:#x?}");
    let frozen: [u64; 4] = [0x3268_4b0e_8e33_d6f9, 0x6a10_560b_2b7c_aa96, 0xcaac_9573_e478_d094, 0x72c8_4340_5b7f_7f9e];
    for ((what, got), want) in prints.iter().zip(frozen) {
        assert_eq!(*got, want, "{what}: the legacy layout changed");
    }
}

// ======================================================================================================================
// ----- S4: levelling (plan 3.6), the whole new drag path, the numbers of the S5 decision -----
// ======================================================================================================================

use crate::wrap_param::base::level_knob;
use crate::wrap_param::{LEVEL_MAX_DEG, LEVEL_MIN_DEG, LEVEL_WINDOW};

/// The build of `p` with levelling switched off on this thread (`level_knob`): the layout S4 starts from.
pub(crate) fn unlevelled(model: &Model, src: &PremulMips, p: &Projector) -> Option<WrapParam> {
    level_knob::set_off(true);
    let w = model.param(src, p);
    level_knob::set_off(false);
    w
}

/// The build of `p` with its layout turned by `deg` degrees before the levelling measures it (`level_knob`), and the
/// levelling's record (the mean angle before, the turn, the mean angle measured again after it; `None` when the build
/// is not levelled: an exact seed, several turns, a closed spine, a legacy build).
pub(crate) fn turned_by_hand(model: &Model, src: &PremulMips, p: &Projector, deg: f64) -> (Option<WrapParam>, Option<level_knob::Record>) {
    let _ = level_knob::take();
    level_knob::set_pre_turn(deg);
    let w = model.param(src, p);
    level_knob::set_pre_turn(0.0);
    (w, level_knob::take())
}

/// One position of the whole new path of a drag (plan S4): the footprint probe's origin and normal under `ray` (plan
/// 3.2, `m` the picture's smaller half size), the frame `moved_locked` makes there from `start` with the drag's lock
/// (plan 3.1). `None` when the probe or the lock finds no frame.
pub(crate) fn steady_frame_at(model: &Model, cam: &Cam, start: &Projector, lock: (Vec3, bool), ray: &Ray, m: f32) -> Option<Projector> {
    let probe = crate::footprint::footprint_probe_by(&|r: &Ray| cast(model, r), ray, cam.right, cam.up, m)?;
    locked(start, probe.origin, probe.normal, lock, ray.dir)
}

/// The start of a steady drag as the Stamp tool places a steady stamp under `ray` (the probe's origin and normal, the
/// camera's up) and its lock (the press ray through it).
pub(crate) fn steady_start(model: &Model, cam: &Cam, ray: &Ray, half: Vec2, wrap: WrapOptions) -> (Projector, (Vec3, bool)) {
    let m = half.x.abs().min(half.y.abs());
    let probe = crate::footprint::footprint_probe_by(&|r: &Ray| cast(model, r), ray, cam.right, cam.up, m).expect("a probe at the start");
    let start = Projector { wrap, ..steady(wrapped(probe.origin, probe.normal, cam.up, half)) };
    let lock = lock_of(&start, ray.dir, cam);
    (start, lock)
}

/// A drag over `rays` measured on the whole new path (probe, lock, steady layout; levelling switched off with `level`
/// false): the frame's screen angle and the laid picture's angle at the centre and at `-+0.8 hw` (as `angle_run`), and
/// each position's `level_deg`.
pub(crate) fn steady_angle_run(model: &Model, src: &PremulMips, cam: &Cam, rays: &[(Ray, Hit)], half: Vec2, level: bool) -> (DragAngles, Vec<f32>) {
    let (start, lock) = steady_start(model, cam, &rays[0].0, half, WrapOptions::default());
    let (hw, hh) = (half.x.abs(), half.y.abs());
    let m = hw.min(hh);
    let (mut frame, mut centre, mut left, mut right, mut levels) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut ms = 0.0;
    for (ray, _) in rays {
        let Some(p) = steady_frame_at(model, cam, &start, lock, ray, m) else {
            frame.push(None);
            continue;
        };
        frame.push(Some(screen_angle(&p, cam)));
        let t = Instant::now();
        let param = if level { model.param(src, &p) } else { unlevelled(model, src, &p) };
        ms += t.elapsed().as_secs_f64() * 1e3;
        let at = |x: f32| param.as_ref().and_then(|w| surface_angle(&model.mesh, w, hh, Vec2::new(x, 0.0), cam));
        centre.push(at(0.0));
        left.push(at(-0.8 * hw));
        right.push(at(0.8 * hw));
        levels.push(param.as_ref().map_or(f32::NAN, |w| w.steady_info().level_deg));
    }
    (DragAngles { frame: run_of(&frame), centre: run_of(&centre), left: run_of(&left), right: run_of(&right), positions: rays.len(), params_ms: ms }, levels)
}

/// The steady drag of one of E0's drag cases (48 positions), levelled or not.
pub(crate) fn steady_drag(case: &DragCase, level: bool) -> (DragAngles, Vec<f32>) {
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    assert!(hits.len() == 48, "{}: {} of 48 rays hit", case.name, hits.len());
    steady_angle_run(&model, &cells(), &case.cam, &hits, case.half, level)
}

/// `coarse_vertex_rows` on the whole new path: the picture placed where the Stamp tool puts a steady stamp with the
/// cursor on the vertex (the probe's origin and normal), the steady layout (levelled or not). Returns the rows' angle
/// on the centre row and half way up, the vertex and `level_deg`.
pub(crate) fn coarse_vertex_rows_steady(raw: RawMesh, towards: Vec3, level: bool) -> (f32, f32, Vec3, f32) {
    let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let model = Model::new(raw, 64);
    let cam = Cam::looking(-v.normalize(), Vec3::Y);
    let half = Vec2::new(0.4, 0.2);
    let (p, _) = steady_start(&model, &cam, &cam.ray_through(v, 5.0), half, WrapOptions::default());
    let src = cells();
    let w = if level { model.param(&src, &p) } else { unlevelled(&model, &src, &p) }.expect("a parameterization");
    let diff = |y: f32| -> f32 {
        match (row_dir(&model, &w, half.x, -0.5 * half.x, y, &cam), row_dir(&model, &w, half.x, 0.45 * half.x, y, &cam)) {
            (Some(l), Some(r)) => wrap_deg(r - l).abs(),
            _ => f32::NAN,
        }
    };
    (diff(0.0), diff(0.5 * half.y), v, w.steady_info().level_deg)
}

/// `level_deg` over a run: range, largest step, how many were not turned.
fn lv(levels: &[f32]) -> String {
    let fin: Vec<f32> = levels.iter().copied().filter(|x| x.is_finite()).collect();
    let (lo, hi) = fin.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)));
    let step = fin.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let zero = fin.iter().filter(|x| **x == 0.0).count();
    format!("{lo:.2} .. {hi:.2} (step {step:.2}, {zero} of {} not turned)", fin.len())
}

/// The relaxed, levelled steady fixtures of the levelling tests: layouts with several triangles in the window and a
/// clamp of `LEVEL_MAX_DEG` (pictures within 2 : 1 ... 1 : 1): the Sphere sample, the plain dome at its pole, the welded
/// rod's tip (case C: pressed triangles left out), the rough field, the faceted icosphere of level 3.
fn level_cases() -> Vec<(&'static str, RawMesh, Projector)> {
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    let welded = samples::dome_antenna_with(Antenna::Welded, 0.04, 0.3);
    let tip = s3_placements(&Model::new(welded.clone(), 64), Antenna::Welded, 0.04, 0.3, false).into_iter().find(|e| e.0 == "tip").expect("the tip").1;
    let rough = rough_field(24, 0.35, 7);
    let rough_hit = cast(&Model::new(rough.clone(), 64), &Ray::new(Vec3::new(0.3, 0.2, 5.0), Vec3::NEG_Z)).expect("the field");
    let ico = samples::faceted(&samples::bumpy_sphere(3, 0, 0.0));
    let ico_dir = Vec3::new(0.2, 0.3, 1.0).normalize();
    let ico_hit = cast(&Model::new(ico.clone(), 64), &Ray::new(ico_dir * 3.0, -ico_dir)).expect("the icosphere");
    vec![
        ("Sphere sample", samples::uv_sphere(64, 32, 1.0), steady(wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.4, 0.3)))),
        ("dome pole", samples::dome_antenna_with(Antenna::None, 0.04, 0.3), steady(wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)))),
        ("welded rod tip", welded, tip),
        ("rough field", rough, steady(wrapped(rough_hit.position, Vec3::Z, Vec3::Y, Vec2::new(2.0, 1.5)))),
        ("faceted icosphere level 3", ico, steady(wrapped(ico_hit.position, ico_hit.normal, Vec3::Y, Vec2::new(0.4, 0.3)))),
    ]
}

/// An independent re-derivation of plan 3.6 steps 1-3 from the stored layer (the f32 corners and the mesh's own
/// triangles; the window, the facing from the layout's own orientation): (the weighted mean angle of the triangles'
/// maps' rotations, the plan's weighted mean angle of the image of the layout's x axis, the triangles counted); degrees.
fn own_level_angle(model: &Model, w: &WrapParam, p: &Projector) -> (f64, f64, u32) {
    let (right, up, out) = p.axes();
    let (right, up, out) = (right.as_dvec3(), up.as_dvec3(), out.as_dvec3());
    let reach = testkit::reach(w);
    let rho = LEVEL_WINDOW * reach[0].min(reach[1]);
    let pressed = testkit::pressed(w);
    let (mut sp, mut cp, mut sx, mut cx, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u32);
    for (k, (tris, corners)) in testkit::layers(w).iter().enumerate() {
        for (i, (&t, q)) in tris.iter().zip(corners).enumerate() {
            if pressed[k].get(i).copied().unwrap_or(false) {
                continue;
            }
            let q = q.map(|c| DVec2::new(c[0] as f64, c[1] as f64));
            let pp = model.mesh.tri_positions(t).map(|v| v.as_dvec3());
            // The map M with M (q1 - q0) = P1 - P0 and M (q2 - q0) = P2 - P0: its columns are the images of (1, 0), (0, 1).
            let (a1, a2) = (q[1] - q[0], q[2] - q[0]);
            let det = a1.x * a2.y - a1.y * a2.x;
            if det.abs() < 1e-18 {
                continue;
            }
            let (b1, b2) = (pp[1] - pp[0], pp[2] - pp[0]);
            let mx = (b1 * a2.y - b2 * a1.y) / det;
            let my = (b2 * a1.x - b1 * a2.x) / det;
            let nl = mx.cross(my);
            if nl.length() == 0.0 {
                continue;
            }
            let mid = (q[0] + q[1] + q[2]) / 3.0;
            let win = (1.0 - mid.length_squared() / (rho * rho)).max(0.0);
            let wt = 0.5 * b1.cross(b2).length() * nl.normalize().dot(out).max(0.0) * win * win;
            if wt <= 0.0 {
                continue;
            }
            let polar = (mx.dot(up) - my.dot(right)).atan2(mx.dot(right) + my.dot(up));
            let xonly = mx.dot(up).atan2(mx.dot(right));
            sp += wt * polar.sin();
            cp += wt * polar.cos();
            sx += wt * xonly.sin();
            cx += wt * xonly.cos();
            n += 1;
        }
    }
    (sp.atan2(cp).to_degrees(), sx.atan2(cx).to_degrees(), n)
}

/// `steady_levelling_zeroes_the_mean_angle` (plan S4): a relaxed layout turned by hand by 1, 5 and 14 degrees (both
/// ways) before the levelling: the turn equals the mean angle then measured, and measured again after the turn the mean
/// angle is under 0.01 degree; turned by 20 degrees, the turn is exactly 15 (`LEVEL_MAX_DEG`). A turn by hand moves the
/// mean angle by exactly that (the measure turns with the layout); the stored layer's mean angle, derived again
/// independently (`own_level_angle`), is under 0.01 degree after the turn too (this pins the sign of the turn).
#[test]
fn steady_levelling_zeroes_the_mean_angle() {
    let src = cells();
    let mut worst_after = 0.0f64;
    for (what, raw, p) in level_cases() {
        let model = Model::new(raw, 256);
        let (w0, r0) = turned_by_hand(&model, &src, &p, 0.0);
        let w0 = w0.expect("a parameterization");
        let (before0, theta0, _) = r0.unwrap_or_else(|| panic!("{what}: not levelled ({:?})", w0.stats()));
        let reach = testkit::reach(&w0);
        let clamp = LEVEL_MAX_DEG.min((0.5 * reach[1] / reach[0]).min(1.0).asin().to_degrees());
        println!(
            "{what}: case {:?}, relaxed {}, mean angle {:.4} deg over {} triangles (weight {:.3e}), turned {:.4}, clamp {clamp:.2}",
            w0.steady_case(),
            w0.stats().relaxed,
            before0.phi.to_degrees(),
            before0.count,
            before0.weight,
            theta0.to_degrees()
        );
        assert!((w0.stats().relaxed || w0.steady_info().smooth_surface) && before0.count >= 3, "{what}: a relaxed layout (or one the smooth surface laid) with triangles in the window");
        assert_eq!(clamp, LEVEL_MAX_DEG, "{what}: the clamp is LEVEL_MAX_DEG");
        for pre in [1.0f64, 5.0, 14.0, -1.0, -5.0, -14.0, 20.0, -20.0] {
            let (w, r) = turned_by_hand(&model, &src, &p, pre);
            let w = w.expect("a parameterization");
            let (before, theta, after) = r.expect("levelled");
            // The layout turned counter-clockwise by `pre`: its x axis on the surface turned clockwise by as much.
            let want = wrap_rad(before0.phi - pre.to_radians());
            assert!((before.phi - want).abs() <= 1e-9, "{what}, {pre}: the mean angle {} after the hand turn, want {want}", before.phi);
            assert!(before.count == before0.count && (before.weight - before0.weight).abs() <= 1e-12 * before0.weight, "{what}, {pre}: the weights turn with the layout");
            let (own, own_x, own_n) = own_level_angle(&model, &w, &p);
            println!(
                "  {what}, turned by hand {pre:+}: mean angle {:.4}, turned {:.4}, after {:.2e} deg; own re-derivation after: {own:.2e} deg ({own_n} triangles), the plan's x-axis angle after: {own_x:.4} deg",
                before.phi.to_degrees(),
                theta.to_degrees(),
                after.phi.to_degrees()
            );
            assert_eq!(w.steady_info().level_deg, theta.to_degrees() as f32, "{what}, {pre}: level_deg");
            if before.phi.abs() <= LEVEL_MAX_DEG.to_radians() {
                assert!((theta - before.phi).abs() <= 1e-12, "{what}, {pre}: turned {theta} for a mean angle {}", before.phi);
                assert!(after.phi.to_degrees().abs() < 0.01, "{what}, {pre}: {} degrees left", after.phi.to_degrees());
                assert!(own.abs() < 0.01, "{what}, {pre}: the stored layer's own mean angle is {own} degrees (the sign of the turn)");
                worst_after = worst_after.max(after.phi.abs().to_degrees()).max(own.abs());
            } else {
                assert_eq!(theta.abs(), LEVEL_MAX_DEG.to_radians(), "{what}, {pre}: turned by exactly LEVEL_MAX_DEG");
                assert_eq!(theta.signum(), before.phi.signum(), "{what}, {pre}: towards the mean angle");
                assert!((after.phi - (before.phi - theta)).abs() <= 1e-9, "{what}, {pre}: the rest {} after a turn of {theta}", after.phi);
            }
        }
    }
    println!("largest mean angle left after a turn: {worst_after:.2e} degrees");
}

/// `steady_levelling_is_rigid` (plan S4): the turn changes nothing but the layout's direction. On the levelling
/// fixtures, the cone tip (S4 cut) and a picture over most of the Sphere sample (seams where its halves meet), each
/// turned by hand by 7 degrees first: every stored triangle keeps its depths bit for bit, its edge lengths and area
/// within 1e-9 relative, its corners are the turned corners; every seam edge is turned with the triangles; and the
/// build's `flipped`, seams (per rule), `cut_tris`, `relaxed` and `covered` equal those of the same build not levelled.
#[test]
fn steady_levelling_is_rigid() {
    let src = cells();
    let mut cases: Vec<(&str, RawMesh, Projector)> = level_cases();
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    cases.push(("most of the Sphere sample", samples::uv_sphere(64, 32, 1.0), steady(wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(1.4, 0.7)))));
    cases.push(("most of the faceted icosphere of level 3", samples::faceted(&samples::bumpy_sphere(3, 0, 0.0)), steady(wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(1.4, 0.7)))));
    let s3 = (1.0f32 / 3.0).sqrt();
    cases.push(("fine cube corner (an S4 cut)", subdivide(&samples::seam_cube(1.5), 4), steady(wrapped(Vec3::splat(0.75), Vec3::splat(s3), Vec3::Y, Vec2::new(0.4, 0.3)))));
    cases.push(("dome with a hole", plain_hole_dome(), steady(wrapped(Vec3::Y, Vec3::Y, Vec3::NEG_Z, Vec2::splat(0.35)))));
    let mut seam_edges = 0usize;
    for (what, raw, p) in cases {
        let model = Model::new(raw, 256);
        level_knob::set_capture(true);
        level_knob::set_off(true);
        let (plain, _) = turned_by_hand(&model, &src, &p, 7.0);
        let _ = level_knob::take_layouts();
        level_knob::set_off(false);
        let (levelled, record) = turned_by_hand(&model, &src, &p, 7.0);
        let layouts = level_knob::take_layouts();
        level_knob::set_capture(false);
        let (plain, levelled) = (plain.expect("a parameterization"), levelled.expect("a parameterization"));
        let ((tris0, seams0), (tris1, seams1)) = layouts.unwrap_or_else(|| panic!("{what}: not levelled"));
        let theta = record.expect("a record").1;
        let (sn, cs) = theta.sin_cos();
        let turn = |v: DVec2| DVec2::new(cs * v.x - sn * v.y, sn * v.x + cs * v.y);
        let scale = tris0.iter().flat_map(|t| t.1).map(|c| c.length()).fold(1e-12f64, f64::max);
        let (mut len_worst, mut corner_worst) = (0.0f64, 0.0f64);
        assert_eq!(tris0.len(), tris1.len(), "{what}");
        for (a, b) in tris0.iter().zip(&tris1) {
            assert_eq!(a.0, b.0, "{what}: the same triangles in the same order");
            assert_eq!(a.2.map(f64::to_bits), b.2.map(f64::to_bits), "{what}: depths");
            for k in 0..3 {
                let (la, lb) = (a.1[k].distance(a.1[(k + 1) % 3]), b.1[k].distance(b.1[(k + 1) % 3]));
                len_worst = len_worst.max((la - lb).abs() / la.max(1e-300));
                corner_worst = corner_worst.max(turn(a.1[k]).distance(b.1[k]) / scale);
            }
            let (aa, ab) = ((a.1[1] - a.1[0]).perp_dot(a.1[2] - a.1[0]), (b.1[1] - b.1[0]).perp_dot(b.1[2] - b.1[0]));
            len_worst = len_worst.max((aa - ab).abs() / aa.abs().max(1e-300));
        }
        assert_eq!(seams0.len(), seams1.len(), "{what}: seam edges");
        for (a, b) in seams0.iter().zip(&seams1) {
            for k in 0..2 {
                corner_worst = corner_worst.max(turn(a[k]).distance(b[k]) / scale);
            }
        }
        seam_edges += seams0.len();
        let (s0, s1) = (plain.stats(), levelled.stats());
        println!(
            "{what}: turned {:.4} deg, {} triangles, {} seam edges, worst length / area change {len_worst:.2e}, worst corner off the turn {corner_worst:.2e}; flipped {} / {}, seams {:?} / {:?}, covered {} / {}",
            theta.to_degrees(),
            tris0.len(),
            seams0.len(),
            s0.flipped,
            s1.flipped,
            s0.seams_by_rule,
            s1.seams_by_rule,
            s0.covered,
            s1.covered
        );
        assert!(theta.abs() >= 1f64.to_radians(), "{what}: a turn to measure ({} deg)", theta.to_degrees());
        assert!(len_worst <= 1e-9 && corner_worst <= 1e-12, "{what}: not rigid ({len_worst:.2e}, {corner_worst:.2e})");
        assert_eq!((s0.flipped, s0.relaxed), (s1.flipped, s1.relaxed), "{what}: flips");
        // The counts inside the picture's rectangle (seams, cut triangles, covered) are equal where the rectangle holds
        // whole surface and no seam; where a cut meets the rectangle's border (the cube corner) the rectangle, which
        // does not turn, holds another part of it after the turn (build-S4.md).
        if s0.covered == 1.0 && s0.seams == 0 {
            assert_eq!((s0.seams, s0.seams_by_rule, s0.cut_tris, s0.covered), (s1.seams, s1.seams_by_rule, s1.cut_tris, s1.covered), "{what}: seams, cuts, covered");
        }
    }
    assert!(seam_edges > 0, "a fixture with seam edges");
}

/// S4 (plan 3.6 step 1, "orient < 0 mirrors"; the checker's mirrored stamp and reversed component): the levelling's
/// measure does not depend on the winding or on a mirrored picture. The Sphere sample and the faceted icosphere of
/// level 3 with every triangle's winding reversed (every laid triangle then has `orient < 0`), and the stamp mirrored
/// (`flip_x`, `flip_y`: the bake mirrors the picture, the layout is the same), each turned by hand by 5 degrees: the
/// mean angle measured, the turn and the stored layout equal the plain build's.
#[test]
fn steady_levelling_ignores_the_winding_and_a_mirrored_picture() {
    let src = cells();
    for (what, raw, p) in level_cases().into_iter().filter(|c| c.0 == "Sphere sample" || c.0 == "faceted icosphere level 3") {
        let model = Model::new(raw.clone(), 256);
        let (w, r) = turned_by_hand(&model, &src, &p, 5.0);
        let (w, (before, theta, _)) = (w.expect("a parameterization"), r.expect("levelled"));
        let mut reversed = raw.clone();
        samples::reverse_winding(&mut reversed);
        let reversed = Model::new(reversed, 256);
        let (wr, rr) = turned_by_hand(&reversed, &src, &p, 5.0);
        let (wr, (before_r, theta_r, _)) = (wr.expect("a parameterization"), rr.expect("levelled"));
        let (wm, rm) = turned_by_hand(&model, &src, &Projector { flip_x: true, flip_y: true, ..p }, 5.0);
        let (wm, (before_m, theta_m, _)) = (wm.expect("a parameterization"), rm.expect("levelled"));
        println!(
            "{what}: mean angle {:.6} / reversed winding {:.6} / mirrored {:.6} deg (over {} / {} / {} triangles), turned {:.6} / {:.6} / {:.6}",
            before.phi.to_degrees(),
            before_r.phi.to_degrees(),
            before_m.phi.to_degrees(),
            before.count,
            before_r.count,
            before_m.count,
            theta.to_degrees(),
            theta_r.to_degrees(),
            theta_m.to_degrees()
        );
        assert!(before.count >= 3 && before_r.count == before.count, "{what}: the reversed triangles count (orient < 0 mirrors the normal)");
        // The reversed mesh is welded, laid and relaxed with its corners in another order (its converged layout differs
        // by about 0.001 degree): the same turn within 0.01 degree.
        assert!((before_r.phi - before.phi).abs() <= 0.01f64.to_radians() && (theta_r - theta).abs() <= 0.01f64.to_radians(), "{what}: the reversed winding levels differently");
        assert_eq!((before_m.phi.to_bits(), theta_m.to_bits()), (before.phi.to_bits(), theta.to_bits()), "{what}: a mirrored picture levels differently");
        assert_eq!(testkit::layers(&wm), testkit::layers(&w), "{what}: a mirrored picture has another layout");
        let _ = wr;
    }
}

/// The fixtures of `steady_exact_seeds_are_never_levelled` (a plane, WA1's cylinder away from and on its seam, a cone's
/// side, a fold, WA5's cube edge, a flat grid, Jump across WA16's coplanar blocks), shared with check:S4's
/// `check_s4_exact_seeds_with_the_view_are_never_levelled`.
fn exact_seed_cases() -> Vec<(String, RawMesh, Projector)> {
    let mut cases: Vec<(String, RawMesh, Projector)> = featureless_cases()
        .into_iter()
        .filter(|c| ["plane (flat_quad)", "flat grid (bumpy_plate(16, 0))", "WA1 cylinder, away from the seam", "WA1 cylinder, on the seam", "WA5 cube edge"].contains(&c.0))
        .map(|(w, r, p)| (w.to_owned(), r, p))
        .collect();
    let cone = s3_cone_fan(48);
    let cone_hit = cast(&Model::new(cone.clone(), 64), &Ray::new(Vec3::new(3.0, 0.45, 0.05), Vec3::NEG_X)).expect("the cone's side");
    cases.push(("cone side".to_owned(), cone, wrapped(cone_hit.position, cone_hit.normal, Vec3::Y, Vec2::new(0.15, 0.08))));
    let fold = samples::fold(90.0);
    let fold_hit = cast(&Model::new(fold.clone(), 64), &Ray::new(Vec3::new(0.8, 0.5, -3.0), Vec3::Z)).expect("the fold");
    cases.push(("fold (90 degrees)".to_owned(), fold, wrapped(fold_hit.position, fold_hit.normal, Vec3::Y, Vec2::new(0.4, 0.2))));
    let mut g = 0.01f32;
    for _ in 0..8 {
        g = 0.005 * ((2.0 + g) * (2.0 + g) + 2.0).sqrt();
    }
    cases.push(("Jump across two coplanar blocks (WA16)".to_owned(), samples::two_blocks(g), Projector { wrap: WrapOptions { jump_gaps: true, overlap: false }, ..wrapped(Vec3::new(0.7, 1.0, 0.5), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.6, 0.2)) }));
    cases
}

/// `steady_exact_seeds_are_never_levelled` (plan S4): a plane, WA1's cylinder (away from and on its seam), a cone's
/// side, a fold, WA5's cube edge, a flat grid and Jump small gaps across two coplanar blocks (WA16's): the steady build
/// keeps the seed (not relaxed), is never levelled (no levelling ran, `level_deg` 0) and lays the legacy layout bit for
/// bit (Jump small gaps off and on).
#[test]
fn steady_exact_seeds_are_never_levelled() {
    let src = cells();
    // check:S4: the fixtures are shared with `check_s4_exact_seeds_with_the_view_are_never_levelled`.
    for (what, raw, p) in exact_seed_cases() {
        let model = Model::new(raw, 256);
        for jump in [p.wrap.jump_gaps, true] {
            let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..p };
            let legacy = model.param(&src, &p).expect("a parameterization");
            let (st, record) = turned_by_hand(&model, &src, &steady(p), 7.0);
            let st = st.expect("a parameterization");
            println!("{what}, Jump {jump}: case {:?}, relaxed {}, {:?}, jumps {}", st.steady_case(), st.stats().relaxed, st.steady_info(), st.stats().jumps);
            assert!(!st.stats().relaxed, "{what}: an exact seed");
            assert!(record.is_none(), "{what}: levelling ran on an exact seed");
            assert_eq!(st.steady_info().level_deg, 0.0, "{what}");
            assert_eq!(layout_print(&st), layout_print(&legacy), "{what}, Jump {jump}: the steady layout differs from the legacy one");
        }
    }
}

/// The drags of `steady_drag_is_smooth_on_a_faceted_ball` and its companion: (E0's case, the S4 centre limit (step,
/// drift), the old path's centre step limit (2 L) where the plan has one).
fn s4_drag_cases() -> Vec<(DragCase, (f32, f32), Option<f32>)> {
    let mut out = Vec::new();
    for case in drag_cases() {
        let row = match case.name {
            "faceted uv_sphere(8, 6)" => ((2.0, 3.0), Some(4.0)),
            "rough_field(24, 0.35, 7)" => ((3.0, 4.0), Some(6.0)),
            "control uv_sphere(64, 32)" => ((1.0, 1.0), None),
            _ => continue,
        };
        out.push((case, row.0, row.1));
    }
    out
}

/// How a row of S4b's drag table is checked (build-S4b.md "Final limits"; the main session's rule of 2026-12-01):
/// `Limit(l)` = the measured S4b value x 1.15 rounded up to 0.1 degree, asserted together with the old path at least
/// 1.5 x `l`; `Cap(l)` = an absolute ceiling (the cube edge's 0.5-degree floor, where the old path was already steady);
/// `NoRegression` = S4b at most the old path + 10 % (a row whose old path does not reach 1.5 x the limit, and the
/// geometric rows: far points, the cube corner, the coarse vertex); `Recorded` = printed only (a geometric row where S4b
/// is over the old path + 10 % today).
#[derive(Copy, Clone, Debug)]
pub(crate) enum Check {
    Limit(f32),
    Cap(f32),
    NoRegression,
    Recorded,
}

/// Checks one number of a drag against its row (`fails` collects the misses) and returns its line for the output.
fn check_row(fails: &mut Vec<String>, what: &str, new: f32, old: f32, check: Check) -> String {
    let ok = match check {
        Check::Limit(l) => {
            if old < 1.5 * l {
                fails.push(format!("{what}: the old path {old:.2} is under 1.5 x the limit {l}"));
            }
            new <= l
        }
        Check::Cap(l) => new <= l,
        Check::NoRegression => new <= 1.1 * old,
        Check::Recorded => true,
    };
    if !ok {
        fails.push(format!("{what}: S4b {new:.2} ({check:?}, old path {old:.2})"));
    }
    format!("{what}: S4b {new:.2}, old {old:.2} ({check:?})")
}

/// S4b's drag table (build-S4b.md "Final limits"): per E0 drag case the checks of the laid picture's centre, its
/// windowed mean up (within 0.5 hw) and its far points (-+0.8 hw), each as [step, drift] over the 48 positions.
pub(crate) struct DragRow {
    pub(crate) name: &'static str,
    pub(crate) centre: [Check; 2],
    pub(crate) mean: [Check; 2],
    pub(crate) left: [Check; 2],
    pub(crate) right: [Check; 2],
    /// Smooth over facets: the whole picture's turn on the screen (`S4bRun::affine`), [step, drift].
    pub(crate) whole: [Check; 2],
    /// Smooth over facets: the largest jump of a picture point between two positions over hw (`S4bRun::jump`).
    pub(crate) jump: Check,
}

pub(crate) fn s4b_rows() -> Vec<DragRow> {
    use Check::{Cap, Limit, NoRegression as Nr, Recorded as Rec};
    // Smooth over facets (2026-12-03): the rows re-derived by the S4b rule (limit = the measured value x 1.15 rounded up
    // to 0.1, where the old path is at least 1.5 x it; else no regression against the old path; jump / hw to 0.01). The
    // centre angle on the coarse balls is recorded: it is the direction of the picture's up on the one facet under the
    // centre, which changes by the facets' screen turn wherever the centre crosses a facet edge however the picture
    // lies (the windowed mean up, the far points and the whole picture's turn hold). S4c's path measured 9.64 / 9.64,
    // mean 5.49 / 7.62, whole picture 6.53 / 5.07, jump 0.166 hw on the faceted ball.
    vec![
        // centre 15.64 / 13.37 (old 10.82 / 10.82), mean 0.60 / 1.80 (old 12.98 / 15.45), -0.8 hw 3.55 / 8.60 (old 21.38 /
        // 13.91), +0.8 hw 4.64 / 8.20 (old 31.93 / 21.38), whole picture 1.59 / 6.55 (old 13.95 / 12.59), jump 0.055 (0.30).
        DragRow {
            name: "faceted uv_sphere(8, 6)",
            centre: [Rec, Rec],
            mean: [Limit(0.7), Limit(2.1)],
            left: [Limit(4.1), Nr],
            right: [Limit(5.4), Limit(9.5)],
            whole: [Limit(1.9), Limit(7.6)],
            jump: Limit(0.07),
        },
        // centre 7.59 / 6.06 (old 11.50 / 23.16), mean 0.45 / 1.22 (old 12.48 / 17.84), -0.8 hw 9.24 / 15.65 (old 13.19 /
        // 15.66), +0.8 hw 9.57 / 9.57 (old 22.58 / 29.39), whole picture 1.76 / 9.19 (old 13.30 / 11.88), jump 0.048 (0.20).
        DragRow {
            name: "faceted icosphere",
            centre: [Nr, Limit(7.0)],
            mean: [Limit(0.6), Limit(1.5)],
            left: [Nr, Nr],
            right: [Limit(11.1), Limit(11.1)],
            whole: [Limit(2.1), Nr],
            jump: Limit(0.06),
        },
        // centre 1.80 / 1.29 (old 8.56 / 7.68), mean 0.14 / 0.26 (old 9.36 / 6.24), -0.8 hw 1.54 / 1.11 (old 24.55 / 19.87),
        // +0.8 hw 1.68 / 1.35 (old 13.61 / 12.88), whole picture 0.10 / 0.17 (old 7.27 / 5.61), jump 0.006 (0.22).
        DragRow {
            name: "rough_field(24, 0.35, 7)",
            centre: [Limit(2.1), Limit(1.5)],
            mean: [Limit(0.2), Limit(0.3)],
            left: [Limit(1.8), Limit(1.3)],
            right: [Limit(2.0), Limit(1.6)],
            whole: [Limit(0.2), Limit(0.2)],
            jump: Limit(0.02),
        },
        // centre 3.00 / 2.58 (old 3.82 / 7.39), mean 0.09 / 0.35 (old 5.01 / 10.41), -0.8 hw 2.67 / 1.51 (old 4.82 / 9.19),
        // +0.8 hw 2.52 / 2.12 (old 2.61 / 8.48), whole picture 1.33 / 7.70 (old 2.97 / 3.23: the drift is the lock's, S4c's
        // path 7.82 alike: the picture's screen shape foreshortens towards the ball's rim; recorded), jump 0.038 (0.07).
        DragRow {
            name: "control uv_sphere(64, 32)",
            centre: [Nr, Limit(3.0)],
            mean: [Limit(0.2), Limit(0.5)],
            left: [Limit(3.1), Limit(1.8)],
            right: [Nr, Limit(2.5)],
            whole: [Limit(1.6), Rec],
            jump: Nr,
        },
        // The smooth surface is not used (the edge is steep against it): S4c's path. Centre 0.00 / 0.00, mean 0.38 / 0.20:
        // the 0.5 floor (the old path, 0.44 and 0.04 / 0.44, was steady already); whole picture 1.44 / 11.00 (old 1.44 /
        // 11.56), jump 0.19 (0.19).
        DragRow {
            name: "seam_cube(1.5) across an edge",
            centre: [Cap(0.5), Cap(0.5)],
            mean: [Cap(0.5), Cap(0.5)],
            left: [Nr, Nr],
            right: [Nr, Nr],
            whole: [Nr, Nr],
            jump: Nr,
        },
        // Geometric (the floor; S4c's path): centre 35.73 / 20.59 (old 91.18 / 49.11), mean 14.35 / 24.30 (old 74.89 /
        // 46.11); -0.8 hw 42.44 / 26.36 against old 10.89 / 10.89: recorded; whole picture 10.22 / 25.63 (old 70.00 /
        // 35.62), jump 0.55 (1.04).
        DragRow {
            name: "seam_cube(1.5) round a corner",
            centre: [Nr, Nr],
            mean: [Nr, Nr],
            left: [Rec, Rec],
            right: [Nr, Nr],
            whole: [Nr, Nr],
            jump: Nr,
        },
    ]
}

/// Checks the old path's and S4b's runs of one drag against its row; prints every number (mean x and the frame too).
fn check_runs(fails: &mut Vec<String>, row: &DragRow, old: &S4bRun, new: &S4bRun) {
    let name = row.name;
    for (what, o, n, c) in [("centre", old.centre, new.centre, row.centre), ("mean up", old.mean_up, new.mean_up, row.mean), ("-0.8 hw", old.left, new.left, row.left), ("+0.8 hw", old.right, new.right, row.right)] {
        if n.missing > 0 {
            fails.push(format!("{name} {what}: {} positions without a value", n.missing));
        }
        println!("{}", check_row(fails, &format!("{name} {what} step"), n.step_max, o.step_max, c[0]));
        println!("{}", check_row(fails, &format!("{name} {what} drift"), n.drift_max, o.drift_max, c[1]));
    }
    println!("{}", check_row(fails, &format!("{name} whole picture step"), new.affine.step_max, old.affine.step_max, row.whole[0]));
    println!("{}", check_row(fails, &format!("{name} whole picture drift"), new.affine.drift_max, old.affine.drift_max, row.whole[1]));
    println!("{}", check_row(fails, &format!("{name} jump / hw"), new.jump, old.jump, row.jump));
    println!("{name}: recorded: mean x S4b {} (old {}), frame S4b {} (old {}), relaxed {}, levelled {} (max {:.2} deg)", f2(new.mean_x), f2(old.mean_x), f2(new.frame), f2(old.frame), new.relaxed, new.levelled, new.level_max);
    if new.frame.step_max > 1e-3 || new.frame.drift_max > 1e-3 || new.frame.missing > 0 {
        fails.push(format!("{name}: the frame turned on the screen: {:?}", new.frame));
    }
}

/// `steady_drag_is_smooth_on_a_faceted_ball` (plan S4 as changed by S4b, build-S4b.md "Final limits"): the whole new
/// path (probe, lock, the lock's view stored with the stamp, the steady layout carried and levelled along it) over E0's
/// 48 drag positions on `faceted(uv_sphere(8, 6))`, the faceted icosphere, `rough_field(24, 0.35, 7)` and the smooth
/// control `uv_sphere(64, 32)`: the laid picture's windowed mean up (within 0.5 hw) and its centre on the screen, step
/// and drift, against the rows of `s4b_rows` (limits where the old path is at least 1.5 x them; else no regression
/// against the old path); the far points (-+0.8 hw) recorded with a no-regression check where S4b is within the old
/// path + 10 % today. They are geometric (build-S4b.md, the floor): a flat picture bends on the screen wherever it
/// crosses a facet edge, so no wrap keeps them steady. Smooth over facets (2026-12-03): the path lays the picture on the
/// smooth surface; the rows were re-derived (limits on the far points too), and two numbers were added: the whole
/// picture's turn on the screen (the rotation of the least-squares affine map of a 9 x 5 grid of picture points) and
/// the largest jump of a picture point between two positions; the centre angle on the coarse balls is recorded.
#[test]
fn steady_drag_is_smooth_on_a_faceted_ball() {
    let rows = s4b_rows();
    let cases: Vec<DragCase> = drag_cases().into_iter().filter(|c| !c.name.starts_with("seam_cube") && rows.iter().any(|r| r.name == c.name)).collect();
    assert_eq!(cases.len(), 4);
    let runs = par_rows(&cases, |case| (s4b_drag(case, S4bPath::Old, false), s4b_drag(case, S4bPath::S4b, false)));
    let mut fails = Vec::new();
    for (case, (old, new)) in cases.iter().zip(&runs) {
        check_runs(&mut fails, rows.iter().find(|r| r.name == case.name).expect("a row"), old, new);
    }
    assert!(fails.is_empty(), "S4b drag limits not met:\n{}", fails.join("\n"));
}

/// `steady_drag_across_a_cube_edge_and_corner` (plan S4 as changed by S4b, `seam_cube(1.5)`, E0's edge and corner
/// paths): across the edge the laid picture's centre and windowed mean up stay within 0.5 degree (the carry: the
/// centre is exact on every face) and WA5's exactness holds on every exact seed (edges within `ISO_TOL` of their 3D
/// lengths); round the corner every number is recorded with a no-regression check where S4b is within the old path +
/// 10 % today (geometric: the picture folds over three faces), and no position may lose a value (S4c2: the coverage
/// guard keeps the carried build where the shortest arc's build laid again cut off the picture's point at -0.8 hw; S4c
/// left that row out as open).
#[test]
fn steady_drag_across_a_cube_edge_and_corner() {
    let rows = s4b_rows();
    let mut fails = Vec::new();
    for case in drag_cases().into_iter().filter(|c| c.name.starts_with("seam_cube")) {
        let old = s4b_drag(&case, S4bPath::Old, false);
        let new = s4b_drag(&case, S4bPath::S4b, false);
        check_runs(&mut fails, rows.iter().find(|r| r.name == case.name).expect("a row"), &old, &new);
        let model = Model::new(case.raw.clone(), 256);
        let src = cells();
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        let (mut worst_ratio, mut exact) = (0.0f64, 0);
        for (ray, _) in &hits {
            let p = viewed(steady_frame_at(&model, &case.cam, &start, lock, ray, m).expect("a frame"), ray.dir);
            let w = model.param(&src, &p).expect("a parameterization");
            if !w.stats().relaxed {
                exact += 1;
                for (tris, corners) in testkit::layers(&w) {
                    for (&t, q) in tris.iter().zip(&corners) {
                        let pp = model.mesh.tri_positions(t);
                        for k in 0..3 {
                            let l3 = pp[k].distance(pp[(k + 1) % 3]) as f64;
                            let l2 = Vec2::from(q[k]).distance(Vec2::from(q[(k + 1) % 3])) as f64;
                            if q.iter().any(|c| c[0].abs() <= case.half.x && c[1].abs() <= case.half.y) {
                                worst_ratio = worst_ratio.max((l2 / l3 - 1.0).abs());
                            }
                        }
                    }
                }
            }
        }
        println!("{}: {exact} of {} exact seeds, worst edge ratio there {worst_ratio:.2e}", case.name, hits.len());
        if worst_ratio > crate::wrap_param::ISO_TOL {
            fails.push(format!("{}: an exact seed off by {worst_ratio:.2e}", case.name));
        }
    }
    assert!(fails.is_empty(), "S4b drag limits not met:\n{}", fails.join("\n"));
}

/// `steady_centre_on_a_coarse_vertex` (plan S4 as changed by S4b): the picture's centre on a vertex of the icosphere
/// and of the 8 x 6 ball (smooth and faceted), seen along the vertex, placed as the Stamp tool places a steady stamp
/// (the lock's view = the click ray): the rows left of the centre against right of it, recorded with the old path and
/// the floor (an exact unfolding with a perfect centre angle), with a no-regression check where S4b is within the old
/// path + 10 % today. Geometric: a vertex's angle defect is split between the two halves of the spine (the floor shows
/// it: 8.57 on the icosphere, 11.82 on the faceted 8 x 6 ball, whose probe frame tilts against the anchor facet).
#[test]
fn steady_centre_on_a_coarse_vertex() {
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    let mut fails = Vec::new();
    for (name, raw, check) in [
        ("icosphere (smooth)", samples::bumpy_sphere(1, 0, 0.0), Check::NoRegression),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0)), Check::NoRegression),
        ("uv_sphere(8, 6) (smooth)", samples::uv_sphere(8, 6, 1.0), Check::NoRegression),
        // S4b 11.82 / 11.64 against old 9.23 / 8.62: the floor's own 11.82 / 11.64.
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)), Check::Recorded),
    ] {
        let (oc, ou, _) = coarse_vertex_rows(raw.clone(), towards, None);
        let (c, u, l) = coarse_vertex_rows_s4b(raw.clone(), towards, true, true);
        let (fc, fu) = coarse_vertex_floor(raw, towards);
        println!("{name}: floor {fc:.2} / {fu:.2}, level_deg {l:.2}");
        println!("{}", check_row(&mut fails, &format!("{name} centre row"), c, oc, check));
        println!("{}", check_row(&mut fails, &format!("{name} half way up"), u, ou, check));
    }
    assert!(fails.is_empty(), "S4b coarse vertex rows:\n{}", fails.join("\n"));
}

/// The part of `steady_drag_is_smooth_on_a_faceted_ball` and `steady_drag_across_a_cube_edge_and_corner` that holds
/// (plan S4's "old path must fail" rows, e0.md section 5): on the faceted ball, the rough field and the Cube sample's
/// corner path the old path (`moved_to` + legacy layout) steps at least 2 L at the centre (4, 6, 4 degrees); on every
/// drag the new path's frame keeps its screen angle (the lock, within 1e-3 degree) and finds a frame at every position.
#[test]
fn steady_drag_keeps_its_frame_where_the_old_path_turns() {
    let mut cases: Vec<(DragCase, Option<f32>)> = s4_drag_cases().into_iter().map(|c| (c.0, c.2)).collect();
    cases.extend(drag_cases().into_iter().filter(|c| c.name.starts_with("seam_cube")).map(|c| {
        let corner = c.name.ends_with("corner");
        (c, corner.then_some(4.0f32))
    }));
    for (case, old_limit) in cases {
        let (old, ..) = old_drag(&case);
        let (new, _) = steady_drag(&case, true);
        println!("{}: old frame {}, centre {} | new frame {}, centre {}", case.name, f2(old.frame), f2(old.centre), f2(new.frame), f2(new.centre));
        if let Some(l) = old_limit {
            assert!(old.centre.step_max >= l, "{}: the old path steps only {} at the centre (limit {l})", case.name, old.centre.step_max);
        }
        assert!(new.frame.step_max <= 1e-3 && new.frame.drift_max <= 1e-3 && new.frame.missing == 0, "{}: the frame turned on the screen: {:?}", case.name, new.frame);
    }
}

/// `steady_levelling_is_continuous` (plan S4): 200 positions 1e-3 hw apart on the whole new path (probe, lock, steady
/// layout) on a line through a vertex of the faceted icosphere of level 3, across its facet edges: `level_deg` changes
/// by at most 0.2 degree from one position to the next. Run as it is (the mean angle there lies about the threshold
/// `LEVEL_MIN_DEG`: the ramp of build-S4.md deviation 2) and with every layout turned by hand by 5 degrees first (the
/// levelling then turns every position by about 5 degrees: continuity of the whole turn). The rough field's line, where
/// the layout under the levelling itself jumps, is recorded by `measure_s4_continuity` (build-S4.md).
#[test]
fn steady_levelling_is_continuous() {
    let src = cells();
    let raw = samples::faceted(&samples::bumpy_sphere(3, 0, 0.0));
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let cam = Cam::looking(-v.normalize(), Vec3::Y);
    let model = Model::new(raw, 256);
    let half = Vec2::new(0.4, 0.3);
    let rays = continuity_rays(&model, &cam, v, half.x);
    let (start, lock) = steady_start(&model, &cam, &rays[0].0, half, WrapOptions::default());
    for pre in [0.0f64, 5.0] {
        // Per position: level_deg, the mean angle the levelling measured, the mean angle measured again after its turn,
        // the laid picture's angle at the centre on the screen.
        let mut rows: Vec<(f32, f64, f64, Option<f32>)> = Vec::new();
        for (ray, _) in &rays {
            let p = steady_frame_at(&model, &cam, &start, lock, ray, half.y).expect("a frame");
            let (w, record) = turned_by_hand(&model, &src, &p, pre);
            let (w, (before, _, after)) = (w.expect("a parameterization"), record.expect("levelled"));
            rows.push((w.steady_info().level_deg, before.phi.to_degrees(), after.phi.to_degrees(), surface_angle(&model.mesh, &w, half.y, Vec2::ZERO, &cam)));
        }
        let levels: Vec<f32> = rows.iter().map(|r| r.0).collect();
        let worst = levels.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let raw_worst = rows.windows(2).map(|w| (w[1].1 - w[0].1).abs()).fold(0.0f64, f64::max);
        let turned = levels.iter().filter(|l| **l != 0.0).count();
        let centre = run_of(&rows.iter().map(|r| r.3).collect::<Vec<_>>());
        println!(
            "turned by hand {pre}: level_deg {}, largest change {worst:.4} degrees (the measured mean angle's {raw_worst:.4}), {turned} of 200 turned; centre angle {}",
            lv(&levels),
            f2(centre)
        );
        if pre == 0.0 {
            // The plan's limit, on the layouts as they are.
            assert!(worst <= 0.2, "level_deg changed by {worst} degrees in one step");
        } else {
            // Every position turned in full: the turn is the measured mean angle, so it changes exactly as that angle
            // does (the levelling adds no step of its own), and leaves the mean angle at 0 everywhere.
            assert_eq!(turned, 200, "every position is levelled");
            for r in &rows {
                assert!((r.0 as f64 - r.1).abs() <= 1e-4 && r.2.abs() < 0.01, "a position's turn {} for a mean angle {} leaves {}", r.0, r.1, r.2);
            }
        }
    }
}

/// 200 parallel view rays 1e-3 `hw` apart on a screen line through `through` (along the camera's right turned by 20
/// degrees), and their hits.
fn continuity_rays(model: &Model, cam: &Cam, through: Vec3, hw: f32) -> Vec<(Ray, Hit)> {
    let dir = (cam.right + cam.up * 0.37).normalize();
    let rays: Vec<(Ray, Hit)> = (0..200)
        .filter_map(|k| {
            let ray = cam.ray_through(through + dir * 1e-3 * hw * (k as f32 - 99.5), 10.0);
            cast(model, &ray).map(|h| (ray, h))
        })
        .collect();
    assert_eq!(rays.len(), 200);
    rays
}

/// S4 measurement: `level_deg` and the centre angle along 200 positions 1e-3 hw apart through a vertex of the rough
/// field (whole new path), and the same without levelling: where the layout under the levelling jumps (the anchor
/// triangle changes), the levelling's turn jumps with it.
#[test]
#[ignore = "S4 measurement"]
fn measure_s4_continuity() {
    let src = cells();
    let model = Model::new(rough_field(24, 0.35, 7), 256);
    let cam = Cam::looking(Vec3::NEG_Z, Vec3::Y);
    let half = Vec2::new(2.0, 1.5);
    let rays = continuity_rays(&model, &cam, Vec3::new(1.0, 1.0, 0.0), half.x);
    for level in [false, true] {
        let (run, levels) = steady_angle_run(&model, &src, &cam, &rays, half, level);
        println!("rough field through a vertex, levelled {level}: level_deg {}, centre angle {}, -0.8 hw {}, +0.8 hw {}", lv(&levels), f2(run.centre), f2(run.left), f2(run.right));
    }
}

/// S4 (plan: "reuse, serial = parallel: the S2 / S3 tests again, now with levelling"): on the levelling fixtures whose
/// build is turned (`level_deg` not 0), a parameterization reused for another size in its reach bucket bakes and
/// reports what a fresh one does (w1's pattern), and 1 and 8 threads give the same fingerprint and bakes (Preview and
/// Full).
#[test]
fn steady_reuse_and_threads_with_levelling() {
    // Smooth over facets: S4c's path (`off`) and the smooth surface's layouts (`px`).
    for mode in ["off", "px"] {
        with_surface(mode, false, || {
            use crate::document::Commit;
            use crate::history::testkit::doc_state;
            use crate::stamp::Placement;
            let src = cells();
            let no_time = |s: WrapStats| WrapStats { micros: 0, ..s };
            let pools: Vec<rayon::ThreadPool> = [1, 8].iter().map(|&n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
            let (mut levelled, mut reused_total) = (0, 0);
            // Turned layouts (the levelling fixtures' own placements are nearly level, under LEVEL_MIN_DEG): the positions of
            // E0's rough-field drag and of E0's ball line on the faceted icosphere of level 3 (probe and lock as a drag) whose
            // build is turned by at least 0.5 degree, the first four of each.
            let mut cases: Vec<(&str, RawMesh, Projector)> = Vec::new();
            let front = Cam::looking(Vec3::NEG_Z, Vec3::Y);
            for (what, raw, from, to, half) in [
                ("rough field drag", rough_field(24, 0.35, 7), Vec3::new(-6.0, -5.0, 0.0), Vec3::new(6.0, 5.0, 0.0), Vec2::new(2.0, 1.0)),
                ("faceted icosphere level 3 drag", samples::faceted(&samples::bumpy_sphere(3, 0, 0.0)), Vec3::new(-0.55, -0.45, 0.0), Vec3::new(0.55, 0.5, 0.0), Vec2::new(0.4, 0.3)),
            ] {
                let model = Model::new(raw.clone(), 256);
                let hits = drag_line(&|r| cast(&model, r), &front, from, to, 48);
                let (start, lock) = steady_start(&model, &front, &hits[0].0, half, WrapOptions::default());
                let mut found = 0;
                for (ray, _) in &hits {
                    let Some(p) = steady_frame_at(&model, &front, &start, lock, ray, half.y) else { continue };
                    if model.param(&src, &p).is_some_and(|w| if mode == "off" { w.steady_info().level_deg.abs() >= 0.5 } else { w.steady_info().smooth_surface }) && found < 4 {
                        cases.push((what, raw.clone(), p));
                        found += 1;
                    }
                }
            }
            for (what, raw, p) in cases {
                let model = Model::new(raw.clone(), 256);
                let w = model.param(&src, &p).expect("a parameterization");
                let info0 = w.steady_info();
                if (mode == "off" && info0.level_deg == 0.0) || (mode == "px" && !info0.smooth_surface) {
                    println!("{what}: not turned ({info0:?})");
                    continue;
                }
                levelled += 1;
                // Threads.
                let snap = |quality: BakeQuality| -> (u64, Vec<Vec<u8>>) {
                    let w = model.param(&src, &p).expect("a parameterization");
                    (steady_fingerprint(&w), model.bake(&w, &src, &p, quality).into_iter().map(|b| b.data).collect())
                };
                for quality in [BakeQuality::Preview, BakeQuality::Full] {
                    let a = snap(quality);
                    for pool in &pools {
                        assert!(pool.install(|| with_surface(mode, false, || snap(quality))) == a, "{what}, {quality:?}: depends on the thread count");
                    }
                }
                // Reuse within the bucket.
                let raw_doc = |q: Projector| crate::wrap_tests::doc_with_stamp(raw.clone(), 256, q);
                let mut reused = 0;
                for f in [0.97f32, 0.99, 1.02, 1.05, 1.1] {
                    let (mut doc, id) = raw_doc(p);
                    let (first, _) = doc.wrap_cache_probe(id);
                    let first = first.expect("a cached parameterization");
                    let scaled = Projector { half_size: p.half_size * f, ..p };
                    doc.set_stamp_placement(id, Placement::Projected(scaled), Commit::Final).unwrap();
                    let (now, _) = doc.wrap_cache_probe(id);
                    if !now.is_some_and(|w| std::sync::Arc::ptr_eq(&w, &first)) {
                        continue;
                    }
                    reused += 1;
                    let (stats, info) = (doc.stamp_wrap_stats(id).expect("stats"), doc.stamp_wrap_steady(id).expect("info"));
                    let bake = doc_state(&mut doc);
                    let (mut fresh, fid) = raw_doc(scaled);
                    assert_eq!(doc_state(&mut fresh).sets, bake.sets, "{what} x {f}: the reused and the fresh parameterization bake differently");
                    assert_eq!(no_time(stats), no_time(fresh.stamp_wrap_stats(fid).expect("stats")), "{what} x {f}: other stats");
                    assert_eq!(info, fresh.stamp_wrap_steady(fid).expect("info"), "{what} x {f}: other SteadyInfo");
                    assert_eq!((info.level_deg, info.smooth_surface), (info0.level_deg, mode == "px"), "{what} x {f} [{mode}]: another turn");
                }
                reused_total += reused;
                println!("{what}: level_deg {:.3}, {reused} sizes reused and equal to fresh builds, threads equal", info0.level_deg);
            }
            assert!(levelled >= 4 && reused_total >= 8, "[{mode}] {levelled} turned (or smooth surface) fixtures, {reused_total} reused sizes");
        });
    }
}

/// The fixtures of `steady_closed_spines_and_overlap_are_not_levelled` (WA16, WA18 1.5 / 2.5 turns, WA3, WA32's helix
/// with and without Overlap), shared with check:S4's `check_s4_closed_spines_with_the_view`.
fn closed_spine_cases() -> Vec<(&'static str, RawMesh, Projector)> {
    let cyl = samples::cylinder(SEG, 1.0, 2.0);
    let (pos, n, _) = cylinder_anchor(Some(20), 0.0);
    let band = |rounds: f64, overlap: bool| Projector { wrap: WrapOptions { jump_gaps: false, overlap }, ..wrapped(pos, n, Vec3::Y, Vec2::new((0.5 * rounds * perimeter()) as f32, 0.5)) };
    let mut g = 0.01f32;
    for _ in 0..8 {
        g = 0.005 * ((2.0 + g) * (2.0 + g) + 2.0).sqrt();
    }
    // WA32's sample helix: the cylinder sample (r 0.5, h 4), the picture's long axis 15 degrees off the way round.
    let (r, tilt) = (0.5f32, 15f32.to_radians());
    let a = std::f32::consts::TAU * 20.5 / SEG as f32;
    let hn = Vec3::new(a.cos(), 0.0, -a.sin());
    let hpos = hn * r * (std::f32::consts::PI / SEG as f32).cos();
    let hup = Vec3::Y * tilt.cos() + Vec3::Y.cross(hn) * tilt.sin();
    let perimeter_s = SEG as f64 * 2.0 * r as f64 * (std::f64::consts::PI / SEG as f64).sin();
    let helix = wrapped(hpos, hn, hup, Vec2::new((0.75 * perimeter_s / (tilt as f64).cos()) as f32, 0.9));
    vec![
        ("WA16 Jump across coplanar blocks", samples::two_blocks(g), Projector { wrap: WrapOptions { jump_gaps: true, overlap: false }, ..wrapped(Vec3::new(0.7, 1.0, 0.5), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.6, 0.2)) }),
        ("WA18 Overlap 1.5 turns", cyl.clone(), band(1.5, true)),
        ("WA18 Overlap 2.5 turns", cyl.clone(), band(2.5, true)),
        ("WA3 Ends meet", cyl, band(1.5, false)),
        ("WA32 sample helix", samples::cylinder(SEG, r, 4.0), helix),
        ("WA32 sample helix, Overlap", samples::cylinder(SEG, r, 4.0), Projector { wrap: WrapOptions { jump_gaps: false, overlap: true }, ..helix }),
    ]
}

/// `steady_closed_spines_and_overlap_are_not_levelled` (plan S4): WA16 (Jump small gaps across coplanar blocks), WA18
/// (Overlap, 1.5 and 2.5 turns), WA3 (Ends meet: a band longer than the way round) and WA32's helix round the cylinder
/// sample, with the flag on: no levelling ran (`level_deg` 0), and the layout is the flag-off one (relaxed the same way
/// where relaxed: `converged_legacy`; bit for bit the plain legacy layout where the seed is kept).
#[test]
fn steady_closed_spines_and_overlap_are_not_levelled() {
    let src = cells();
    // check:S4: the fixtures are shared with `check_s4_closed_spines_with_the_view`.
    for (what, raw, p) in closed_spine_cases() {
        let model = Model::new(raw, 256);
        let plain = model.param(&src, &p).expect("a parameterization");
        let converged = converged_legacy(&model, &src, &p).expect("a parameterization");
        let (st, record) = turned_by_hand(&model, &src, &steady(p), 7.0);
        let st = st.expect("a parameterization");
        let s = st.stats();
        println!("{what}: case {:?}, relaxed {}, turns {}, met_itself {}, passed {}, {:?}", st.steady_case(), s.relaxed, s.turns, s.met_itself, s.passed, st.steady_info());
        assert!(s.turns > 1 || s.met_itself || s.passed || s.jumps > 0, "{what}: the fixture is a closed spine, several turns or a jump");
        assert!(record.is_none(), "{what}: levelling ran");
        assert_eq!(st.steady_info().level_deg, 0.0, "{what}");
        assert_eq!(layout_print(&st), layout_print(&converged), "{what}: the steady layout differs from the flag off relaxed the same way");
        if !s.relaxed {
            assert_eq!(layout_print(&st), layout_print(&plain), "{what}: the kept seed differs from the flag off");
        }
    }
}

/// S4 measurement: the drag angles of E0's drag cases on the old path (`moved_to` + legacy layout) and on the whole new
/// path without and with levelling; the coarse vertex rows; `level_deg` per case. The far-point columns decide S5.
#[test]
#[ignore = "S4 measurement"]
fn measure_s4_drag() {
    println!("| fixture | path | frame step / drift | centre step / drift | -0.8 hw step / drift | +0.8 hw step / drift | level_deg | params ms |");
    println!("|---|---|---|---|---|---|---|---|");
    for case in drag_cases() {
        let (old, ..) = old_drag(&case);
        println!("| {} | old | {} | {} | {} | {} | - | {:.0} |", case.name, f2(old.frame), f2(old.centre), f2(old.left), f2(old.right), old.params_ms);
        for level in [false, true] {
            let (run, levels) = steady_drag(&case, level);
            println!(
                "| {} | new{} | {} | {} | {} | {} | {} | {:.0} |",
                case.name,
                if level { ", levelled" } else { ", not levelled" },
                f2(run.frame),
                f2(run.centre),
                f2(run.left),
                f2(run.right),
                lv(&levels),
                run.params_ms
            );
        }
    }
    println!();
    println!("| fixture | path | centre row | half way up | level_deg |");
    println!("|---|---|---|---|---|");
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    for (name, raw) in [
        ("icosphere (smooth)", samples::bumpy_sphere(1, 0, 0.0)),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))),
        ("uv_sphere(8, 6) (smooth)", samples::uv_sphere(8, 6, 1.0)),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0))),
        ("control uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0)),
    ] {
        let (c, u, _) = coarse_vertex_rows(raw.clone(), towards, None);
        println!("| {name} | old | {c:.2} | {u:.2} | - |");
        for level in [false, true] {
            let (c, u, _, l) = coarse_vertex_rows_steady(raw.clone(), towards, level);
            println!("| {name} | new{} | {c:.2} | {u:.2} | {l:.2} |", if level { ", levelled" } else { ", not levelled" });
        }
    }
}

/// S4 measurement: per drag case, how many positions are relaxed (levelling runs only there), the steady cases, and the
/// mean angle the levelling measured; the drag with the lock and the hit's own normal and the legacy layout (a
/// non-steady wrapped stamp's drag since S1) for comparison.
#[test]
#[ignore = "S4 measurement"]
fn measure_s4_drag_detail() {
    for case in drag_cases() {
        let model = Model::new(case.raw.clone(), 256);
        let src = cells();
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.abs().min(case.half.y.abs());
        let (mut relaxed, mut cases, mut measured, mut counted, mut largest) = (0, Vec::new(), 0, 0u32, 0.0f64);
        for (ray, _) in &hits {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let _ = level_knob::take();
            let w = model.param(&src, &p).expect("a parameterization");
            relaxed += usize::from(w.stats().relaxed);
            cases.push(format!("{:?}", w.steady_case().expect("steady")));
            if let Some((b, _, _)) = level_knob::take() {
                measured += 1;
                counted = counted.max(b.count);
                largest = largest.max(b.phi.abs().to_degrees());
            }
        }
        cases.sort();
        cases.dedup();
        let start_l = wrapped(hits[0].1.position, hits[0].1.normal, case.cam.up, case.half);
        let lock_l = lock_of(&start_l, hits[0].0.dir, &case.cam);
        let (hw, hh) = (case.half.x, case.half.y);
        let (mut c, mut l, mut r) = (Vec::new(), Vec::new(), Vec::new());
        for (ray, hit) in &hits {
            let Some(p) = locked(&start_l, hit.position, hit.normal, lock_l, ray.dir) else { continue };
            let w = model.param(&src, &p);
            let at = |x: f32| w.as_ref().and_then(|w| surface_angle(&model.mesh, w, hh, Vec2::new(x, 0.0), &case.cam));
            c.push(at(0.0));
            l.push(at(-0.8 * hw));
            r.push(at(0.8 * hw));
        }
        println!(
            "| {} | {relaxed} of {} | {cases:?} | {measured} | {counted} | {largest:.2} | {} | {} | {} |",
            case.name,
            hits.len(),
            f2(run_of(&c)),
            f2(run_of(&l)),
            f2(run_of(&r))
        );
    }
}

/// S4 measurement: levelling's cost: every placement of the perf list and the dome fixtures built with and without
/// levelling (best of three each, interleaved, test profile).
#[test]
#[ignore = "S4 measurement"]
fn measure_s4_times() {
    let src = cells();
    let (mut on, mut off, mut n, mut worst) = (0.0f64, 0.0f64, 0, (0.0f64, String::new()));
    let mut sets = perf_list();
    sets.extend(s3_dome_timing_cases());
    for (name, model, placements) in sets {
        for p in placements {
            let p = steady(p);
            let (mut a, mut b) = (f64::INFINITY, f64::INFINITY);
            for _ in 0..3 {
                let w = unlevelled(&model, &src, &p);
                a = a.min(w.map_or(0.0, |w| w.stats().micros as f64 / 1e3));
                let w = model.param(&src, &p);
                b = b.min(w.map_or(0.0, |w| w.stats().micros as f64 / 1e3));
            }
            on += b;
            off += a;
            n += 1;
            if b - a > worst.0 {
                worst = (b - a, name.clone());
            }
        }
    }
    println!("{n} placements: not levelled {off:.1} ms, levelled {on:.1} ms (ratio {:.4}), the largest difference {:.2} ms ({})", on / off, worst.0, worst.1);
}

// ======================================================================================================================
// S4b (main-session addition to the plan, build-S4b.md): the lock's view stored with a steady stamp
// (`Projector::lock_view`); the anchor frame carried along it and the levelling measured along it. The measurement
// (`measure_s4b_spike`) compares the old path, S4 (a steady stamp without a view), the carry alone, S4b and two variants
// on E0's drag rows with the centre, far-point and mean metrics, and the geometric floor of an exact unfolding; the
// drag tests above check S4b against the table of `s4b_rows`.
// ======================================================================================================================

use crate::wrap_param::base::s4b_knob::{self, S4b};

/// Runs `f` with the S4b measuring variant `k` set on this thread (reset afterwards).
pub(crate) fn with_s4b<R>(k: S4b, f: impl FnOnce() -> R) -> R {
    s4b_knob::set(k);
    let r = f();
    s4b_knob::set(S4b::default());
    r
}

/// Runs `f` with the seed rule `rule` (`seed_turn_knob::set_rule`; `SeedRule::E` is the production path) on this
/// thread (reset afterwards): S4c's measurements of S4b, option (b) and option (e) against each other; S4c2's of option
/// (e) without its coverage guard (`SeedRule::EUnguarded`).
pub(crate) fn with_rule<R>(rule: SeedRule, f: impl FnOnce() -> R) -> R {
    crate::wrap_param::seed_turn_knob::set_rule(rule);
    let r = f();
    crate::wrap_param::seed_turn_knob::set_rule(SeedRule::E);
    r
}

/// `p` with the lock's view `v` (as the Stamp tool's click or the Transform tool's drag stores it).
pub(crate) fn viewed(p: Projector, v: Vec3) -> Projector {
    Projector { lock_view: Some(v), ..p }
}

/// The circular mean of angles in degrees (equal weights); `None` without any.
fn circ_mean(angles: &[f32]) -> Option<f32> {
    if angles.is_empty() {
        return None;
    }
    let (s, c) = angles.iter().fold((0.0f64, 0.0f64), |(s, c), a| (s + f64::from(a.to_radians()).sin(), c + f64::from(a.to_radians()).cos()));
    Some(s.atan2(c).to_degrees() as f32)
}

/// The picture points of the mean metric: a grid of spacing `0.05 hw` within `0.5 hw` of the centre (equal picture
/// area each).
pub(crate) fn mean_points(half: Vec2) -> Vec<Vec2> {
    let hw = half.x.abs();
    let (r, h) = (0.5 * hw, 0.05 * hw);
    let mut out = Vec::new();
    for j in -10..=10 {
        for i in -10..=10 {
            let s = Vec2::new(i as f32 * h, j as f32 * h);
            if s.length() <= r * (1.0 + 1e-6) {
                out.push(s);
            }
        }
    }
    out
}

/// S4b's user-perceived metric: the circular mean (equal picture-area weights) of the laid picture's up and x
/// directions on the screen over `mean_points` (each direction from the surface point of the picture point to that of
/// the point moved by `0.05 hh` up, `0.05 hw` right), degrees clockwise from screen up.
pub(crate) fn mean_angles(mesh: &MeshData, w: &WrapParam, half: Vec2, cam: &Cam) -> (Option<f32>, Option<f32>) {
    let (hw, hh) = (half.x.abs(), half.y.abs());
    let (mut ups, mut xs) = (Vec::new(), Vec::new());
    for s in mean_points(half) {
        let Some(a) = w.surface_of(mesh, s) else { continue };
        if let Some(d) = w.surface_of(mesh, s + Vec2::new(0.0, 0.05 * hh)).and_then(|b| screen_dir(b.position - a.position, cam)) {
            ups.push(d);
        }
        if let Some(d) = w.surface_of(mesh, s + Vec2::new(0.05 * hw, 0.0)).and_then(|b| screen_dir(b.position - a.position, cam)) {
            xs.push(d);
        }
    }
    (circ_mean(&ups), circ_mean(&xs))
}

/// An exact unfolding of a triangle mesh (welded by position): straight walks on the surface, a carried pair of
/// directions turned about each crossed edge onto the next facet (S4b's geometric floor).
pub(crate) struct Unfold {
    pos: Vec<[DVec3; 3]>,
    nrm: Vec<DVec3>,
    nb: Vec<[Option<usize>; 3]>,
    tiny: f64,
}

impl Unfold {
    pub(crate) fn new(mesh: &MeshData) -> Unfold {
        let mut ids: std::collections::BTreeMap<[u32; 3], u32> = std::collections::BTreeMap::new();
        let mut pos = Vec::new();
        let mut nrm = Vec::new();
        let mut welded = Vec::new();
        for t in 0..mesh.tri_count() {
            let p = mesh.tri_positions(t);
            let mut w = [0u32; 3];
            for k in 0..3 {
                let n = ids.len() as u32;
                w[k] = *ids.entry(bits3(p[k])).or_insert(n);
            }
            let d = [p[0].as_dvec3(), p[1].as_dvec3(), p[2].as_dvec3()];
            nrm.push((d[1] - d[0]).cross(d[2] - d[0]).normalize_or_zero());
            pos.push(d);
            welded.push(w);
        }
        let mut edges: std::collections::BTreeMap<(u32, u32), Vec<usize>> = std::collections::BTreeMap::new();
        for (t, w) in welded.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (w[k], w[(k + 1) % 3]);
                edges.entry((a.min(b), a.max(b))).or_default().push(t);
            }
        }
        let nb = welded
            .iter()
            .enumerate()
            .map(|(t, w)| {
                let mut out = [None; 3];
                for k in 0..3 {
                    let (a, b) = (w[k], w[(k + 1) % 3]);
                    let list = &edges[&(a.min(b), a.max(b))];
                    if list.len() == 2 {
                        out[k] = list.iter().copied().find(|&o| o != t);
                    }
                }
                out
            })
            .collect();
        Unfold { pos, nrm, nb, tiny: 1e-9 * f64::from(mesh.diag()) }
    }

    /// The facet nearest `p` (closest point; ties: lower id) and its normal.
    pub(crate) fn locate(&self, p: DVec3) -> (usize, DVec3) {
        let mut best = (f64::INFINITY, 0usize);
        for (t, c) in self.pos.iter().enumerate() {
            let q = closest_point_on_triangle(p.as_vec3(), c[0].as_vec3(), c[1].as_vec3(), c[2].as_vec3()).as_dvec3();
            let d = q.distance(p);
            if d < best.0 {
                best = (d, t);
            }
        }
        (best.1, self.nrm[best.1])
    }

    /// Walks `len` from `p` on facet `t` along `d` (in the facet's plane), carrying `carry` across the edges it crosses
    /// (each turned about the edge onto the next facet). `None` at a mesh boundary.
    pub(crate) fn walk(&self, mut t: usize, mut p: DVec3, d: DVec3, carry: [DVec3; 2], len: f64) -> Option<(usize, DVec3, [DVec3; 2])> {
        let mut d = (d - self.nrm[t] * d.dot(self.nrm[t])).normalize_or_zero();
        let mut carry = carry;
        let mut left = len;
        for _ in 0..100_000 {
            let n = self.nrm[t];
            let c = self.pos[t];
            // The exit: of the edges the walk leaves through (moving outwards, `(d x e) . n > 0` for the triangle's
            // winding), the nearest along `d` (the point is inside, so each distance is >= 0 up to rounding; the edge
            // it came in through is one it enters through, never an exit).
            let mut exit: Option<(f64, usize)> = None;
            for k in 0..3 {
                let (a, b) = (c[k], c[(k + 1) % 3]);
                let e = b - a;
                let den = d.cross(e).dot(n);
                if den.is_nan() || den <= self.tiny * e.length() {
                    continue;
                }
                let s = ((a - p).cross(e).dot(n) / den).max(0.0);
                if exit.is_none_or(|(b, _)| s < b) {
                    exit = Some((s, k));
                }
            }
            let (s, k) = exit?;
            if s >= left {
                return Some((t, p + d * left, carry));
            }
            p += d * s;
            left -= s;
            let next = self.nb[t][k]?;
            let turn = glam::DQuat::from_rotation_arc(n, self.nrm[next]);
            d = turn * d;
            d = (d - self.nrm[next] * d.dot(self.nrm[next])).normalize_or_zero();
            carry = carry.map(|v| turn * v);
            t = next;
        }
        None
    }
}

/// The picture's frame carried onto a facet of normal `nf` along the view `v` (an independent copy of S4b's
/// `oblique_axes`, up first): `(right_a, up_a)`.
pub(crate) fn carried_axes(p: &Projector, nf: DVec3, v: DVec3) -> Option<(DVec3, DVec3)> {
    let (right, up, _) = p.axes();
    let (right, up) = (right.as_dvec3(), up.as_dvec3());
    let _ = right;
    let vn = v.dot(nf);
    if vn.abs() < 0.1 {
        return None;
    }
    let u = up - v * (up.dot(nf) / vn);
    let u = (u - nf * u.dot(nf)).try_normalize()?;
    Some((u.cross(nf), u))
}

/// S4b's geometric floor at one drag position: the frame `p` (the steady path's) carried onto the facet under its
/// origin along the view `v` (so the centre's angle on the screen is exactly the lock's), the picture unfolded exactly
/// over the facets from there (straight walks: along `-+right_a` to the far points `-+0.8 hw`; to every point of
/// `mean_points` for the means), the carried up and right seen on the screen. Returns (centre, -0.8 hw, +0.8 hw,
/// mean up, mean x), degrees clockwise from screen up.
pub(crate) fn floor_at(u: &Unfold, p: &Projector, cam: &Cam, v: Vec3) -> [Option<f32>; 5] {
    let o = p.origin.as_dvec3();
    let (t0, mut nf) = u.locate(o);
    let out = p.axes().2.as_dvec3();
    if nf.dot(out) < 0.0 {
        nf = -nf;
    }
    let Some((ra, ua)) = carried_axes(p, nf, v.as_dvec3()) else { return [None; 5] };
    let sd = |d: DVec3| screen_dir(d.as_vec3(), cam);
    let hw = f64::from(p.half_size.x.abs());
    let far = |sign: f64| u.walk(t0, o, ra * sign, [ua, ra], 0.8 * hw).and_then(|(_, _, c)| sd(c[0]));
    let (mut ups, mut xs) = (Vec::new(), Vec::new());
    for s in mean_points(p.half_size) {
        let len = f64::from(s.length());
        let carried = if len == 0.0 {
            Some([ua, ra])
        } else {
            let dir = (ra * f64::from(s.x) + ua * f64::from(s.y)) / len;
            u.walk(t0, o, dir, [ua, ra], len).map(|(_, _, c)| c)
        };
        if let Some(c) = carried {
            if let Some(a) = sd(c[0]) {
                ups.push(a);
            }
            if let Some(a) = sd(c[1]) {
                xs.push(a);
            }
        }
    }
    [sd(ua), far(-1.0), far(1.0), circ_mean(&ups), circ_mean(&xs)]
}

/// The paths the spike compares.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum S4bPath {
    /// `moved_to` and the legacy layout.
    Old,
    /// The steady path of S4 (probe, lock, steady layout, levelling about `out`): a steady stamp without a view.
    S4,
    /// The lock's view stored, the anchor frame carried along it, the levelling as S4 (variant `carry_only`).
    Carry,
    /// The production path: the lock's view stored and the levelling seen along it; since S4c the frame carried along
    /// the view, laid again by the shortest arc where that levelling clamps (option (e), `SteadyInfo::arc_seed`); since
    /// S4c2 that build kept only where it also covers the picture's footprint at least as much (the coverage guard).
    S4b,
    /// S4c's measurements: S4b's rule as built in c761b18 (the frame carried along the view on every facet;
    /// `SeedRule::S4b`).
    S4bRule,
    /// S4c2's measurements: option (e) as built in 224f055, without the coverage guard (`SeedRule::EUnguarded`).
    OptionE,
    /// Spike variant: S4b with a levelling window of 0.1 x the smaller reach (the angle near the centre).
    Centre,
    /// Spike variant: S4b with exact seeds levelled too.
    All,
}

/// One position of a spike drag: relaxed, `level_deg`, the centre angle, the mean up angle, the floor's mean up angle.
pub(crate) type S4bDetail = (bool, f32, Option<f32>, Option<f32>, Option<f32>);

/// One drag measured for the spike: the frame, the centre, the far points, the means (up, x), how many positions were
/// relaxed and turned, the turn's range; and the geometric floor on the S4b path's frames.
#[derive(Clone, Debug, Default)]
pub(crate) struct S4bRun {
    pub(crate) frame: AngleRun,
    pub(crate) centre: AngleRun,
    pub(crate) left: AngleRun,
    pub(crate) right: AngleRun,
    pub(crate) mean_up: AngleRun,
    pub(crate) mean_x: AngleRun,
    pub(crate) relaxed: usize,
    pub(crate) levelled: usize,
    pub(crate) level_max: f32,
    /// S4c: positions laid again by the shortest arc (`SteadyInfo::arc_seed`).
    pub(crate) arc: usize,
    pub(crate) floor: [AngleRun; 5],
    /// Per position: the frame's up on the screen (the lock's angle).
    pub(crate) frames: Vec<Option<f32>>,
    /// Per position: relaxed, `level_deg`, centre angle, mean up angle; the floor's mean up angle.
    pub(crate) detail: Vec<S4bDetail>,
    /// Smooth over facets: the whole picture's turn on the screen (the rotation of the affine map from picture points
    /// to their screen points over a 9 x 5 grid within 0.8 of the half extents), step / drift in degrees.
    pub(crate) affine: AngleRun,
    /// ... and the largest jump of a picture point between two positions beyond the grid's mean move, over `hw`.
    pub(crate) jump: f32,
}

/// The screen points (camera right / up) of a 9 x 5 grid of picture points within 0.8 of `half` (`None`: off the
/// surface).
pub(crate) fn picture_points(mesh: &MeshData, w: &WrapParam, half: Vec2, cam: &Cam) -> Vec<Option<Vec2>> {
    let mut out = Vec::new();
    for j in -2..=2 {
        for i in -4..=4 {
            let s = Vec2::new(i as f32 / 4.0 * 0.8 * half.x.abs(), j as f32 / 2.0 * 0.8 * half.y.abs());
            out.push(w.surface_of(mesh, s).map(|h| Vec2::new(h.position.dot(cam.right), h.position.dot(cam.up))));
        }
    }
    out
}

/// The rotation (degrees clockwise on the screen, as `screen_dir`) of the least-squares affine map from the grid's
/// picture points to `pts`.
pub(crate) fn affine_turn(pts: &[Option<Vec2>], half: Vec2) -> Option<f32> {
    let mut grid = Vec::new();
    for j in -2..=2 {
        for i in -4..=4 {
            grid.push(Vec2::new(i as f32 / 4.0 * 0.8 * half.x.abs(), j as f32 / 2.0 * 0.8 * half.y.abs()));
        }
    }
    let pairs: Vec<(Vec2, Vec2)> = grid.iter().zip(pts).filter_map(|(g, p)| p.map(|p| (*g, p))).collect();
    if pairs.len() < 6 {
        return None;
    }
    let n = pairs.len() as f32;
    let (gm, pm) = pairs.iter().fold((Vec2::ZERO, Vec2::ZERO), |(a, b), (g, p)| (a + *g / n, b + *p / n));
    // A = C_pg C_gg^-1 (2 x 2).
    let (mut sxx, mut sxy, mut syy) = (0.0f32, 0.0f32, 0.0f32);
    let (mut pxgx, mut pxgy, mut pygx, mut pygy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (g, p) in &pairs {
        let (g, p) = (*g - gm, *p - pm);
        sxx += g.x * g.x;
        sxy += g.x * g.y;
        syy += g.y * g.y;
        pxgx += p.x * g.x;
        pxgy += p.x * g.y;
        pygx += p.y * g.x;
        pygy += p.y * g.y;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-20 {
        return None;
    }
    let (i00, i01, i11) = (syy / det, -sxy / det, sxx / det);
    let a00 = pxgx * i00 + pxgy * i01;
    let a01 = pxgx * i01 + pxgy * i11;
    let a10 = pygx * i00 + pygy * i01;
    let a11 = pygx * i01 + pygy * i11;
    // The rotation of the polar decomposition; the picture's up (0, 1) maps to (a01, a11): clockwise from screen up.
    let theta = (a10 - a01).atan2(a00 + a11);
    Some(-theta.to_degrees())
}

/// A drag over `rays` on `path`: per position the frame (old: `moved_to` of the hit; else the probe and the lock, the
/// view `ray.dir` for S4b), a parameterization, the metrics; with `floor` also `floor_at` on the frames.
pub(crate) fn s4b_drag_run(model: &Model, cam: &Cam, rays: &[(Ray, Hit)], half: Vec2, path: S4bPath, floor: bool) -> S4bRun {
    // The S4b path keeps the caller's measuring variant (smooth anchor measurements; the default otherwise).
    let outer = s4b_knob::get();
    let src = cells();
    let (hw, hh) = (half.x.abs(), half.y.abs());
    let m = hw.min(hh);
    let (start, lock) = steady_start(model, cam, &rays[0].0, half, WrapOptions::default());
    let old_start = wrapped(rays[0].1.position, rays[0].1.normal, cam.up, half);
    let unfold = floor.then(|| Unfold::new(&model.mesh));
    let mut cols: [Vec<Option<f32>>; 6] = Default::default();
    let mut fl: [Vec<Option<f32>>; 5] = Default::default();
    let mut run = S4bRun::default();
    let mut aff: Vec<Option<f32>> = Vec::new();
    let mut last_pts: Option<Vec<Option<Vec2>>> = None;
    for (ray, hit) in rays {
        let p = match path {
            S4bPath::Old => Some(old_start.moved_to(hit.position, hit.normal)),
            _ => steady_frame_at(model, cam, &start, lock, ray, m),
        };
        let Some(p) = p else {
            for c in cols.iter_mut() {
                c.push(None);
            }
            continue;
        };
        let (q, knob) = match path {
            S4bPath::Old | S4bPath::S4 => (p, S4b::default()),
            S4bPath::Carry => (viewed(p, ray.dir), S4b { carry_only: true, ..S4b::default() }),
            S4bPath::S4b => (viewed(p, ray.dir), outer),
            S4bPath::S4bRule | S4bPath::OptionE => (viewed(p, ray.dir), S4b::default()),
            S4bPath::Centre => (viewed(p, ray.dir), S4b { window: 0.1, ..S4b::default() }),
            S4bPath::All => (viewed(p, ray.dir), S4b { exact: true, ..S4b::default() }),
        };
        let rule = match path {
            S4bPath::S4bRule => SeedRule::S4b,
            S4bPath::OptionE => SeedRule::EUnguarded,
            _ => SeedRule::E,
        };
        let w = with_s4b(knob, || with_rule(rule, || model.param(&src, &q)));
        cols[0].push(Some(screen_angle(&p, cam)));
        run.frames.push(Some(screen_angle(&p, cam)));
        let at = |x: f32| w.as_ref().and_then(|w| surface_angle(&model.mesh, w, hh, Vec2::new(x, 0.0), cam));
        cols[1].push(at(0.0));
        cols[2].push(at(-0.8 * hw));
        cols[3].push(at(0.8 * hw));
        let (mu, mx) = w.as_ref().map_or((None, None), |w| mean_angles(&model.mesh, w, half, cam));
        cols[4].push(mu);
        cols[5].push(mx);
        if let Some(w) = &w {
            run.relaxed += usize::from(w.stats().relaxed);
            run.arc += usize::from(w.steady_info().arc_seed);
            let l = w.steady_info().level_deg;
            if l != 0.0 {
                run.levelled += 1;
                run.level_max = run.level_max.max(l.abs());
            }
        }
        run.detail.push((w.as_ref().is_some_and(|w| w.stats().relaxed), w.as_ref().map_or(f32::NAN, |w| w.steady_info().level_deg), cols[1].last().copied().flatten(), mu, None));
        let pts = w.as_ref().map(|w| picture_points(&model.mesh, w, half, cam)).unwrap_or_default();
        aff.push(affine_turn(&pts, half));
        if let Some(prev) = &last_pts {
            let moves: Vec<Vec2> = prev.iter().zip(&pts).filter_map(|(a, b)| Some(b.as_ref()? - a.as_ref()?)).collect();
            if !moves.is_empty() {
                let mean = moves.iter().copied().sum::<Vec2>() / moves.len() as f32;
                let j = moves.iter().map(|m| (*m - mean).length()).fold(0.0f32, f32::max) / hw;
                run.jump = run.jump.max(j);
            }
        }
        last_pts = Some(pts);
        if let Some(u) = &unfold {
            let f = floor_at(u, &p, cam, ray.dir);
            if let Some(d) = run.detail.last_mut() {
                d.4 = f[3];
            }
            for (k, a) in f.into_iter().enumerate() {
                fl[k].push(a);
            }
        }
    }
    let r: Vec<AngleRun> = cols.iter().map(|c| run_of(c)).collect();
    (run.frame, run.centre, run.left, run.right, run.mean_up, run.mean_x) = (r[0], r[1], r[2], r[3], r[4], r[5]);
    run.affine = run_of(&aff);
    if floor {
        run.floor = [run_of(&fl[0]), run_of(&fl[1]), run_of(&fl[2]), run_of(&fl[3]), run_of(&fl[4])];
    }
    run
}

/// One of E0's drag cases on `path` (48 positions).
pub(crate) fn s4b_drag(case: &DragCase, path: S4bPath, floor: bool) -> S4bRun {
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    assert!(hits.len() == 48, "{}: {} of 48 rays hit", case.name, hits.len());
    s4b_drag_run(&model, &case.cam, &hits, case.half, path, floor)
}

/// `coarse_vertex_rows_steady` with the lock's view (the click ray's) when `carry`, levelled along it when `level` too
/// (`carry` without `level`: the carry alone, S4's levelling).
pub(crate) fn coarse_vertex_rows_s4b(raw: RawMesh, towards: Vec3, carry: bool, level: bool) -> (f32, f32, f32) {
    coarse_vertex_rows_rule(raw, towards, carry, level, SeedRule::E)
}

/// `coarse_vertex_rows_s4b` with the seed rule `rule` (`with_rule`; S4c's measurements).
pub(crate) fn coarse_vertex_rows_rule(raw: RawMesh, towards: Vec3, carry: bool, level: bool, rule: SeedRule) -> (f32, f32, f32) {
    let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let model = Model::new(raw, 64);
    let cam = Cam::looking(-v.normalize(), Vec3::Y);
    let half = Vec2::new(0.4, 0.2);
    let ray = cam.ray_through(v, 5.0);
    let (p, _) = steady_start(&model, &cam, &ray, half, WrapOptions::default());
    let src = cells();
    let p = if carry { viewed(p, ray.dir) } else { p };
    let k = S4b { carry_only: !level, ..S4b::default() };
    let w = with_s4b(k, || with_rule(rule, || model.param(&src, &p))).expect("a parameterization");
    let diff = |y: f32| -> f32 {
        match (row_dir(&model, &w, half.x, -0.5 * half.x, y, &cam), row_dir(&model, &w, half.x, 0.45 * half.x, y, &cam)) {
            (Some(l), Some(r)) => wrap_deg(r - l).abs(),
            _ => f32::NAN,
        }
    };
    (diff(0.0), diff(0.5 * half.y), w.steady_info().level_deg)
}

/// The coarse vertex rows of an exact unfolding with a perfect centre angle (the floor of row 4): the picture's frame
/// as the Stamp tool places a steady stamp on the vertex, carried onto the facet under the centre, unfolded to the
/// rows' points (straight walks from the centre); the rows' direction there (the carried right) on the screen.
pub(crate) fn coarse_vertex_floor(raw: RawMesh, towards: Vec3) -> (f32, f32) {
    let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let model = Model::new(raw, 64);
    let cam = Cam::looking(-v.normalize(), Vec3::Y);
    let half = Vec2::new(0.4, 0.2);
    let ray = cam.ray_through(v, 5.0);
    let (p, _) = steady_start(&model, &cam, &ray, half, WrapOptions::default());
    let u = Unfold::new(&model.mesh);
    let o = p.origin.as_dvec3();
    let (t0, mut nf) = u.locate(o);
    if nf.dot(p.axes().2.as_dvec3()) < 0.0 {
        nf = -nf;
    }
    let Some((ra, ua)) = carried_axes(&p, nf, ray.dir.as_dvec3()) else { return (f32::NAN, f32::NAN) };
    let row = |x: f64, y: f64| -> Option<f32> {
        let s = DVec2::new(x, y);
        let len = s.length();
        let c = if len == 0.0 { [ua, ra] } else { u.walk(t0, o, (ra * s.x + ua * s.y) / len, [ua, ra], len)?.2 };
        screen_dir(c[1].as_vec3(), &cam)
    };
    let (hw, hh) = (f64::from(half.x), f64::from(half.y));
    let diff = |y: f64| match (row(-0.5 * hw, y), row(0.45 * hw, y)) {
        (Some(l), Some(r)) => wrap_deg(r - l).abs(),
        _ => f32::NAN,
    };
    (diff(0.0), diff(0.5 * hh))
}

/// The S4b spike (test knobs only): E0's drag rows on the old path, S4 as committed, S4 with the frame carried only and
/// S4b, with the frame, centre, far-point (-+0.8 hw) and mean (up, x; within 0.5 hw) metrics, step / drift over the 48
/// positions; the geometric floor of an exact unfolding on S4b's frames; the coarse vertex rows.
#[test]
#[ignore = "S4b measurement"]
fn measure_s4b_spike() {
    println!("| fixture | path | frame | centre | -0.8 hw | +0.8 hw | mean up | mean x | relaxed | levelled (max deg) |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    let cases = drag_cases();
    let rows: Vec<Vec<String>> = par_rows(&cases, |case| {
        let mut lines = Vec::new();
        for path in [S4bPath::Old, S4bPath::S4, S4bPath::Carry, S4bPath::S4b, S4bPath::Centre, S4bPath::All] {
            let r = s4b_drag(case, path, path == S4bPath::S4b);
            lines.push(format!(
                "| {} | {:?} | {} | {} | {} | {} | {} | {} | {} | {} ({:.2}) |",
                case.name,
                path,
                f2(r.frame),
                f2(r.centre),
                f2(r.left),
                f2(r.right),
                f2(r.mean_up),
                f2(r.mean_x),
                r.relaxed,
                r.levelled,
                r.level_max
            ));
            if path == S4bPath::S4b {
                let f = &r.floor;
                lines.push(format!("| {} | floor (exact unfolding) | - | {} | {} | {} | {} | {} | - | - |", case.name, f2(f[0]), f2(f[1]), f2(f[2]), f2(f[3]), f2(f[4])));
                // D = centre angle - mean up angle per position: a rigid turn of a layout moves both by about the same
                // amount, so no levelling changes D; its largest step and its range bound max(centre, mean) from below
                // (by half of each).
                let d_s4b: Vec<Option<f32>> = r.detail.iter().map(|d| d.2.zip(d.3).map(|(c, m)| wrap_deg(c - m))).collect();
                // The floor's centre is the lock's angle, the frame's (centre column of S4b's exact seeds).
                let d_floor: Vec<Option<f32>> = r.detail.iter().zip(&r.frames).map(|(d, f)| f.zip(d.4).map(|(c, m)| wrap_deg(c - m))).collect();
                let (a, b) = (run_of(&d_s4b), run_of(&d_floor));
                let range = |v: &[Option<f32>]| {
                    let x: Vec<f32> = v.iter().flatten().copied().collect();
                    x.iter().copied().fold(f32::NEG_INFINITY, f32::max) - x.iter().copied().fold(f32::INFINITY, f32::min)
                };
                lines.push(format!(
                    "| {} | D = centre - mean up: S4b step {:.2}, range {:.2}; floor step {:.2}, range {:.2} | | | | | | | | |",
                    case.name,
                    a.step_max,
                    range(&d_s4b),
                    b.step_max,
                    range(&d_floor)
                ));
            }
        }
        lines
    });
    for r in rows {
        for l in r {
            println!("{l}");
        }
    }
    println!();
    println!("| fixture | old | S4 | S4b carry only | S4b | floor (exact unfolding) |");
    println!("|---|---|---|---|---|---|");
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    for (name, raw) in [
        ("icosphere (smooth)", samples::bumpy_sphere(1, 0, 0.0)),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))),
        ("uv_sphere(8, 6) (smooth)", samples::uv_sphere(8, 6, 1.0)),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0))),
        ("control uv_sphere(64, 32)", samples::uv_sphere(64, 32, 1.0)),
    ] {
        let (oc, ou, _) = coarse_vertex_rows(raw.clone(), towards, None);
        let (sc, su, _) = coarse_vertex_rows_s4b(raw.clone(), towards, false, false);
        let (cc, cu, _) = coarse_vertex_rows_s4b(raw.clone(), towards, true, false);
        let (bc, bu, bl) = coarse_vertex_rows_s4b(raw.clone(), towards, true, true);
        let (fc, fu) = coarse_vertex_floor(raw, towards);
        println!("| {name} | {oc:.2} / {ou:.2} | {sc:.2} / {su:.2} | {cc:.2} / {cu:.2} | {bc:.2} / {bu:.2} (level {bl:.2}) | {fc:.2} / {fu:.2} |");
    }
}

/// S4b spike detail: per position of the faceted 8 x 6 ball's and the faceted icosphere's drags, on S4b and S4b with
/// exact seeds levelled too: relaxed, `level_deg`, the centre angle and the mean up angle; the floor's mean up angle.
#[test]
#[ignore = "S4b measurement"]
fn measure_s4b_detail() {
    for case in drag_cases().into_iter().filter(|c| c.name.starts_with("faceted")) {
        let b = s4b_drag(&case, S4bPath::S4b, true);
        let a = s4b_drag(&case, S4bPath::Centre, false);
        let c = s4b_drag(&case, S4bPath::Carry, false);
        println!("{}: k | relaxed | carry centre | S4b level, centre, mean up | Centre variant level, centre, mean up | floor mean up", case.name);
        let o = |x: Option<f32>| x.map_or("-".to_owned(), |x| format!("{x:7.2}"));
        for k in 0..b.detail.len() {
            let (r, l, ce, mu, fm) = b.detail[k];
            let (_, al, ace, amu, _) = a.detail[k];
            println!("{k:2} | {} | {} | {l:6.2} {} {} | {al:6.2} {} {} | {}", if r { "R" } else { "e" }, o(c.detail[k].2), o(ce), o(mu), o(ace), o(amu), o(fm));
        }
    }
}

// ----- S4b: the lock's view (build-S4b.md) -----

/// `steady_carry_makes_the_centre_exact_on_exact_seeds` (S4b, the main session's test): on the whole new path with the
/// lock's view stored, at every drag position of the faceted 8 x 6 ball and of the cube-edge path whose layout is an
/// exact seed, the laid picture's up at the centre shows on the screen exactly as the lock keeps the frame's up (within
/// 0.01 degree): the frame carried onto the anchor facet along the view (S4 with C8's shortest arc: 15.6 / 2.1 degrees
/// of step).
#[test]
fn steady_carry_makes_the_centre_exact_on_exact_seeds() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        for case in drag_cases().into_iter().filter(|c| c.name == "faceted uv_sphere(8, 6)" || c.name == "seam_cube(1.5) across an edge") {
            let model = Model::new(case.raw.clone(), 256);
            let src = cells();
            let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
            let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
            let m = case.half.x.min(case.half.y);
            let (mut exact, mut worst, mut worst_s4) = (0, 0.0f32, 0.0f32);
            for (ray, _) in &hits {
                let p = steady_frame_at(&model, &case.cam, &start, lock, ray, m).expect("a frame");
                let w = model.param(&src, &viewed(p, ray.dir)).expect("a parameterization");
                if w.stats().relaxed {
                    continue;
                }
                exact += 1;
                let locked = screen_angle(&p, &case.cam);
                let centre = surface_angle(&model.mesh, &w, case.half.y, Vec2::ZERO, &case.cam).expect("the centre on the surface");
                worst = worst.max(wrap_deg(centre - locked).abs());
                let s4 = model.param(&src, &p).expect("a parameterization");
                if let Some(c) = surface_angle(&model.mesh, &s4, case.half.y, Vec2::ZERO, &case.cam) {
                    worst_s4 = worst_s4.max(wrap_deg(c - locked).abs());
                }
            }
            println!("{}: {exact} of 48 positions exact seeds; the centre at most {worst:.2e} degrees off the lock (without the view: {worst_s4:.2})", case.name);
            assert!(exact >= 20, "{}: only {exact} exact seeds", case.name);
            assert!(worst <= 0.01, "{}: the centre {worst} degrees off the lock on an exact seed", case.name);
        }
    });
}

/// `steady_lock_view_in_the_file` (S4b): the manifest key `wrap_view` is written for a steady stamp with a view and
/// only then (not without the flag, not without a view), reads back bit for bit, and a steady entry without it (S4's
/// files) loads without a view; a saved project needs reader 4 and gives the view back; a view that is not finite is
/// refused by the save like every other float.
#[test]
fn steady_lock_view_in_the_file() {
    use crate::project::PlacementEntry;
    use crate::stamp::{Placement, StampSource, SurfaceMode};
    let v = Vec3::new(0.3, -0.2, -0.93).normalize();
    let mut base = Projector::from_surface(Vec3::new(0.0, 0.0, 1.0), Vec3::Z, Vec3::Y, Vec2::splat(0.2), 0.2);
    base.mode = SurfaceMode::Wrap;
    let json = |p: Projector| serde_json::to_string(&PlacementEntry::from(&Placement::Projected(p))).unwrap();
    let back = |s: &str| serde_json::from_str::<PlacementEntry>(s).unwrap().to_placement();
    let steady = Projector { steady: true, lock_view: Some(v), ..base };
    let s = json(steady);
    assert!(s.contains("\"wrap_view\""), "written for a steady stamp with a view: {s}");
    let Placement::Projected(q) = back(&s) else { panic!("projected") };
    assert_eq!(q.lock_view.map(|x| x.to_array().map(f32::to_bits)), Some(v.to_array().map(f32::to_bits)), "bit for bit");
    assert_eq!(q, steady);
    let none = Projector { lock_view: None, ..steady };
    assert!(!json(none).contains("wrap_view"), "no view, no key");
    assert_eq!(back(&json(none)), Placement::Projected(none), "an S4 file's steady stamp: no view");
    let plain = Projector { steady: false, ..steady };
    let s = json(plain);
    assert!(!s.contains("wrap_view"), "without the flag the view is not written: {s}");
    assert_eq!(back(&s), Placement::Projected(Projector { lock_view: None, ..plain }));
    // A project: reader 4, the view back on load; a view that is not finite is refused.
    let mut doc = crate::document::Document::sample(crate::SampleKind::Sphere);
    let img = samples::sample_stamp_image(16);
    let png = crate::image_io::encode_png(img.width, img.height, &img.data, crate::image_io::PngLevel::Fast).unwrap();
    let blob = doc.add_image_blob("i.png", std::sync::Arc::from(png)).unwrap();
    let id = doc.add_stamp("I", StampSource::Image { blob }, Placement::Projected(steady), crate::ids::TextureSetId(0)).unwrap();
    let snap = doc.snapshot();
    assert_eq!(crate::project::required_reader(&snap), 4);
    let dir = crate::testutil::temp_dir("steady_lock_view_in_the_file");
    let path = dir.join("view.wtep");
    let options = crate::project::SaveOptions {
        png: crate::image_io::PngLevel::Fast,
        write_flattened: false,
        keep_backup: false,
        now_unix: 1_650_000_000,
        app_version: "steady".to_owned(),
    };
    crate::project::save(&snap, &path, &options, &crate::progress::NoProgress).unwrap();
    assert_eq!(crate::project::read_manifest(&path).unwrap().min_reader_version, 4);
    let loaded = crate::project::load(&path, &crate::progress::NoProgress).unwrap().document;
    assert_eq!(loaded.stamp(id).unwrap().placement, Placement::Projected(steady), "the view comes back");
    let mut bad = snap.clone();
    bad.stamps[0].placement = Placement::Projected(Projector { lock_view: Some(Vec3::new(f32::NAN, 0.0, -1.0)), ..steady });
    let refused = crate::project::save(&bad, &dir.join("bad.wtep"), &options, &crate::progress::NoProgress);
    assert!(matches!(refused, Err(crate::error::ProjectError::ManifestInvalid(_))), "a view that is not finite: {refused:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `steady_lock_view_is_part_of_the_reuse_key` (S4b): a steady parameterization serves only its own view (another
/// view or none is another layout); without the flag the view is ignored: one parameterization serves both, and the
/// legacy layout is bit for bit the one without a view.
#[test]
fn steady_lock_view_is_part_of_the_reuse_key() {
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 256);
    let src = cells();
    let cam = Cam::looking(Vec3::new(0.3, -0.2, -1.0), Vec3::Y);
    let hit = cast(&model, &cam.ray_through(Vec3::new(0.3, 0.3, 0.6), 5.0)).unwrap();
    let p = steady(wrapped(hit.position, hit.normal, Vec3::Y, Vec2::new(0.4, 0.2)));
    let (a, b) = (viewed(p, cam.forward), viewed(p, Vec3::new(0.0, 0.1, -1.0).normalize()));
    let (wa, wp) = (model.param(&src, &a).unwrap(), model.param(&src, &p).unwrap());
    assert!(wa.serves(&model.mesh, &a), "a view serves itself");
    assert!(!wa.serves(&model.mesh, &b) && !wa.serves(&model.mesh, &p), "made with a view, asked another or none");
    assert!(!wp.serves(&model.mesh, &a), "made without a view, asked with one");
    assert_ne!(steady_fingerprint(&wa), steady_fingerprint(&wp), "the view changes this relaxed steady layout");
    let (la, lp) = (Projector { steady: false, ..a }, Projector { steady: false, ..p });
    let (wla, wlp) = (model.param(&src, &la).unwrap(), model.param(&src, &lp).unwrap());
    assert!(wla.serves(&model.mesh, &lp) && wlp.serves(&model.mesh, &la), "without the flag the view is not in the key");
    assert_eq!(steady_fingerprint(&wla), steady_fingerprint(&wlp), "and the legacy layout ignores it");
}

/// `steady_lock_view_is_ignored_without_the_flag` (S4b; hard rules 1 and 3): a legacy wrapped stamp and a projected one
/// with a view set bake exactly as without it (the WA / w1 / w2 suites and the identity sweep's legacy run cover the
/// rest: nothing but a steady build reads the view).
#[test]
fn steady_lock_view_is_ignored_without_the_flag() {
    let model = Model::new(samples::faceted(&samples::uv_sphere(8, 6, 1.0)), 256);
    let src = cells();
    let cam = Cam::looking(Vec3::new(-0.2, -0.3, -1.0), Vec3::Y);
    let hit = cast(&model, &cam.ray_through(Vec3::new(0.2, 0.25, 0.9), 5.0)).unwrap();
    let legacy = wrapped(hit.position, hit.normal, Vec3::Y, Vec2::new(0.4, 0.2));
    let with = viewed(legacy, cam.forward);
    let (w0, w1) = (model.param(&src, &legacy).unwrap(), model.param(&src, &with).unwrap());
    assert_eq!(steady_fingerprint(&w0), steady_fingerprint(&w1), "a legacy wrapped stamp ignores the view");
    assert_eq!(model.bake(&w0, &src, &legacy, BakeQuality::Full), model.bake(&w1, &src, &with, BakeQuality::Full));
    let projected = Projector::from_surface(hit.position, hit.normal, Vec3::Y, Vec2::new(0.4, 0.2), 0.4);
    let projected_with = Projector { steady: true, ..viewed(projected, cam.forward) };
    for q in [BakeQuality::Preview, BakeQuality::Full] {
        let a = crate::stamp_bake::bake_projected(&model.mesh, &model.bvh, &model.maps, &src, [255; 4], &projected, q);
        let b = crate::stamp_bake::bake_projected(&model.mesh, &model.bvh, &model.maps, &src, [255; 4], &projected_with, q);
        assert!(a == b, "a projected stamp ignores the flag and the view ({q:?})");
    }
}

/// `steady_view_levelling_zeroes_the_mean_and_is_continuous` (S4b, the levelling seen along the lock's view; S4's rules
/// kept): on the relaxed fixtures of the levelling tests with a view 25 degrees off `out`, the layout turned by hand by
/// -+1, 5, 14 degrees is turned back until the picture's mean up on the screen of the view is under 0.01 degree (the
/// turn found by the Newton iteration; a turn past `LEVEL_MAX_DEG` is clamped to exactly it); and 200 positions
/// 1e-3 hw apart through a vertex of the faceted icosphere of level 3, each with its own ray as the view, change
/// `level_deg` by at most 0.2 degree per step (the window's fall-off over the fixed sample grid).
#[test]
fn steady_view_levelling_zeroes_the_mean_and_is_continuous() {
    let src = cells();
    let mut worst_after = 0.0f64;
    for (what, raw, p) in level_cases() {
        let model = Model::new(raw, 256);
        let (_, up, out) = p.axes();
        let v = (-out + up * 0.466).normalize();
        let p = viewed(p, v);
        for pre in [1.0f64, 5.0, 14.0, -1.0, -5.0, -14.0, 20.0, -20.0] {
            let (w, r) = turned_by_hand(&model, &src, &p, pre);
            let w = w.expect("a parameterization");
            let (before, theta, after) = r.unwrap_or_else(|| panic!("{what}, {pre}: not levelled ({:?})", w.stats()));
            assert_eq!(w.steady_info().level_deg, theta.to_degrees() as f32, "{what}, {pre}: level_deg");
            let clamped = (theta.abs() - LEVEL_MAX_DEG.to_radians()).abs() < 1e-12;
            println!("{what}, turned by hand {pre:+}: mean up {:.4} deg over {} samples, turned {:.4}, after {:.2e}{}", before.phi.to_degrees(), before.count, theta.to_degrees(), after.phi.to_degrees(), if clamped { " (clamped)" } else { "" });
            assert!(before.count >= 3, "{what}, {pre}: samples in the window");
            if clamped {
                assert_eq!(theta.signum(), before.phi.signum(), "{what}, {pre}: towards the mean angle");
            } else {
                assert!(after.phi.to_degrees().abs() < 0.01, "{what}, {pre}: {} degrees left after a turn of {}", after.phi.to_degrees(), theta.to_degrees());
                worst_after = worst_after.max(after.phi.abs().to_degrees());
            }
        }
    }
    println!("largest mean up left after a turn: {worst_after:.2e} degrees");
    let raw = samples::faceted(&samples::bumpy_sphere(3, 0, 0.0));
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    let vertex = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
    let cam = Cam::looking(-vertex.normalize(), Vec3::Y);
    let model = Model::new(raw, 256);
    let half = Vec2::new(0.4, 0.3);
    let rays = continuity_rays(&model, &cam, vertex, half.x);
    let (start, lock) = steady_start(&model, &cam, &rays[0].0, half, WrapOptions::default());
    let levels: Vec<f32> = rays
        .iter()
        .map(|(ray, _)| {
            let p = viewed(steady_frame_at(&model, &cam, &start, lock, ray, half.y).expect("a frame"), ray.dir);
            model.param(&src, &p).expect("a parameterization").steady_info().level_deg
        })
        .collect();
    let worst = levels.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    println!("200 positions through a vertex: level_deg {}, largest change {worst:.4} degrees", lv(&levels));
    assert!(worst <= 0.2, "level_deg changed by {worst} degrees in one step");
}

// ======================================================================================================================
// check:S4 (docs/notes/wraplock/check-S4.md): the checker's own tests of S4 (levelling) and S4b (the lock's view).
// ======================================================================================================================

/// check:S4 (plan S4's checker list: the sign of the turn derived independently on a hand-turned patch): the Sphere
/// sample's relaxed layout turned by hand by -+10 degrees, measured with this file's own metric (`mean_angles`: the
/// laid picture's up from `WrapParam::surface_of`, seen on an orthographic screen along the view, no levelling code):
/// with levelling switched off the hand turn shows as a turn of the picture on the screen the other way round (a
/// counter-clockwise layout turn turns the picture clockwise, by 7-13 degrees seen up to 30 degrees off `out`), and
/// with levelling on the picture's mean up shows as the lock keeps the frame's up (within 0.5 degree seen along the view:
/// this metric weighs the picture points equally, the levelling also by their facing of the view, 0.28 degree apart at
/// 30 degrees sideways; S4 measures about `out`, so it is seen along `out`; without a hand turn the layout's own mean
/// angle may lie in the dead band `LEVEL_MIN_DEG`); `level_deg` undoes the hand turn.
#[test]
fn check_s4_the_turn_levels_the_picture_on_the_screen() {
    let src = cells();
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 256);
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    let p0 = steady(wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.4, 0.3)));
    let (right, up, out) = p0.axes();
    let views = [
        ("S4 (no view)", None, 0.5f32),
        ("S4b, view along out", Some(-out), 0.5),
        ("S4b, view 25 degrees off up", Some((-out + up * 0.466).normalize()), 0.5),
        ("S4b, view 30 degrees off sideways", Some((-out - right * 0.577).normalize()), 0.5),
    ];
    // Smooth over facets: the smooth surface's layouts (`px`) are levelled by the same code, and S4c's path (`off`).
    for (mode, (what, view, tol)) in ["off", "px"].into_iter().flat_map(|m| views.into_iter().map(move |v| (m, v))) {
        let what = &format!("{what} [{mode}]");
        let p = Projector { lock_view: view, ..p0 };
        let cam = Cam::looking(view.unwrap_or(-out), up);
        let lock = screen_angle(&p, &cam);
        let shown = |w: &WrapParam| wrap_deg(mean_angles(&model.mesh, w, p.half_size, &cam).0.expect("a mean up") - lock);
        let mut off = Vec::new();
        for pre in [0.0f64, 10.0, -10.0] {
            let (w_off, _) = with_surface(if mode == "off" { "off" } else { "pxn" }, false, || {
                level_knob::set_off(true);
                turned_by_hand(&model, &src, &p, pre)
            });
            let (w_on, rec) = with_surface(mode, false, || turned_by_hand(&model, &src, &p, pre));
            let (w_off, w_on) = (w_off.expect("a build"), w_on.expect("a build"));
            assert!((w_on.stats().relaxed || w_on.steady_info().smooth_surface) && rec.is_some(), "{what}: the fixture must be relaxed (or laid by the smooth surface) and levelled");
            assert_eq!(w_on.steady_info().smooth_surface, mode == "px", "{what}");
            let (d_off, d_on, level) = (shown(&w_off), shown(&w_on), w_on.steady_info().level_deg);
            println!("{what}, turned by hand {pre:+}: shown {d_off:+.4} not levelled, {d_on:+.4} levelled (level_deg {level:+.4})");
            off.push(d_off);
            // Without a hand turn the layout's own mean angle may lie in the levelling's dead band (LEVEL_MIN_DEG).
            let tol = if pre == 0.0 { LEVEL_MIN_DEG as f32 + tol } else { tol };
            assert!(d_on.abs() <= tol, "{what}, {pre:+}: the levelled picture shows {d_on} degrees off the lock");
            if pre != 0.0 {
                assert!(f64::from(level) * pre < 0.0 && (f64::from(level) + pre).abs() < 2.0, "{what}, {pre:+}: level_deg {level} does not undo the hand turn");
            }
        }
        // Clockwise on the screen for a counter-clockwise layout turn (screen angles count clockwise).
        let (plus, minus) = (off[1] - off[0], off[2] - off[0]);
        assert!((7.0..=13.0).contains(&plus) && (-13.0..=-7.0).contains(&minus), "{what}: a hand turn of -+10 shows as {minus} / {plus}");
    }
}

/// check:S4 (plan S4's checker list: a picture 8 : 1, the clamp from `asin(0.5 across / along)`): an 8 : 1 strip on the
/// Sphere sample turned by hand by -+10 degrees is turned back by exactly the clamp of its bucketed reach (both
/// measures: S4 without a view, S4b with one), towards the mean angle.
#[test]
fn check_s4_a_long_picture_is_clamped() {
    let src = cells();
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 256);
    let ball_dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    let p0 = steady(wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.8, 0.1)));
    let (_, up, out) = p0.axes();
    for (what, view) in [("S4 (no view)", None), ("S4b (view 25 degrees off)", Some((-out + up * 0.466).normalize()))] {
        let p = Projector { lock_view: view, ..p0 };
        for pre in [10.0f64, -10.0] {
            let (w, rec) = turned_by_hand(&model, &src, &p, pre);
            let w = w.expect("a build");
            let (_, theta, _) = rec.unwrap_or_else(|| panic!("{what}: not levelled"));
            let reach = testkit::reach(&w);
            let lim = LEVEL_MAX_DEG.to_radians().min((0.5 * reach[1] / reach[0]).min(1.0).asin());
            println!("{what}, turned by hand {pre:+}: reach {reach:?}, clamp {:.4} deg, turned {:.4}", lim.to_degrees(), theta.to_degrees());
            assert!(lim.to_degrees() < 4.0, "{what}: the strip's clamp {}", lim.to_degrees());
            assert!((theta.abs() - lim).abs() < 1e-12 && theta * pre < 0.0, "{what}, {pre:+}: turned {} against the clamp {}", theta.to_degrees(), lim.to_degrees());
        }
    }
}

/// check:S4 (S4b: the carry along the view and the view levelling are deterministic and reuse-safe; the S4 test
/// `steady_reuse_and_threads_with_levelling` builds steady stamps without a view): drag positions of E0's rough field,
/// faceted icosphere and cube-edge drags with their rays as the lock's view (the first three turned by at least 0.5
/// degree and the first two exact seeds of each, where there are): 1 and 8 threads give the same parameterization and
/// bakes (Preview, Full); a size reused within its bucket bakes and reports as a fresh build, `level_deg` included.
#[test]
fn check_s4_reuse_and_threads_with_the_view() {
    // Smooth over facets: S4c's path (`off`) and the smooth surface's layouts (`px`).
    for mode in ["off", "px"] {
        with_surface(mode, false, || {
            use crate::document::Commit;
            use crate::history::testkit::doc_state;
            use crate::stamp::Placement;
            let src = cells();
            let no_time = |s: WrapStats| WrapStats { micros: 0, ..s };
            let pools: Vec<rayon::ThreadPool> = [1, 8].iter().map(|&n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
            let mut cases: Vec<(String, RawMesh, Projector)> = Vec::new();
            for case in drag_cases().into_iter().filter(|c| matches!(c.name, "rough_field(24, 0.35, 7)" | "faceted icosphere" | "seam_cube(1.5) across an edge")) {
                let model = Model::new(case.raw.clone(), 256);
                let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
                let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
                let m = case.half.x.min(case.half.y);
                let (mut turned, mut exact) = (0, 0);
                for (k, (ray, _)) in hits.iter().enumerate() {
                    let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
                    let p = viewed(p, ray.dir);
                    let Some(w) = model.param(&src, &p) else { continue };
                    if (if mode == "off" { w.stats().relaxed && w.steady_info().level_deg.abs() >= 0.5 } else { w.steady_info().smooth_surface }) && turned < 3 {
                        turned += 1;
                        cases.push((format!("{} position {k} (turned {:.2})", case.name, w.steady_info().level_deg), case.raw.clone(), p));
                    } else if !w.stats().relaxed && !w.steady_info().smooth_surface && exact < 2 {
                        exact += 1;
                        cases.push((format!("{} position {k} (exact seed)", case.name), case.raw.clone(), p));
                    }
                }
            }
            let (mut levelled, mut exact_seeds, mut reused_total) = (0, 0, 0);
            for (what, raw, p) in &cases {
                let model = Model::new(raw.clone(), 256);
                let w = model.param(&src, p).expect("a parameterization");
                let info0 = w.steady_info();
                levelled += usize::from(if mode == "off" { info0.level_deg != 0.0 } else { info0.smooth_surface });
                exact_seeds += usize::from(!w.stats().relaxed && !info0.smooth_surface);
                let snap = |quality: BakeQuality| -> (u64, Vec<Vec<u8>>) {
                    let w = model.param(&src, p).expect("a parameterization");
                    (steady_fingerprint(&w), model.bake(&w, &src, p, quality).into_iter().map(|b| b.data).collect())
                };
                for quality in [BakeQuality::Preview, BakeQuality::Full] {
                    let a = snap(quality);
                    for pool in &pools {
                        assert!(pool.install(|| with_surface(mode, false, || snap(quality))) == a, "{what}, {quality:?}: depends on the thread count");
                    }
                }
                let raw_doc = |q: Projector| crate::wrap_tests::doc_with_stamp(raw.clone(), 256, q);
                let mut reused = 0;
                for f in [0.97f32, 0.99, 1.02, 1.05, 1.1] {
                    let (mut doc, id) = raw_doc(*p);
                    let first = doc.wrap_cache_probe(id).0.expect("a cached parameterization");
                    let scaled = Projector { half_size: p.half_size * f, ..*p };
                    doc.set_stamp_placement(id, Placement::Projected(scaled), Commit::Final).unwrap();
                    if !doc.wrap_cache_probe(id).0.is_some_and(|w| std::sync::Arc::ptr_eq(&w, &first)) {
                        continue;
                    }
                    reused += 1;
                    let (stats, info) = (doc.stamp_wrap_stats(id).expect("stats"), doc.stamp_wrap_steady(id).expect("info"));
                    let bake = doc_state(&mut doc);
                    let (mut fresh, fid) = raw_doc(scaled);
                    assert_eq!(doc_state(&mut fresh).sets, bake.sets, "{what} x {f}: the reused and the fresh parameterization bake differently");
                    assert_eq!(no_time(stats), no_time(fresh.stamp_wrap_stats(fid).expect("stats")), "{what} x {f}: other stats");
                    assert_eq!(info, fresh.stamp_wrap_steady(fid).expect("info"), "{what} x {f}: other SteadyInfo");
                }
                reused_total += reused;
                println!("{what}: level_deg {:.3}, {reused} sizes reused and equal to fresh builds, threads equal", info0.level_deg);
            }
            assert!(levelled >= 6 && exact_seeds >= 2 && reused_total >= 12, "[{mode}] {levelled} turned (or smooth surface), {exact_seeds} exact seeds, {reused_total} reused sizes");
        });
    }
}

/// check:S4 (plan S4: "WA23's cut at the corner"; S3's `steady_cone_tip_and_cube_corner_keep_legacy_layout` places
/// steady stamps without a view): WA23's cone tip and Cube-sample corner as steady stamps with the lock's view along
/// `out` and 30 degrees off it (the carry turns the anchor frame): one cut from the tip / corner, no smear, the
/// coverage WA23 asks for.
#[test]
fn check_s4_wa23_with_the_view() {
    let cases: Vec<(&str, RawMesh, Projector)> = vec![
        ("cone tip", s3_cone_fan(48), wrapped(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec3::NEG_Z, Vec2::new(0.4, 0.4))),
        ("cube corner", samples::seam_cube(1.5), wrapped(Vec3::new(0.55, 0.55, 0.75), Vec3::Z, Vec3::Y, Vec2::new(0.45, 0.45))),
    ];
    for (what, raw, p) in cases {
        let (right, up, out) = p.axes();
        for (how, v) in [("along out", -out), ("30 degrees off up", (-out + up * 0.577).normalize()), ("30 degrees off sideways", (-out + right * 0.577).normalize())] {
            let p = viewed(steady(p), v);
            let (q, s, ink, doc, id) = crate::wrap_tests::r8_measure(raw.clone(), SIDE, p);
            let mut smear = (0usize, 0usize);
            for (set, layer) in doc.stamp_layers(id) {
                let st = doc.set(set).unwrap();
                let (a, b) = crate::wrap_tests::smear_counts(&doc.layer(layer).unwrap().to_dense(st.width, st.height));
                smear.0 += a;
                smear.1 += b;
            }
            let share = smear.1 as f64 / smear.0.max(1) as f64;
            println!("{what}, view {how}: {}, seams {:?}, smear {:.3} %, relaxed {}, level {:.2}", crate::wrap_tests::r8_line(what, &q, &s, ink), s.seams_by_rule, 100.0 * share, s.relaxed, doc.stamp_wrap_steady(id).map_or(f32::NAN, |i| i.level_deg));
            assert!(s.seams_by_rule[3] >= 1 || (!s.relaxed && s.cut_tris >= 1), "{what}, {how}: no cut from the tip: {s:?}");
            let reachable = if what == "cone tip" { 0.95 * 0.5 / 1.25f64.sqrt() } else { 0.70 };
            assert!(share <= 0.005 && s.covered as f64 >= reachable && s.cut_tris <= 8, "{what}, {how}: {s:?}");
        }
    }
}

/// check:S4 (S4b: the session and a reloaded file lay a stamp the same way): a manifest entry with `wrap_view` but
/// without `wrap_steady` (never written by WTE: a hand-edited or foreign file) loads without a view, as the same stamp
/// re-saved and reloaded would (before the fix it kept the view, and ticking Steady wrap then laid it along a view that
/// a save in between would have dropped).
#[test]
fn check_s4_a_view_without_the_flag_is_dropped_on_load() {
    use crate::project::PlacementEntry;
    use crate::stamp::Placement;
    let p = Projector { steady: true, lock_view: Some(Vec3::new(0.1, -0.2, -0.97).normalize()), ..wrapped(Vec3::Z, Vec3::Z, Vec3::Y, Vec2::splat(0.2)) };
    let s = serde_json::to_string(&PlacementEntry::from(&Placement::Projected(p))).unwrap();
    let foreign = s.replace("\"wrap_steady\":true,", "");
    assert!(foreign.contains("\"wrap_view\"") && !foreign.contains("wrap_steady"), "{foreign}");
    let Placement::Projected(q) = serde_json::from_str::<PlacementEntry>(&foreign).unwrap().to_placement() else { panic!("projected") };
    assert_eq!((q.steady, q.lock_view), (false, None), "a view without the flag is dropped");
    assert_eq!(PlacementEntry::from(&Placement::Projected(q)).to_placement(), Placement::Projected(q), "and stays so through a save");
}

/// The view a steady stamp of the perf lists gets in the check:S4 measurements: 25 degrees off `out` towards the up.
fn check_s4_view(p: &Projector) -> Vec3 {
    let (_, up, out) = p.axes();
    (-out + up * 0.466).normalize()
}

/// check:S4 measurement (S4b measured no time): over the perf list and S3's dome fixtures, best of three interleaved
/// runs each, the parameterization time of the legacy build, S4's steady build (no view), S4b's (a view 25 degrees off
/// `out`) and S4b's with levelling switched off (`level_knob`; in test builds the levelled build also measures the angle
/// before and after the turn, so the on - off difference is an upper bound of the view levelling's own cost). Serial:
/// `cargo test -p wte_core --lib measure_check_s4_times -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "check:S4 measurement"]
fn measure_check_s4_times() {
    let src = cells();
    let ring = ring_src();
    let mut lists: Vec<(String, Model, Vec<Projector>, bool)> = perf_list().into_iter().map(|e| (e.0, e.1, e.2, false)).collect();
    lists.extend(s3_dome_timing_cases().into_iter().map(|e| (e.0, e.1, e.2, true)));
    let (mut legacy, mut s4, mut s4b, mut s4b_off, mut n, mut levelled) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u32, 0u32);
    let mut worst_level = (0.0f64, String::new());
    let mut worst_ratio = (0.0f64, String::new());
    let ms = |w: Option<WrapParam>| w.map_or(0.0, |w| w.stats().micros as f64 / 1e3);
    for (name, model, ps, dome) in lists {
        let pic = if dome { &ring } else { &src };
        let (mut ml, mut m4, mut m4b) = (0.0f64, 0.0f64, 0.0f64);
        for p in ps {
            let lp = Projector { steady: false, ..p };
            let sp = steady(p);
            let vp = viewed(sp, check_s4_view(&sp));
            let mut best = [f64::INFINITY; 4];
            let mut turned = false;
            for _ in 0..3 {
                best[0] = best[0].min(ms(model.param(pic, &lp)));
                best[1] = best[1].min(ms(model.param(pic, &sp)));
                let w = model.param(pic, &vp);
                turned = w.as_ref().is_some_and(|w| w.steady_info().level_deg != 0.0);
                best[2] = best[2].min(ms(w));
                best[3] = best[3].min(ms(unlevelled(&model, pic, &vp)));
            }
            legacy += best[0];
            s4 += best[1];
            s4b += best[2];
            s4b_off += best[3];
            ml += best[0];
            m4 += best[1];
            m4b += best[2];
            n += 1;
            levelled += u32::from(turned);
            if best[2] - best[3] > worst_level.0 {
                worst_level = (best[2] - best[3], format!("{name} {:?} {:?}: {:.2} ms levelled, {:.2} not", p.half_size, p.wrap, best[2], best[3]));
            }
            let r = best[2] / (best[0] + 2.0);
            if r > worst_ratio.0 {
                worst_ratio = (r, format!("{name} {:?} {:?}: legacy {:.2} ms, S4 {:.2}, S4b {:.2}", p.half_size, p.wrap, best[0], best[1], best[2]));
            }
        }
        println!("{name}: legacy {ml:.1} ms, S4 {m4:.1} ms, S4b {m4b:.1} ms (S4b / S4 {:.3})", m4b / m4);
    }
    println!("{n} placements ({levelled} turned by the view levelling): legacy {legacy:.1} ms, S4 (no view) {s4:.1} ms, S4b (view) {s4b:.1} ms, S4b levelling off {s4b_off:.1} ms");
    println!("S4b / S4 {:.4}, S4b / legacy {:.4}; the view levelling's cost <= {:.1} ms in all ({:.2} %), the largest {:.2} ms ({})", s4b / s4, s4b / legacy, s4b - s4b_off, 100.0 * (s4b - s4b_off) / s4b_off, worst_level.0, worst_level.1);
    println!("largest S4b / (legacy + 2 ms): {:.3} ({})", worst_ratio.0, worst_ratio.1);
}

/// check:S4 measurement (the drag preview cadence, S3's `measure_s3_drag_cadence` with S4b's path): per drag position
/// of E0's drag rows and S3's cadence fixtures, the frame the steady drag makes there (probe and lock), its
/// parameterization and Preview bake (what one drag frame's Preview job does), best of three, as a legacy build, S4's
/// (no view) and S4b's (the position's ray as the view): median and max ms per fixture. Serial.
#[test]
#[ignore = "check:S4 measurement"]
fn measure_check_s4_cadence() {
    let src = cells();
    let ring = ring_src();
    println!("| fixture | legacy median / max ms | S4 median / max | S4b median / max | S4b / legacy (medians) | S4b / S4 |");
    println!("|---|---|---|---|---|---|");
    let mut rows: Vec<(String, RawMesh, Cam, Vec3, Vec3, Vec2, bool)> = drag_cases()
        .into_iter()
        .filter(|c| !c.name.starts_with("smooth"))
        .map(|c| (c.name.to_owned(), c.raw, c.cam, c.from, c.to, c.half, false))
        .collect();
    let top = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
    for (name, raw) in [("plain dome", samples::dome_antenna(Antenna::None)), ("welded dome", samples::dome_antenna(Antenna::Welded)), ("Sphere sample (top)", samples::uv_sphere(64, 32, 1.0))] {
        rows.push((name.to_owned(), raw, top, Vec3::new(-0.25, 2.0, -0.1), Vec3::new(0.25, 2.0, 0.1), Vec2::splat(0.35), true));
    }
    for (name, raw, cam, from, to, half, dome) in rows {
        let model = Model::new(raw, 1024);
        let pic = if dome { &ring } else { &src };
        let hits = drag_line(&|r| cast(&model, r), &cam, from, to, 24);
        let (start, lock) = steady_start(&model, &cam, &hits[0].0, half, WrapOptions::default());
        let m = half.x.min(half.y);
        let mut t: [Vec<f64>; 3] = Default::default();
        for (ray, _) in &hits {
            let Some(p) = steady_frame_at(&model, &cam, &start, lock, ray, m) else { continue };
            for (k, q) in [Projector { steady: false, ..p }, p, viewed(p, ray.dir)].into_iter().enumerate() {
                let mut best = f64::INFINITY;
                for _ in 0..3 {
                    let t0 = Instant::now();
                    let w = model.param(pic, &q).expect("a parameterization");
                    let _ = model.bake(&w, pic, &q, BakeQuality::Preview);
                    best = best.min(t0.elapsed().as_secs_f64() * 1e3);
                }
                t[k].push(best);
            }
        }
        let med = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() - 1])
        };
        let [mut a, mut b, mut c] = t;
        let ((lm, lx), (sm, sx), (vm, vx)) = (med(&mut a), med(&mut b), med(&mut c));
        println!("| {name} ({} positions) | {lm:.1} / {lx:.1} | {sm:.1} / {sx:.1} | {vm:.1} / {vx:.1} | {:.2} | {:.2} |", a.len(), vm / lm, vm / sm);
    }
}

/// check:S4 (S4b with the plan's closed-spine rows; S4's test builds steady stamps without a view): the fixtures of
/// `steady_closed_spines_and_overlap_are_not_levelled` as steady stamps with the lock's view 25 degrees off `out`
/// (above) and 30 degrees off sideways: never levelled, and the carried anchor frame keeps the spine's kind (the same
/// turns, closure, jumps and seam rules as without a view) and its coverage (within 0.02).
#[test]
fn check_s4_closed_spines_with_the_view() {
    let src = cells();
    for (what, raw, p) in closed_spine_cases() {
        let model = Model::new(raw, 256);
        let p = steady(p);
        let (right, up, out) = p.axes();
        let none = model.param(&src, &p).expect("a parameterization");
        let n = none.stats();
        for (how, v) in [("25 degrees off up", (-out + up * 0.466).normalize()), ("30 degrees off sideways", (-out + right * 0.577).normalize())] {
            let (w, record) = turned_by_hand(&model, &src, &viewed(p, v), 7.0);
            let w = w.expect("a parameterization");
            let s = w.stats();
            println!("{what}, view {how}: turns {} / {}, met_itself {} / {}, passed {} / {}, jumps {} / {}, covered {:.4} / {:.4}, seams {:?} / {:?}", s.turns, n.turns, s.met_itself, n.met_itself, s.passed, n.passed, s.jumps, n.jumps, s.covered, n.covered, s.seams_by_rule, n.seams_by_rule);
            assert!(record.is_none() && w.steady_info().level_deg == 0.0, "{what}, {how}: levelling ran");
            assert_eq!((s.turns, s.met_itself, s.passed, s.jumps > 0), (n.turns, n.met_itself, n.passed, n.jumps > 0), "{what}, {how}: another spine");
            assert!((s.covered - n.covered).abs() <= 0.02, "{what}, {how}: covered {} against {} without a view", s.covered, n.covered);
        }
    }
}

/// check:S4 measurement (a consequence of S4b's view-dependent layout): a steady stamp placed under one camera (its
/// lock's view the click ray) and then dragged under a camera turned by 30 degrees: the drag's first frame at the same
/// point stores the new view, so the layout is carried and levelled along it. Per position of E0's ball lines the jump
/// of the laid picture's centre and mean up on the new camera's screen between the placed stamp and that first frame,
/// for S4b and for S4 (no view: the frame alone changes).
#[test]
#[ignore = "check:S4 measurement"]
fn measure_check_s4_view_change() {
    let src = cells();
    let cam_b = Cam::looking(glam::Quat::from_rotation_y(30f32.to_radians()) * glam::Quat::from_rotation_x(-15f32.to_radians()) * Vec3::NEG_Z, Vec3::Y);
    for case in drag_cases().into_iter().filter(|c| !c.name.starts_with("seam_cube")) {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let m = case.half.x.min(case.half.y);
        let (mut worst_c, mut worst_m, mut worst_c4, mut worst_m4) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for k in (0..hits.len()).step_by(4) {
            let (start, _) = steady_start(&model, &case.cam, &hits[k].0, case.half, WrapOptions::default());
            let ray_b = cam_b.ray_through(start.origin, 10.0);
            if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
                continue;
            }
            let lock_b = lock_of(&start, ray_b.dir, &cam_b);
            let Some(moved) = steady_frame_at(&model, &cam_b, &start, lock_b, &ray_b, m) else { continue };
            let angles = |p: &Projector| {
                let w = model.param(&src, p)?;
                Some((surface_angle(&model.mesh, &w, case.half.y, Vec2::ZERO, &cam_b)?, mean_angles(&model.mesh, &w, case.half, &cam_b).0?))
            };
            let pairs = [(viewed(start, hits[k].0.dir), viewed(moved, ray_b.dir)), (start, moved)];
            for (i, (a, b)) in pairs.iter().enumerate() {
                let (Some((ca, ma)), Some((cb, mb))) = (angles(a), angles(b)) else { continue };
                let (dc, dm) = (wrap_deg(cb - ca).abs(), wrap_deg(mb - ma).abs());
                if i == 0 {
                    worst_c = worst_c.max(dc);
                    worst_m = worst_m.max(dm);
                } else {
                    worst_c4 = worst_c4.max(dc);
                    worst_m4 = worst_m4.max(dm);
                }
            }
        }
        println!("{}: the first drag frame under a camera turned 30 degrees turns the picture on its screen by at most: S4b centre {worst_c:.2}, mean up {worst_m:.2}; S4 (no view) centre {worst_c4:.2}, mean up {worst_m4:.2}", case.name);
    }
}

/// check:S4 (S4b: "exact seeds are never turned"; S4's test builds steady stamps without a view, and on E0's drag rows
/// levelling exact seeds too changes no digit, build-S4b.md): the fixtures of `steady_exact_seeds_are_never_levelled`
/// as steady stamps with the lock's view along `out`, 25 degrees off it above and 30 degrees off sideways, turned by hand
/// first: the seed is kept, no levelling ran, `level_deg` 0.
#[test]
fn check_s4_exact_seeds_with_the_view_are_never_levelled() {
    let src = cells();
    for (what, raw, p) in exact_seed_cases() {
        let model = Model::new(raw, 256);
        let (right, up, out) = p.axes();
        for jump in [p.wrap.jump_gaps, true] {
            let p = steady(Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..p });
            for v in [-out, (-out + up * 0.466).normalize(), (-out + right * 0.577).normalize()] {
                let (st, record) = turned_by_hand(&model, &src, &viewed(p, v), 7.0);
                let st = st.expect("a parameterization");
                assert!(!st.stats().relaxed, "{what}, Jump {jump}, view {v}: an exact seed");
                assert!(record.is_none() && st.steady_info().level_deg == 0.0, "{what}, Jump {jump}, view {v}: levelling ran on an exact seed");
            }
        }
    }
}

/// check:S4 measurement (D8: a cone tip keeps today's layout "kept level on average"): a drag over WA23's cone tip (the
/// 48-segment fan, height 1, radius 0.5) seen along the axis and 30 degrees off it, on the old path, S4 (no view) and
/// S4b: the laid picture's centre and mean up on the screen (step / drift), the positions levelled and the largest turn,
/// and `level_deg` per position for S4b.
#[test]
#[ignore = "check:S4 measurement"]
fn measure_check_s4_cone_tip_drag() {
    let raw = s3_cone_fan(48);
    let model = Model::new(raw, 256);
    for (how, tilt) in [("along the axis", 0.0f32), ("30 degrees off the axis", 30.0)] {
        let cam = Cam::looking(glam::Quat::from_rotation_x(tilt.to_radians()) * Vec3::NEG_Y, Vec3::NEG_Z);
        // A line on the screen through the tip (along the axis) or just under it (30 degrees off: rays beside the tip
        // at its height miss the cone).
        let c = Vec3::Y - cam.up * if tilt == 0.0 { 0.0 } else { 0.15 };
        let hits = drag_line(&|r| cast(&model, r), &cam, c - cam.right * 0.3 + cam.up * 0.02, c + cam.right * 0.3 - cam.up * 0.02, 48);
        if hits.len() < 24 {
            println!("cone tip, {how}: only {} rays hit", hits.len());
            continue;
        }
        for half in [Vec2::new(0.4, 0.4), Vec2::new(0.4, 0.2)] {
            // S4c: `S4bRule` is S4b as built (c761b18), `OptionE` S4c as built (option (e) without the coverage guard),
            // `S4b` the production path (S4c2 since 2026-12-02).
            for path in [S4bPath::Old, S4bPath::S4, S4bPath::S4bRule, S4bPath::OptionE, S4bPath::S4b] {
                let r = s4b_drag_run(&model, &cam, &hits, half, path, false);
                println!("cone tip, {how}, half {half:?}, {path:?} ({} positions): centre {}, mean up {}, relaxed {}, levelled {} (max {:.2})", hits.len(), f2(r.centre), f2(r.mean_up), r.relaxed, r.levelled, r.level_max);
                if matches!(path, S4bPath::S4b | S4bPath::S4bRule | S4bPath::OptionE) {
                    let levels: Vec<f32> = r.detail.iter().map(|d| d.1).collect();
                    println!("  level_deg {}", lv(&levels));
                }
            }
        }
    }
}

/// check:S4 measurement (detail of `measure_check_s4_view_change`): the camera turned by 10, 20, 30 and 45 degrees
/// between the placement and the drag. Per E0 drag case (every fourth position): the turn of the laid picture's centre
/// and mean up on the new camera's screen when only the stored view changes (the frame kept: S4b's own part of the
/// drag's first frame), and when the drag's first frame is made under the new camera (probe and lock: S4b with the new
/// view, S4 without a view). The old path (`moved_to` of the hit at the same point) keeps its frame and layout: 0.
#[test]
#[ignore = "check:S4 measurement"]
fn measure_check_s4_view_change_detail() {
    let src = cells();
    println!("| fixture | camera turn | S4b view only: centre / mean up | S4b first frame | S4 first frame |");
    println!("|---|---|---|---|---|");
    for case in drag_cases().into_iter().filter(|c| !c.name.starts_with("seam_cube") && !c.name.starts_with("smooth")) {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let m = case.half.x.min(case.half.y);
        for turn in [10.0f32, 20.0, 30.0, 45.0] {
            let q = glam::Quat::from_rotation_y(turn.to_radians()) * glam::Quat::from_rotation_x(-0.5 * turn.to_radians());
            let cam_b = Cam::looking(q * case.cam.forward, Vec3::Y);
            let mut worst = [[0.0f32; 2]; 3];
            for k in (0..hits.len()).step_by(4) {
                let (start, _) = steady_start(&model, &case.cam, &hits[k].0, case.half, WrapOptions::default());
                let ray_b = cam_b.ray_through(start.origin, 10.0);
                if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
                    continue;
                }
                let lock_b = lock_of(&start, ray_b.dir, &cam_b);
                let Some(moved) = steady_frame_at(&model, &cam_b, &start, lock_b, &ray_b, m) else { continue };
                let angles = |p: &Projector| {
                    let w = model.param(&src, p)?;
                    Some((surface_angle(&model.mesh, &w, case.half.y, Vec2::ZERO, &cam_b)?, mean_angles(&model.mesh, &w, case.half, &cam_b).0?))
                };
                let placed = viewed(start, hits[k].0.dir);
                let pairs = [(placed, viewed(start, ray_b.dir)), (placed, viewed(moved, ray_b.dir)), (start, moved)];
                for (i, (a, b)) in pairs.iter().enumerate() {
                    if let (Some((ca, ma)), Some((cb, mb))) = (angles(a), angles(b)) {
                        worst[i][0] = worst[i][0].max(wrap_deg(cb - ca).abs());
                        worst[i][1] = worst[i][1].max(wrap_deg(mb - ma).abs());
                    }
                }
            }
            println!("| {} | {turn} | {:.2} / {:.2} | {:.2} / {:.2} | {:.2} / {:.2} |", case.name, worst[0][0], worst[0][1], worst[1][0], worst[1][1], worst[2][0], worst[2][1]);
        }
    }
}

// ----- Fixer of S4 (check-S4 finding 1): the re-based lock -----

/// Fixer of S4: a drag's lock as `TransformTool::start` takes it for a steady stamp `placed` (the app's `lock_of`): the
/// laid picture's look along the press ray `v0` when its layout `w` is at hand (`WrapParam::steady_look`; within the
/// app's `LOOK_SNAP`, 1e-5, of the frame's own up the frame's up), else the frame's up (`lock_of`, plan 3.1).
pub(crate) fn rebased_lock(placed: &Projector, w: Option<&WrapParam>, v0: Vec3, cam: &Cam) -> (Vec3, bool) {
    let (s1, from_right) = lock_of(placed, v0, cam);
    let Some(a) = w.filter(|_| placed.steady).and_then(|w| w.steady_look(v0)) else { return (s1, from_right) };
    let f = cam.forward;
    let w0 = a - v0 * (a.dot(f) / v0.dot(f));
    let t = Vec2::new(w0.dot(cam.right), w0.dot(cam.up));
    if t.length().is_nan() || t.length() < 1e-4 {
        return (s1, from_right);
    }
    let t = t.normalize();
    let s = Vec2::new(s1.dot(cam.right), s1.dot(cam.up));
    if !from_right && s.dot(t) > 0.0 && s.perp_dot(t).abs() <= 1e-5 {
        return (s1, from_right);
    }
    (cam.right * t.x + cam.up * t.y, false)
}

/// Fixer of S4: the laid picture's look on `cam`'s screen: its up at the centre (`surface_angle`) and its mean up
/// (`mean_angles`), degrees clockwise from screen up.
fn look_on(model: &Model, w: &WrapParam, half: Vec2, cam: &Cam) -> Option<(f32, f32)> {
    Some((surface_angle(&model.mesh, w, half.y.abs(), Vec2::ZERO, cam)?, mean_angles(&model.mesh, w, half, cam).0?))
}

/// Fixer of S4: the camera of E0's drag case `cam` orbited by `turn` degrees (about y, and half of it about x), as the
/// check's `measure_check_s4_view_change_detail` turns it.
fn orbited(cam: &Cam, turn: f32) -> Cam {
    let q = glam::Quat::from_rotation_y(turn.to_radians()) * glam::Quat::from_rotation_x(-0.5 * turn.to_radians());
    Cam::looking(q * cam.forward, Vec3::Y)
}

/// Fixer of S4: per E0 drag fixture and camera orbit, the turn of the laid picture (centre, mean up; degrees on the new
/// camera's screen, max over every fourth drag position) at the first frame of a drag pressed at the same point under
/// the orbited camera: with the frame's up as the lock (S4b as checked: `[0]`) and with the re-based lock (`[1]`); the
/// presses measured and how many of them the re-base changed. The picture's half size `half`.
fn first_frame_turns(case: &DragCase, half: Vec2, turn: f32) -> ([[f32; 2]; 2], usize, usize) {
    first_frame_turns_detail(case, half, turn, false)
}

/// `first_frame_turns`, with `detail` the per-press line of S4c's measurement (`measure_s4c_first_frames`): the laid
/// build's and the re-based first frame's `level_deg`, clamp and `arc_seed`, and the picture's turn.
fn first_frame_turns_detail(case: &DragCase, half: Vec2, turn: f32, detail: bool) -> ([[f32; 2]; 2], usize, usize) {
    let src = cells();
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let m = half.x.min(half.y);
    let cam_b = orbited(&case.cam, turn);
    let mut worst = [[0.0f32; 2]; 2];
    let (mut n, mut rebased) = (0, 0);
    for k in (0..hits.len()).step_by(4) {
        let (start, _) = steady_start(&model, &case.cam, &hits[k].0, half, WrapOptions::default());
        let placed = viewed(start, hits[k].0.dir);
        let Some(w0) = model.param(&src, &placed) else { continue };
        let ray_b = cam_b.ray_through(start.origin, 10.0);
        if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
            continue;
        }
        let Some(before) = look_on(&model, &w0, half, &cam_b) else { continue };
        let old = lock_of(&placed, ray_b.dir, &cam_b);
        let new = rebased_lock(&placed, Some(&w0), ray_b.dir, &cam_b);
        rebased += usize::from(new != old);
        n += 1;
        for (i, lock) in [old, new].into_iter().enumerate() {
            let Some(moved) = steady_frame_at(&model, &cam_b, &placed, lock, &ray_b, m) else { continue };
            let Some(w1) = model.param(&src, &viewed(moved, ray_b.dir)) else { continue };
            let Some(after) = look_on(&model, &w1, half, &cam_b) else { continue };
            worst[i][0] = worst[i][0].max(wrap_deg(after.0 - before.0).abs());
            worst[i][1] = worst[i][1].max(wrap_deg(after.1 - before.1).abs());
            if detail && i == 1 {
                let info = |w: &WrapParam| {
                    let s = w.steady_info();
                    format!("{}{} level {:+.2}{}", if w.stats().relaxed { "R" } else { "e" }, if s.arc_seed { " arc" } else { "" }, s.level_deg, if s.level_clamped { " (clamped)" } else { "" })
                };
                println!("  press {k}: laid {} | first frame {} | turned {:+.2} / {:+.2}", info(&w0), info(&w1), wrap_deg(after.0 - before.0), wrap_deg(after.1 - before.1));
            }
        }
    }
    (worst, n, rebased)
}

/// Fixer of S4 (check-S4 finding 1; D1: "turning the camera between drags does not turn it"): a steady stamp laid under
/// one camera (its view the click ray) and dragged after the camera was orbited by 10, 20, 30 and 45 degrees: at the
/// drag's first frame (the same point, the new ray stored as the view, the layout carried and levelled along it) the
/// laid picture's centre and mean up turn on the new screen by at most the limits `FIX_S4_LIMITS` with the re-based lock
/// (the laid picture's look along the press ray, `WrapParam::steady_look`); with the frame's up as the lock (S4b as
/// checked) the picture turns by at least 1.5 x them where the table says so (the check measured 4.5-16.9 / 5.4-22.4
/// on the rough field). The rest is second order: the re-based frame turns the frame-aligned footprint, spine and
/// relaxed rectangle against the surface (and on a coarse ball can switch a seed between exact and relaxed). E0's drag
/// fixtures without the corner (geometric) and the smooth 8 x 6 ball (a variant of the faceted one), and 8 : 1 strips on
/// the rough field and the faceted icosphere (the levelling's clamp of about 3.8 degrees). S4c2 (the main session's
/// decision of 2026-12-02 on check-S4c item i): the orbits of `FIX_S4_RECORDED` are asserted against their recorded
/// limits (known limits of option (e): the first frame's carried layout clamps and the shortest arc's build is kept),
/// every other orbit of every row against `FIX_S4_LIMITS`; no row is left out.
#[test]
fn fix_s4_first_frame_under_a_turned_camera_keeps_the_picture() {
    let mut fails = Vec::new();
    println!("| fixture | orbit | frame's up: centre / mean up | re-based: centre / mean up | limits | presses (re-based) |");
    println!("|---|---|---|---|---|---|");
    let cases = drag_cases();
    let mut recorded_used = 0;
    for (row, &(name, strip, lc, lm, old_c, old_m)) in FIX_S4_LIMITS.iter().enumerate() {
        let case = cases.iter().find(|c| c.name == name).expect("a drag case");
        let half = if strip { Vec2::new(case.half.x, case.half.x / 8.0) } else { case.half };
        let what = if strip { format!("{name}, 8 : 1 strip") } else { name.to_owned() };
        let mut old_max = [0.0f32; 2];
        for turn in [10.0f32, 20.0, 30.0, 45.0] {
            let (w, n, rebased) = first_frame_turns(case, half, turn);
            // S4c2: a recorded limit replaces the row's limits at its orbit (a known limit, printed as such).
            let recorded = FIX_S4_RECORDED.iter().find(|r| r.0 == name && r.1 == strip && r.2 == turn);
            recorded_used += usize::from(recorded.is_some());
            let (c, m, kind) = recorded.map_or((lc, lm, "limit"), |r| (r.3, r.4, "recorded limit"));
            println!("| {what} | {turn} | {:.2} / {:.2} | {:.3} / {:.3} | {c} / {m} ({kind}) | {n} ({rebased}) |", w[0][0], w[0][1], w[1][0], w[1][1]);
            assert!(n >= 6, "{what}, {turn}: only {n} presses");
            if w[1][0] > c || w[1][1] > m {
                fails.push(format!("{what}, orbit {turn}: the picture turned {} / {} ({kind}s {c} / {m})", w[1][0], w[1][1]));
            }
            old_max = [old_max[0].max(w[0][0]), old_max[1].max(w[0][1])];
        }
        println!("{what} (row {row}): the frame's-up lock at most {:.2} / {:.2}", old_max[0], old_max[1]);
        if (old_c && old_max[0] < 1.5 * lc) || (old_m && old_max[1] < 1.5 * lm) {
            fails.push(format!("{what}: the frame's-up lock turns only {old_max:?}, under 1.5 x the limits {lc} / {lm}"));
        }
    }
    assert_eq!(recorded_used, FIX_S4_RECORDED.len(), "a recorded limit names no row and orbit of FIX_S4_LIMITS");
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Fixer of S4: the rows of `fix_s4_first_frame_under_a_turned_camera_keeps_the_picture`: E0 drag case, 8 : 1 strip,
/// the limits (centre, mean up; degrees: the re-based lock's largest turn over the orbits of 10, 20 and 30 degrees x
/// 1.15, rounded up to 0.1, at least 0.1, as the main session's S4b rule) and whether the frame's-up lock (S4b as
/// checked) must turn at least 1.5 x the limit there. Smooth over facets (2026-12-03) re-derived them: the smooth surface
/// lays the first frame as the press left it within 0.06 degree on the balls and the icosphere, 0.33 on the rough field
/// (0.78 / 0.55 for its strip); the frame's-up lock turns the picture by 1.0-10.2 there. Measured re-based / frame's up
/// (largest over the four orbits): 10.196 / 10.20 and 1.381 / 2.62 on the faceted ball, 2.066 / 5.53 and 1.384 / 3.87 on
/// the icosphere, 1.357 / 1.50 and 1.559 / 1.56 on the control, 0.259 / 4.49 and 0.323 / 4.50 on the rough field, 0.001
/// / 0.63 and 0.000 / 0.30 across the cube edge, 1.292 / 19.02 and 0.765 / 22.32 for the strip on the rough field,
/// 3.177 / 9.84 and 2.707 / 8.77 for the strip on the icosphere; the 45-degree orbits are `FIX_S4_RECORDED`'s.
const FIX_S4_LIMITS: [(&str, bool, f32, f32, bool, bool); 7] = [
    ("faceted uv_sphere(8, 6)", false, 0.1, 0.1, true, true),
    ("faceted icosphere", false, 0.1, 0.1, true, true),
    ("control uv_sphere(64, 32)", false, 0.1, 0.1, true, true),
    ("rough_field(24, 0.35, 7)", false, 0.3, 0.4, true, true),
    ("seam_cube(1.5) across an edge", false, 0.1, 0.1, true, true),
    ("rough_field(24, 0.35, 7)", true, 0.9, 0.7, true, true),
    ("faceted icosphere", true, 0.1, 0.1, true, true),
];

/// The first frame after a 45-degree orbit is a known limit (S4c2, the main session's decision of 2026-12-02 on
/// check-S4c item i; a trial build at the press is not built): the orbits of `FIX_S4_LIMITS` rows asserted against a
/// recorded limit instead of the row's - E0 drag case, 8 : 1 strip, orbit, the recorded limits (centre, mean up;
/// degrees: the re-based lock's turn x 1.15 rounded up to 0.1). Smooth over facets measured: the faceted ball 10.196 /
/// 1.381 (the centre's facet: one press seen nearly edge-on, where the footprint probe's normal turns by 18 degrees and
/// the picture's centre lands on the next facet; the mean up holds), the icosphere 2.066 / 1.384, the control 1.357 /
/// 1.559 (one press seen edge-on falls back to the frame's up), the strip on the rough field 1.292 / 0.765, the strip on
/// the icosphere 3.177 / 2.707. Under S4c's path the rough field (2.631 / 1.960) and the icosphere's strip (3.882 /
/// 5.166) were recorded here.
const FIX_S4_RECORDED: [(&str, bool, f32, f32, f32); 5] = [
    ("faceted uv_sphere(8, 6)", false, 45.0, 11.8, 1.6),
    ("faceted icosphere", false, 45.0, 2.4, 1.6),
    ("control uv_sphere(64, 32)", false, 45.0, 1.6, 1.8),
    ("rough_field(24, 0.35, 7)", true, 45.0, 1.5, 0.9),
    ("faceted icosphere", true, 45.0, 3.7, 3.2),
];

/// Fixer of S4: under the camera a steady stamp was laid along (its view the press ray: a drag after a click or after a
/// drag), the re-based lock is the frame's up (snapped within 1e-5, else within `FIX_S4_SAME_VIEW`): drags under one
/// camera, and with them every number of the drag table, are as before. Every fourth position of E0's drag lines, as the
/// drag tests place them (the probe and the frame's-up lock from the first position, the ray as the view).
#[test]
fn fix_s4_the_look_is_the_frames_up_under_the_same_view() {
    let src = cells();
    for case in drag_cases() {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        let (mut worst, mut snapped, mut n) = (0.0f32, 0, 0);
        for (ray, _) in hits.iter().step_by(4) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let placed = viewed(p, ray.dir);
            let Some(w) = model.param(&src, &placed) else { continue };
            let (s1, _) = lock_of(&placed, ray.dir, &case.cam);
            let (s, _) = rebased_lock(&placed, Some(&w), ray.dir, &case.cam);
            n += 1;
            snapped += usize::from(s == s1);
            let d = wrap_deg((s.dot(case.cam.right).atan2(s.dot(case.cam.up)) - s1.dot(case.cam.right).atan2(s1.dot(case.cam.up))).to_degrees()).abs();
            worst = worst.max(d);
        }
        println!("{}: {n} presses under the laid view, {snapped} kept the frame's up exactly, the largest difference {worst:.5} deg", case.name);
        assert!(worst <= FIX_S4_SAME_VIEW, "{}: the re-based lock differs by {worst} degrees under the laid view", case.name);
    }
}

/// Fixer of S4: the tolerance of `fix_s4_the_look_is_the_frames_up_under_the_same_view` (degrees): none, the look is
/// calibrated at the layout's own view (`Look::calib`), so every press there keeps the frame's up bit for bit.
const FIX_S4_SAME_VIEW: f32 = 0.0;

/// Fixer of S4 (the look's measure is the levelling's): for steady stamps with the lock's view along E0's drag lines on
/// the relaxed fixtures, turned by hand by 0 and -+5 degrees first, the look's mean of the laid layout against the
/// frame's up (`Look::mean_against`) equals the levelling's own measure after its turn (`level_knob`'s record): the same
/// samples, triangles and weights.
#[test]
fn fix_s4_the_look_measures_like_the_levelling() {
    let src = cells();
    let mut compared = 0;
    for case in drag_cases().into_iter().filter(|c| matches!(c.name, "faceted uv_sphere(8, 6)" | "faceted icosphere" | "control uv_sphere(64, 32)" | "rough_field(24, 0.35, 7)")) {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        for (ray, _) in hits.iter().step_by(6) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let p = viewed(p, (ray.dir + case.cam.up * 0.2).normalize());
            for pre in [0.0f64, 5.0, -5.0] {
                let (w, rec) = turned_by_hand(&model, &src, &p, pre);
                let (Some(w), Some((_, _, after))) = (w, rec) else { continue };
                let look = w.look().expect("a steady build has a look");
                let (right, up, _) = p.axes();
                let v = p.lock_view.unwrap().as_dvec3().normalize();
                let got = look.mean_against(v, right.as_dvec3(), up.as_dvec3()).expect("a screen");
                assert!(
                    (got.phi - after.phi).abs() <= 1e-12 && got.count == after.count && (got.weight - after.weight).abs() <= 1e-12 * after.weight,
                    "{}, {pre:+}: the look measures {got:?}, the levelling {after:?}",
                    case.name
                );
                compared += 1;
            }
        }
    }
    println!("{compared} levelled layouts compared");
    assert!(compared >= 30, "only {compared} levelled layouts");
}


/// Fixer of S4 measurement: the detail behind the fixer's tests. (a) Under the laid view, per position whose re-based
/// lock differs from the frame's up: the layout's `level_deg`, the levelling's measure and the difference. (c) Under an
/// orbited camera: the first frame's turn with the frame's up, the re-based lock, and the re-based
/// lock at the start's own origin and normal (no footprint probe under the new camera). Serial:
/// `cargo test -p wte_core --lib measure_fix_s4_detail -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "fixer of S4 measurement"]
fn measure_fix_s4_detail() {
    let src = cells();
    println!("(a) under the laid view");
    for case in drag_cases() {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        for (k, (ray, _)) in hits.iter().enumerate().step_by(4) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let placed = viewed(p, ray.dir);
            let _ = level_knob::take();
            let Some(w) = model.param(&src, &placed) else { continue };
            let rec = level_knob::take();
            let (s1, _) = lock_of(&placed, ray.dir, &case.cam);
            let (s, _) = rebased_lock(&placed, Some(&w), ray.dir, &case.cam);
            if s != s1 {
                let d = wrap_deg((s.dot(case.cam.right).atan2(s.dot(case.cam.up)) - s1.dot(case.cam.right).atan2(s1.dot(case.cam.up))).to_degrees());
                let r = rec.map(|(b, t, a)| format!("before phi {:.4} deg, turn {:.4}, after phi {:.6}", b.phi.to_degrees(), t.to_degrees(), a.phi.to_degrees()));
                println!("  {} position {k}: relaxed {}, level_deg {:.4}, re-based differs by {d:+.5} deg; {r:?}", case.name, w.stats().relaxed, w.steady_info().level_deg);
            }
        }
    }
    println!("(c) under an orbited camera: frame's up / re-based / re-based at the start's origin and normal (centre, mean up)");
    for case in drag_cases().into_iter().filter(|c| !c.name.starts_with("smooth") && c.name != "seam_cube(1.5) round a corner") {
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let m = case.half.x.min(case.half.y);
        for turn in [20.0f32, 45.0] {
            let cam_b = orbited(&case.cam, turn);
            for k in (0..hits.len()).step_by(4) {
                let (start, _) = steady_start(&model, &case.cam, &hits[k].0, case.half, WrapOptions::default());
                let placed = viewed(start, hits[k].0.dir);
                let Some(w0) = model.param(&src, &placed) else { continue };
                let ray_b = cam_b.ray_through(start.origin, 10.0);
                if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
                    continue;
                }
                let Some(before) = look_on(&model, &w0, case.half, &cam_b) else { continue };
                let old = lock_of(&placed, ray_b.dir, &cam_b);
                let new = rebased_lock(&placed, Some(&w0), ray_b.dir, &cam_b);
                let probe = crate::footprint::footprint_probe_by(&|r: &Ray| cast(&model, r), &ray_b, cam_b.right, cam_b.up, m);
                let shift = probe.map_or(f32::NAN, |q| q.origin.distance(start.origin) / m);
                let tilt = probe.map_or(f32::NAN, |q| q.normal.angle_between(start.axes().2).to_degrees());
                let mut cols = Vec::new();
                for (i, lock) in [old, new, new].into_iter().enumerate() {
                    let moved = if i == 2 { locked(&placed, start.origin, start.axes().2, lock, ray_b.dir) } else { steady_frame_at(&model, &cam_b, &placed, lock, &ray_b, m) };
                    let Some(moved) = moved else { continue };
                    let Some(w1) = model.param(&src, &viewed(moved, ray_b.dir)) else { continue };
                    let Some(after) = look_on(&model, &w1, case.half, &cam_b) else { continue };
                    cols.push(format!("{:+.2} / {:+.2}", wrap_deg(after.0 - before.0), wrap_deg(after.1 - before.1)));
                }
                println!("  {} orbit {turn} position {k}: {} (relaxed {}, level_deg {:.2}; the probe under the new camera: origin {shift:.3} m away, normal {tilt:.2} deg off)", case.name, cols.join(" | "), w0.stats().relaxed, w0.steady_info().level_deg);
            }
        }
    }
}

// ----- S4c (the main session's decision on check-S6 finding 1): the shortest arc where the carry's levelling clamps -----

/// S4c: one build and its levelling record (`level_knob`; `None`: not levelled).
type S4cBuild = (Option<WrapParam>, Option<level_knob::Record>);

/// S4c / S4c2: the builds of a steady placement with the lock's view (`b`): `[0]` the production path (S4c2: option
/// (e) with the coverage guard), `[1]` S4b's rule (the frame carried on every facet), `[2]` option (b) (laid again by
/// the shortest arc whenever the carried seed is relaxed), `[3]` the frame laid by the shortest arc on every seed
/// (`seed_turn_knob::set_arc`, exact seeds too, not levelled; the levelling along the view), `[4]` option (e) without
/// the coverage guard (S4c as built in 224f055), each with its levelling record; and what the production build
/// compared where its carried layout clamped (`guard`, `seed_turn_knob::take_guard`).
struct S4cSet {
    b: [S4cBuild; 5],
    guard: Option<crate::wrap_param::seed_turn_knob::Guard>,
}

fn s4c_builds(model: &Model, src: &PremulMips, p: &Projector) -> S4cSet {
    use crate::wrap_param::seed_turn_knob;
    let build = |rule: SeedRule, arc: bool| {
        let _ = level_knob::take();
        seed_turn_knob::set_arc(arc);
        let w = with_rule(rule, || model.param(src, p));
        seed_turn_knob::set_arc(false);
        (w, level_knob::take())
    };
    let _ = seed_turn_knob::take_guard();
    let prod = build(SeedRule::E, false);
    let guard = seed_turn_knob::take_guard();
    S4cSet { b: [prod, build(SeedRule::S4b, false), build(SeedRule::B, false), build(SeedRule::E, true), build(SeedRule::EUnguarded, false)], guard }
}

/// S4c: whether a parameterization's spine is one open turn (the only layout S4c lays again).
fn s4c_open(w: &WrapParam) -> bool {
    let s = w.stats();
    !(s.met_itself || s.passed) && s.turns == 1
}

/// One placement of `s4c_placements`: what, the model, the steady projector with its view.
type S4cPlacement = (String, std::sync::Arc<Model>, Projector);

/// S4c: the placements the rule tests run on: the noisy field's nine points (with its view) and every `step`-th
/// position of E0's drag lines on the whole new path (probe, lock, the ray as the view).
fn s4c_placements(step: usize) -> Vec<S4cPlacement> {
    let mut out = Vec::new();
    let (model, v, cases) = noisy_field_cases();
    let model = std::sync::Arc::new(model);
    for ((x, y), p) in cases {
        out.push((format!("noisy field ({x}, {y})"), model.clone(), Projector { steady: true, lock_view: Some(v), ..p }));
    }
    for case in drag_cases() {
        let model = std::sync::Arc::new(Model::new(case.raw.clone(), 256));
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        for (k, (ray, _)) in hits.iter().enumerate().step_by(step) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            out.push((format!("{} position {k}", case.name), model.clone(), viewed(p, ray.dir)));
        }
    }
    out
}

/// S4c2: positions `ks` of E0's cube-corner drag on the whole new path (as `s4c_placements` places them).
fn s4c_corner_placements(ks: &[usize]) -> Vec<S4cPlacement> {
    let case = drag_cases().into_iter().find(|c| c.name == "seam_cube(1.5) round a corner").expect("the corner drag");
    let model = std::sync::Arc::new(Model::new(case.raw.clone(), 256));
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
    let m = case.half.x.min(case.half.y);
    ks.iter()
        .filter_map(|&k| {
            let (ray, _) = &hits[k];
            let p = steady_frame_at(&model, &case.cam, &start, lock, ray, m)?;
            Some((format!("{} position {k}", case.name), model.clone(), viewed(p, ray.dir)))
        })
        .collect()
}

/// What S4c did with one placement (`s4c_class`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum S4cClass {
    /// The carried seed is exact: kept as laid (S4b's layout), never turned.
    CarriedExact,
    /// The carried build closes its spine or runs several turns: kept (nothing levels it).
    CarriedClosed,
    /// The carried seed is relaxed and its levelling not clamped: kept.
    CarriedLevelled,
    /// The carried build's levelling clamped; the shortest arc's build closes its spine or leaves the mean up as far or
    /// farther from the lock's: the carried build kept.
    ClampedKept,
    /// S4c2: the carried build's levelling clamped and the shortest arc's build leaves the mean up nearer the lock's
    /// but covers less of the picture's footprint: the carried build kept by the coverage guard (option (e) without it
    /// lays the picture again).
    ClampedCovered,
    /// The carried build's levelling clamped: laid again by the shortest arc, relaxed and levelled along the view, kept
    /// (its mean up left nearer the lock's).
    ArcRelaxed,
    /// The same with an exact shortest-arc seed, levelled by a rigid turn.
    ArcExact,
}

/// The levelling record's mean angle left after the turn (radians; infinite without a record).
fn s4c_left(r: &Option<level_knob::Record>) -> f64 {
    r.map_or(f64::INFINITY, |r| r.2.phi.abs())
}

/// S4c2: whether `w`'s layout equals the build `other` as S4c's tests compare them: layout print, `level_deg`.
fn s4c_same(w: &WrapParam, other: &WrapParam) -> bool {
    layout_print(w) == layout_print(other) && w.steady_info().level_deg == other.steady_info().level_deg
}

/// S4c2's rule (option (e) with the coverage guard) checked on one placement against the builds of `s4c_builds`, and
/// its class. The production build equals S4b's (layout print, `level_deg`, `arc_seed` false) wherever the carried
/// build is kept: its seed exact, its spine closed or several turns, its levelling not clamped, or (clamped) the
/// shortest arc's build no better (option (e) without the guard keeps the carry too) or (S4c2) better but covering
/// less of the picture's footprint. Where option (e) without the guard lays the picture again, its build equals the
/// shortest arc's build (relaxed) or (an exact seed, `Layout::seed_is_exact`) that build turned rigidly by its
/// `level_deg`, every stored corner within 1e-4 of the picture's half width (a rigid turn keeps an exact development
/// exact), and its mean up is left nearer the lock's than the carried build's (the levelling records, within 1e-6
/// radian); the comparison recorded by the production build (`Guard`) agrees: the residuals are the records' (1e-6
/// radian), the footprint's covered shares those of the stored layers (`testkit::footprint_covered`, f32 corners:
/// 1e-5), the guard applied. The production build is that build where the shortest arc's covers at least as much, else
/// S4b's.
fn s4c_class(what: &str, p: &Projector, set: &S4cSet) -> Result<S4cClass, String> {
    let [(Some(prod), prod_rec), (Some(rule), rule_rec), _, (Some(arc), arc_rec), (Some(e), e_rec)] = &set.b else { return Err(format!("{what}: no parameterization")) };
    let (pi, ri, ei) = (prod.steady_info(), rule.steady_info(), e.steady_info());
    let kept = |class: S4cClass| -> Result<S4cClass, String> {
        if pi.arc_seed || !s4c_same(prod, rule) {
            return Err(format!("{what}: {class:?}, but the build is not S4b's (arc_seed {}, level {} / {})", pi.arc_seed, pi.level_deg, ri.level_deg));
        }
        Ok(class)
    };
    let unguarded_kept = |class: S4cClass| -> Result<(), String> {
        if ei.arc_seed || !s4c_same(e, rule) {
            return Err(format!("{what}: {class:?}, but option (e) without the guard did not keep S4b's build"));
        }
        Ok(())
    };
    if !s4c_open(rule) {
        unguarded_kept(S4cClass::CarriedClosed)?;
        return kept(S4cClass::CarriedClosed);
    }
    if !rule.stats().relaxed {
        if pi.level_deg != 0.0 {
            return Err(format!("{what}: an exact carried seed turned by {}", pi.level_deg));
        }
        unguarded_kept(S4cClass::CarriedExact)?;
        return kept(S4cClass::CarriedExact);
    }
    if !ri.level_clamped {
        if set.guard.is_some() {
            return Err(format!("{what}: not clamped, but a second build was compared: {:?}", set.guard));
        }
        unguarded_kept(S4cClass::CarriedLevelled)?;
        return kept(S4cClass::CarriedLevelled);
    }
    if !s4c_open(arc) || !ei.arc_seed {
        // Kept: the shortest arc's build, where it was levelled, leaves the mean up no nearer.
        if arc.stats().relaxed && s4c_open(arc) && s4c_left(arc_rec) + 1e-6 < s4c_left(rule_rec) {
            return Err(format!("{what}: clamped and kept, but the shortest arc leaves {:.4} against {:.4} degrees", s4c_left(arc_rec).to_degrees(), s4c_left(rule_rec).to_degrees()));
        }
        if set.guard.is_some_and(|g| g.arc_kept) {
            return Err(format!("{what}: clamped and kept, but the guard's record keeps the arc: {:?}", set.guard));
        }
        unguarded_kept(S4cClass::ClampedKept)?;
        return kept(S4cClass::ClampedKept);
    }
    // Option (e) without the guard lays the picture again: its build is the shortest arc's.
    if s4c_left(e_rec) > s4c_left(rule_rec) + 1e-6 {
        return Err(format!("{what}: laid again, but its mean up is left {:.4} degrees off against the carry's {:.4}", s4c_left(e_rec).to_degrees(), s4c_left(rule_rec).to_degrees()));
    }
    let exact_arc = !arc.stats().relaxed;
    if !exact_arc {
        if !s4c_same(e, arc) {
            return Err(format!("{what}: laid again, but not the shortest arc's build (level {} / {})", ei.level_deg, arc.steady_info().level_deg));
        }
    } else {
        // An exact shortest-arc seed: the same seed turned rigidly by the levelling (a rigid turn keeps it exact).
        if e.stats().relaxed {
            return Err(format!("{what}: an exact shortest-arc seed relaxed"));
        }
        let (sn, cs) = f64::from(ei.level_deg).to_radians().sin_cos();
        let tol = 1e-4 * f64::from(p.half_size.x.abs());
        let (a, b) = (testkit::layers(arc), testkit::layers(e));
        if a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| x.0 != y.0) {
            return Err(format!("{what}: the levelled exact seed stores other triangles"));
        }
        let mut worst = 0.0f64;
        for ((_, ca), (_, cb)) in a.iter().zip(&b) {
            for (qa, qb) in ca.iter().zip(cb) {
                for k in 0..3 {
                    let (x, y) = (f64::from(qa[k][0]), f64::from(qa[k][1]));
                    let turned = DVec2::new(cs * x - sn * y, sn * x + cs * y);
                    worst = worst.max(turned.distance(DVec2::new(f64::from(qb[k][0]), f64::from(qb[k][1]))));
                }
            }
        }
        if worst > tol {
            return Err(format!("{what}: the exact shortest-arc seed is not turned rigidly by its levelling: a corner {worst:.2e} off (tolerance {tol:.2e})"));
        }
    }
    // S4c2: the production build compared the same two builds and recorded it.
    let Some(g) = set.guard else { return Err(format!("{what}: laid again without the guard, but the production build recorded no comparison")) };
    let (cov_carry, cov_arc) = (testkit::footprint_covered(rule), testkit::footprint_covered(e));
    if !g.guarded
        || (g.residual[0] - s4c_left(rule_rec)).abs() > 1e-6
        || (g.residual[1] - s4c_left(e_rec)).abs() > 1e-6
        || (f64::from(g.covered[0]) - cov_carry).abs() > 1e-5
        || (f64::from(g.covered[1]) - cov_arc).abs() > 1e-5
    {
        return Err(format!("{what}: the guard's record {g:?} against the builds' residuals {:.6} / {:.6} and footprint shares {cov_carry:.6} / {cov_arc:.6}", s4c_left(rule_rec), s4c_left(e_rec)));
    }
    if g.covered[1] < g.covered[0] {
        if g.arc_kept {
            return Err(format!("{what}: the shortest arc covers less ({:.6} < {:.6}) but was kept", g.covered[1], g.covered[0]));
        }
        return kept(S4cClass::ClampedCovered);
    }
    if !g.arc_kept || !pi.arc_seed || !s4c_same(prod, e) {
        return Err(format!("{what}: the shortest arc leaves less and covers as much ({:.6} >= {:.6}), but the production build is not it (arc_seed {})", g.covered[1], g.covered[0], pi.arc_seed));
    }
    if s4c_left(prod_rec) > s4c_left(rule_rec) + 1e-6 {
        return Err(format!("{what}: laid again, but its mean up is left {:.4} degrees off against the carry's {:.4}", s4c_left(prod_rec).to_degrees(), s4c_left(rule_rec).to_degrees()));
    }
    Ok(if exact_arc { S4cClass::ArcExact } else { S4cClass::ArcRelaxed })
}

/// `steady_s4c_lays_a_clamped_carried_layout_again_by_the_shortest_arc` (S4c, the main session's decision of 2026-12-02
/// on check-S6 finding 1, option (e), its fallback: option (b) broke two of S4b's frozen limits, build-S4c.md): on the
/// noisy field's nine points and every third position of E0's seven drag lines (steady stamps with the lock's view), the
/// production build is S4b's build wherever the seed carried along the view is exact (never turned), the spine closes
/// or runs several turns, or the levelling along the view is not clamped; where it is clamped, the build whose anchor
/// frame is laid by the shortest arc, relaxed and levelled along the view (an exact shortest-arc seed levelled by a
/// rigid turn, still exact) when its mean up is left nearer the lock's and (S4c2, the coverage guard) it covers the
/// picture's footprint at least as much, else S4b's (`s4c_class`; option (e) without the guard checked alongside). The
/// carried classes, a layout laid again and (S4c2) a clamped layout the guard keeps occur (the cube corner's positions
/// 19, 20 and 26 are added: every third position misses them); every steady build has a look; the clamped placements
/// are printed.
#[test]
fn steady_s4c_lays_a_clamped_carried_layout_again_by_the_shortest_arc() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        let src = cells();
        let mut placements = s4c_placements(3);
        placements.extend(s4c_corner_placements(&[19, 20, 26]));
        let rows = par_rows(&placements, |(what, model, p)| with_surface("off", false, || {
            let builds = s4c_builds(model, &src, p);
            if builds.b[0].0.as_ref().is_some_and(|w| w.look().is_none()) {
                return Err(format!("{what}: a steady build without a look"));
            }
            let level = builds.b[0].0.as_ref().map_or(f32::NAN, |w| w.steady_info().level_deg);
            s4c_class(what, p, &builds).map(|c| (what.clone(), c, level))
        }));
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        let mut fails = Vec::new();
        for r in rows {
            match r {
                Ok((what, c, level)) => {
                    *counts.entry(format!("{c:?}")).or_default() += 1;
                    if matches!(c, S4cClass::ClampedKept | S4cClass::ClampedCovered | S4cClass::ArcRelaxed | S4cClass::ArcExact) {
                        println!("{what}: {c:?}, level_deg {level:.2}");
                    }
                }
                Err(e) => fails.push(e),
            }
        }
        println!("{} placements: {counts:?}", placements.len());
        assert!(fails.is_empty(), "{fails:#?}");
        let n = |k: &str| counts.get(k).copied().unwrap_or(0);
        assert!(n("CarriedExact") >= 10 && n("CarriedLevelled") >= 30 && n("ArcRelaxed") + n("ArcExact") >= 2 && n("ClampedCovered") >= 1, "{counts:?}");
    });
}

/// `steady_s4c_an_exact_shortest_arc_seed_is_levelled_rigidly` (the decision's "if the arc seed itself comes out exact,
/// it must not be left with the arc's angle un-levelled: choose, test, note"; chosen: the same rigid turn of the
/// levelling, which keeps an exact development exact). E0's smooth 8 x 6 ball, drag positions 0 and 45, are exact
/// with the shortest arc's frame and relaxed with the carried one; they are laid again by the shortest arc under option
/// (b)'s rule (`SeedRule::B`, test builds; under option (e) no placement of E0's drags clamps there). The build laid
/// again (`BuildCtx::finish_turn` with the arc, the path option (e) takes for an exact shortest-arc seed) is not
/// relaxed, is turned (`level_deg` not 0) and equals the shortest arc's unlevelled build (`seed_turn_knob::set_arc`)
/// turned rigidly by `level_deg` (every stored corner within 1e-4 hw), and its mean up is left within 0.01 degree of the
/// lock's along the view (the levelling's record).
#[test]
fn steady_s4c_an_exact_shortest_arc_seed_is_levelled_rigidly() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        let src = cells();
        let case = drag_cases().into_iter().find(|c| c.name == "smooth uv_sphere(8, 6)").expect("the smooth ball");
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        for k in [0usize, 45] {
            let p = viewed(steady_frame_at(&model, &case.cam, &start, lock, &hits[k].0, m).expect("a frame"), hits[k].0.dir);
            let builds = s4c_builds(&model, &src, &p);
            let [_, (Some(rule), _), (Some(b), Some(rec)), (Some(arc), _), _] = &builds.b else { panic!("position {k}: the builds") };
            assert!(rule.stats().relaxed && !arc.stats().relaxed, "position {k}: the carried seed relaxed, the shortest arc's exact");
            let info = b.steady_info();
            assert!(info.arc_seed && !b.stats().relaxed && info.level_deg != 0.0, "position {k}: laid again, exact, turned: {info:?}");
            let (sn, cs) = f64::from(info.level_deg).to_radians().sin_cos();
            let mut worst = 0.0f64;
            for ((ta, ca), (tb, cb)) in testkit::layers(arc).iter().zip(&testkit::layers(b)) {
                assert_eq!(ta, tb, "position {k}: the same stored triangles");
                for (qa, qb) in ca.iter().zip(cb) {
                    for c in 0..3 {
                        let (x, y) = (f64::from(qa[c][0]), f64::from(qa[c][1]));
                        worst = worst.max(DVec2::new(cs * x - sn * y, sn * x + cs * y).distance(DVec2::new(f64::from(qb[c][0]), f64::from(qb[c][1]))));
                    }
                }
            }
            let left = rec.2.phi.to_degrees();
            println!("smooth uv_sphere(8, 6) position {k}: level_deg {:.3}, worst corner off the rigid turn {worst:.2e}, mean up left {left:.4} deg", info.level_deg);
            assert!(worst <= 1e-4 * f64::from(case.half.x), "position {k}: not a rigid turn ({worst:.2e})");
            assert!(left.abs() <= 0.01, "position {k}: the mean up left {left} degrees off");
        }
    });
}

/// check:S4c (decision 2: "deterministic, serial == parallel, reuse == fresh within a bucket"; the check-S4 test
/// `check_s4_reuse_and_threads_with_the_view` meets no placement S4c lays again): the placements laid again by the
/// shortest arc (`arc_seed`) - the noisy field's (0, -4) and (4, -4) - and (S4c2) the cube corner's clamped drag
/// positions, where the coverage guard compares the two builds (laid again or kept by it), give the same
/// parameterization (fingerprint: layout print and `SteadyInfo`, `arc_seed` and `level_clamped` included) and bakes
/// (Preview, Full) on 1 and 8 threads, and twice in a row; in a document a size reused within its bucket bakes and
/// reports as a fresh build, and both took the same build (the guard measures the bucketed footprint, so the sizes of
/// a bucket decide alike).
#[test]
fn check_s4c_reuse_and_threads_laid_again() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        use crate::document::Commit;
        use crate::history::testkit::doc_state;
        use crate::stamp::Placement;
        let src = cells();
        let no_time = |s: WrapStats| WrapStats { micros: 0, ..s };
        let pools: Vec<rayon::ThreadPool> = [1, 8].iter().map(|&n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
        // (what, the raw mesh, its map side, the steady projector with its view)
        let mut cases: Vec<(String, RawMesh, u32, Projector)> = Vec::new();
        let (_, v, noisy) = noisy_field_cases();
        for ((x, y), p) in noisy {
            if y == -4.0 && x >= 0.0 {
                cases.push((format!("noisy field ({x}, {y})"), rough_field(60, 0.5, 11), 128, Projector { steady: true, lock_view: Some(v), ..p }));
            }
        }
        let corner = drag_cases().into_iter().find(|c| c.name == "seam_cube(1.5) round a corner").expect("the corner drag");
        let model = Model::new(corner.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &corner.cam, corner.from, corner.to, 48);
        let (start, lock) = steady_start(&model, &corner.cam, &hits[0].0, corner.half, WrapOptions::default());
        let m = corner.half.x.min(corner.half.y);
        for (k, (ray, _)) in hits.iter().enumerate() {
            let Some(p) = steady_frame_at(&model, &corner.cam, &start, lock, ray, m) else { continue };
            let p = viewed(p, ray.dir);
            if model.param(&src, &p).is_some_and(|w| w.steady_info().arc_seed || w.steady_info().level_clamped) {
                cases.push((format!("{} position {k}", corner.name), corner.raw.clone(), 256, p));
            }
        }
        let (mut laid_again, mut reused_total) = (0, 0);
        for (what, raw, side, p) in &cases {
            let model = Model::new(raw.clone(), *side);
            let snap = |quality: BakeQuality| -> (u64, bool, Vec<Vec<u8>>) {
                let w = model.param(&src, p).expect("a parameterization");
                (steady_fingerprint(&w), w.steady_info().arc_seed, model.bake(&w, &src, p, quality).into_iter().map(|b| b.data).collect())
            };
            for quality in [BakeQuality::Preview, BakeQuality::Full] {
                let a = snap(quality);
                laid_again += usize::from(a.1 && quality == BakeQuality::Full);
                assert!(snap(quality) == a, "{what}, {quality:?}: two builds differ");
                for pool in &pools {
                    assert!(pool.install(|| with_surface("off", false, || snap(quality))) == a, "{what}, {quality:?}: depends on the thread count");
                }
            }
            let raw_doc = |q: Projector| crate::wrap_tests::doc_with_stamp(raw.clone(), *side, q);
            let mut reused = 0;
            for f in [0.97f32, 0.99, 1.02, 1.05, 1.1] {
                let (mut doc, id) = raw_doc(*p);
                let first = doc.wrap_cache_probe(id).0.expect("a cached parameterization");
                let scaled = Projector { half_size: p.half_size * f, ..*p };
                doc.set_stamp_placement(id, Placement::Projected(scaled), Commit::Final).unwrap();
                if !doc.wrap_cache_probe(id).0.is_some_and(|w| std::sync::Arc::ptr_eq(&w, &first)) {
                    continue;
                }
                reused += 1;
                let (stats, info) = (doc.stamp_wrap_stats(id).expect("stats"), doc.stamp_wrap_steady(id).expect("info"));
                let bake = doc_state(&mut doc);
                let (mut fresh, fid) = raw_doc(scaled);
                let fresh_info = fresh.stamp_wrap_steady(fid).expect("info");
                assert_eq!(doc_state(&mut fresh).sets, bake.sets, "{what} x {f}: the reused and the fresh parameterization bake differently");
                assert_eq!(no_time(stats), no_time(fresh.stamp_wrap_stats(fid).expect("stats")), "{what} x {f}: other stats");
                assert_eq!(info, fresh_info, "{what} x {f}: other SteadyInfo");
                let laid = model.param(&src, p).expect("a parameterization").steady_info();
                assert!(info.arc_seed == laid.arc_seed && info.level_clamped == laid.level_clamped, "{what} x {f}: the document's build is not the placement's: {info:?}");
            }
            reused_total += reused;
            let laid = model.param(&src, p).expect("a parameterization").steady_info();
            println!("{what}: {}, {reused} sizes reused and equal to fresh builds, threads equal", if laid.arc_seed { "laid again" } else { "clamped, the carry kept" });
        }
        assert!(laid_again >= 2 && cases.len() >= 6 && reused_total >= 12, "{} placements, {laid_again} laid again, {reused_total} reused sizes", cases.len());
    });
}

/// check:S4c (the steady anchor's offset in the shortest arc's frame, `hole_arc`; no placement of the other S4c tests
/// has a hole offset, and laying the arc build with the carried frame's offset left every one of them green): on the
/// hole dome (`SeparateInHole`, case D with the hole offset) seen obliquely, the carried anchor frame turned by hand by
/// 30 degrees (`seed_turn_knob::set`) so that its levelling clamps and S4c (the production rule) lays turn 0 again by
/// the shortest arc: that build is relaxed, kept (`arc_seed`), its offset as long as the carried one's, and its layout
/// equals the build laid by the shortest arc from the start (`seed_turn_knob::set_arc`, the offset computed in that
/// frame) within 1e-5 hw at every stored corner (f32 corners).
#[test]
fn check_s4c_a_layout_laid_again_keeps_the_hole_offset() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        use crate::wrap_param::seed_turn_knob;
        let src = ring_src();
        let (r, h) = (0.04f32, 0.3f32);
        let model = Model::new(samples::dome_antenna_with(Antenna::SeparateInHole, r, h), 256);
        let v = Vec3::new(0.0, -1.0, -0.35).normalize();
        let mut checked = 0;
        for (what, p) in s2_placements(&model, Antenna::SeparateInHole, r, h, false) {
            if what == "side, old" {
                continue;
            }
            let p = viewed(steady(p), v);
            seed_turn_knob::set(30.0);
            let again = model.param(&src, &p).expect("a parameterization");
            seed_turn_knob::set(0.0);
            seed_turn_knob::set_arc(true);
            let arc = model.param(&src, &p).expect("a parameterization");
            seed_turn_knob::set_arc(false);
            let (ia, ib) = (again.steady_info(), arc.steady_info());
            println!("{what}: case {:?}, laid again {:?}; by the shortest arc {:?}", again.steady_case(), ia, ib);
            assert_eq!(again.steady_case(), Some(SteadyCase::D), "{what}");
            assert!(ia.arc_seed && again.stats().relaxed && ia.anchor_shift > 0.0, "{what}: not laid again with a hole offset: {ia:?}");
            assert!((ia.anchor_shift - ib.anchor_shift).abs() <= 1e-6 * ib.anchor_shift, "{what}: offsets {} / {}", ia.anchor_shift, ib.anchor_shift);
            let (la, lb) = (testkit::layers(&again), testkit::layers(&arc));
            assert!(la.len() == lb.len() && la.iter().zip(&lb).all(|(x, y)| x.0 == y.0), "{what}: other stored triangles");
            let mut worst = 0.0f32;
            for ((_, ca), (_, cb)) in la.iter().zip(&lb) {
                for (qa, qb) in ca.iter().zip(cb) {
                    for k in 0..3 {
                        worst = worst.max(Vec2::from(qa[k]).distance(Vec2::from(qb[k])));
                    }
                }
            }
            println!("  worst corner {worst:.2e} (hw {})", p.half_size.x);
            // The stored corners are f32: a few units in the last place.
            assert!(worst <= 1e-5 * p.half_size.x.abs(), "{what}: a corner {worst:.2e} off the shortest arc's build");
            checked += 1;
        }
        assert!(checked >= 2, "only {checked} placements");
    });
}

/// check:S4c measurement (decision 2: "cost: a second seed only when ..."; option (e) lays turn 0 a second time, front
/// and relaxation, wherever the carried layout's levelling clamps): per placement of `s4c_placements(1)` the
/// parameterization time with S4c (the production rule) and with S4b's rule (the best of 3, test profile), summed over
/// the placements S4c lays again, the clamped ones it keeps, and all others. Serial on an idle machine:
/// `cargo test -p wte_core --lib measure_check_s4c_cost -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "check:S4c measurement (timing)"]
fn measure_check_s4c_cost() {
    let src = cells();
    let best = |model: &Model, p: &Projector, rule: SeedRule| -> (f64, Option<WrapParam>) {
        let mut ms = f64::INFINITY;
        let mut last = None;
        for _ in 0..3 {
            let t = Instant::now();
            let w = with_rule(rule, || model.param(&src, p));
            ms = ms.min(t.elapsed().as_secs_f64() * 1e3);
            last = w;
        }
        (ms, last)
    };
    // [laid again, clamped and kept, the rest]: (S4c ms, S4b rule ms, placements)
    let mut sums = [(0.0f64, 0.0f64, 0usize); 3];
    for (what, model, p) in s4c_placements(1) {
        let (e_ms, w) = best(model.as_ref(), &p, SeedRule::E);
        let (b_ms, _) = best(model.as_ref(), &p, SeedRule::S4b);
        let Some(w) = w else { continue };
        let info = w.steady_info();
        let k = if info.arc_seed { 0 } else if info.level_clamped { 1 } else { 2 };
        if k < 2 {
            println!("{what}: {} S4c {e_ms:.1} ms, S4b's rule {b_ms:.1} ms ({:.2} x)", if k == 0 { "laid again," } else { "clamped, kept," }, e_ms / b_ms);
        }
        sums[k] = (sums[k].0 + e_ms, sums[k].1 + b_ms, sums[k].2 + 1);
    }
    for (name, (e, b, n)) in ["laid again", "clamped and kept", "the rest"].iter().zip(sums) {
        println!("{name}: {n} placements, S4c {e:.1} ms, S4b's rule {b:.1} ms ({:.3} x)", e / b);
    }
}

/// S4c measurement: how often each class of `S4cClass` occurs on the noisy field and on every position of E0's seven
/// drag lines; per placement S4c's, S4b's and option (b)'s `level_deg`, clamp and the mean up left after the levelling
/// (degrees). S4c2: the production build (option (e) with the coverage guard), the comparison it recorded (mean up left
/// and the footprint's covered share, carry / arc) and option (e) without the guard next to the others.
/// `cargo test -p wte_core --lib measure_s4c_seed_classes -- --ignored --nocapture`.
#[test]
#[ignore = "S4c measurement"]
fn measure_s4c_seed_classes() {
    let src = cells();
    let placements = s4c_placements(1);
    let rows = par_rows(&placements, |(what, model, p)| {
        let builds = s4c_builds(model, &src, p);
        let col = |b: &S4cBuild| match &b.0 {
            None => "none".to_owned(),
            Some(w) => {
                let i = w.steady_info();
                let st = w.stats_for(p);
                format!(
                    "{}{}{} level {:+.2}{} left {:.2}; covered {:.3}, lost_cut {:.3}, seams {}",
                    if w.stats().relaxed { "R" } else { "e" },
                    if i.arc_seed { " arc" } else { "" },
                    if s4c_open(w) { "" } else { " closed" },
                    i.level_deg,
                    if i.level_clamped { " (clamped)" } else { "" },
                    s4c_left(&b.1).to_degrees(),
                    st.covered,
                    st.lost_cut,
                    st.seams
                )
            }
        };
        let class = s4c_class(what, p, &builds).map_or_else(|e| format!("FAIL {e}"), |c| format!("{c:?}"));
        let guard = builds.guard.map_or_else(
            || "-".to_owned(),
            |g| format!("left {:.2} / {:.2} deg, footprint covered {:.6} / {:.6} ({:+.2e}){}", g.residual[0].to_degrees(), g.residual[1].to_degrees(), g.covered[0], g.covered[1], g.covered[1] - g.covered[0], if g.arc_kept { ", arc kept" } else { ", carry kept" }),
        );
        let b = &builds.b;
        format!("| {what} | {class} | {} | {guard} | {} | {} | {} | {} |", col(&b[0]), col(&b[4]), col(&b[1]), col(&b[2]), col(&b[3]))
    });
    println!("| placement | class | S4c2 = (e) + guard | guard: carry / arc | (e) without the guard | S4b | (b) | shortest arc always |");
    println!("|---|---|---|---|---|---|---|---|");
    for r in rows {
        println!("{r}");
    }
}

/// S4c measurement: S4b's frozen drag table (build-S4b.md "Final limits", `s4b_rows`) measured again on the old path,
/// S4b's rule (c761b18), option (e) without the coverage guard (S4c as built, 224f055) and S4c2 (the production path,
/// option (e) with the guard), step / drift per metric, with each row's check on S4b, (e) and S4c2; the positions
/// relaxed, laid again by the shortest arc, levelled; the coarse vertex rows the same way. (Option (b)'s columns are in
/// build-S4c.md; S4c2 removed its drag path, `SeedRule::B` stays for the other measurements.)
/// `cargo test -p wte_core --lib measure_s4c_drag_table -- --ignored --nocapture`.
#[test]
#[ignore = "S4c measurement"]
fn measure_s4c_drag_table() {
    let rows = s4b_rows();
    let cases: Vec<DragCase> = drag_cases().into_iter().filter(|c| rows.iter().any(|r| r.name == c.name)).collect();
    let paths = [S4bPath::Old, S4bPath::S4bRule, S4bPath::OptionE, S4bPath::S4b];
    let runs = par_rows(&cases, |case| paths.map(|path| s4b_drag(case, path, false)));
    println!("| fixture | metric | check | old | S4b | (e) | S4c2 = (e) + guard | holds: S4b / (e) / S4c2 |");
    println!("|---|---|---|---|---|---|---|---|");
    let mut fails: [Vec<String>; 3] = Default::default();
    let holds = |f: &mut [Vec<String>; 3], what: &str, new: [f32; 3], old: f32, chk: Check| -> String {
        let mut out = Vec::new();
        for k in 0..3 {
            let n = f[k].len();
            let _ = check_row(&mut f[k], what, new[k], old, chk);
            out.push(if f[k].len() == n { "yes" } else { "NO" });
        }
        out.join(" / ")
    };
    for (case, [old, b, ob, c]) in cases.iter().zip(&runs) {
        let row = rows.iter().find(|r| r.name == case.name).expect("a row");
        let pick_runs = |m: usize| -> [AngleRun; 4] {
            let get = |r: &S4bRun| [r.centre, r.mean_up, r.left, r.right][m];
            [get(old), get(b), get(ob), get(c)]
        };
        for (m, (what, chk)) in [("centre", row.centre), ("mean up", row.mean), ("-0.8 hw", row.left), ("+0.8 hw", row.right)].into_iter().enumerate() {
            let r = pick_runs(m);
            for (i, kind) in ["step", "drift"].iter().enumerate() {
                let pick = |a: AngleRun| if i == 0 { a.step_max } else { a.drift_max };
                let missing = |a: AngleRun| if a.missing > 0 { format!(" ({} missing)", a.missing) } else { String::new() };
                let name = format!("{} {what} {kind}", case.name);
                let h = holds(&mut fails, &name, [pick(r[1]), pick(r[2]), pick(r[3])], pick(r[0]), chk[i]);
                for k in 1..4 {
                    if r[k].missing > 0 {
                        fails[k - 1].push(format!("{name}: {} positions without a value", r[k].missing));
                    }
                }
                println!(
                    "| {} | {what} {kind} | {:?} | {:.2} | {:.2}{} | {:.2}{} | {:.2}{} | {h} |",
                    case.name,
                    chk[i],
                    pick(r[0]),
                    pick(r[1]),
                    missing(r[1]),
                    pick(r[2]),
                    missing(r[2]),
                    pick(r[3]),
                    missing(r[3])
                );
            }
        }
        let counts = |r: &S4bRun| format!("{} / {} / {} ({:.2})", r.relaxed, r.arc, r.levelled, r.level_max);
        println!("| {} | relaxed / laid again by the arc / levelled (max) | | {} | {} | {} | {} | |", case.name, old.relaxed, counts(b), counts(ob), counts(c));
        println!("| {} | mean x (recorded) | | {} | {} | {} | {} | |", case.name, f2(old.mean_x), f2(b.mean_x), f2(ob.mean_x), f2(c.mean_x));
    }
    println!();
    println!("| coarse vertex fixture | check | old | S4b | (e) | S4c2 = (e) + guard | floor | S4c2 level_deg |");
    println!("|---|---|---|---|---|---|---|---|");
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    for (name, raw, check) in [
        ("icosphere (smooth)", samples::bumpy_sphere(1, 0, 0.0), Check::NoRegression),
        ("faceted icosphere", samples::faceted(&samples::bumpy_sphere(1, 0, 0.0)), Check::NoRegression),
        ("uv_sphere(8, 6) (smooth)", samples::uv_sphere(8, 6, 1.0), Check::NoRegression),
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)), Check::Recorded),
    ] {
        let (oc, ou, _) = coarse_vertex_rows(raw.clone(), towards, None);
        let (bc, bu, _) = coarse_vertex_rows_rule(raw.clone(), towards, true, true, SeedRule::S4b);
        let (xc, xu, _) = coarse_vertex_rows_rule(raw.clone(), towards, true, true, SeedRule::EUnguarded);
        let (cc, cu, cl) = coarse_vertex_rows_rule(raw.clone(), towards, true, true, SeedRule::E);
        let (fc, fu) = coarse_vertex_floor(raw, towards);
        let h0 = holds(&mut fails, &format!("{name} centre row"), [bc, xc, cc], oc, check);
        let h1 = holds(&mut fails, &format!("{name} half way up"), [bu, xu, cu], ou, check);
        println!("| {name} | {check:?} | {oc:.2} / {ou:.2} | {bc:.2} / {bu:.2} | {xc:.2} / {xu:.2} | {cc:.2} / {cu:.2} | {fc:.2} / {fu:.2} | {cl:.2} | holds {h0}; {h1} |");
    }
    println!();
    println!("S4b misses: {:#?}", fails[0]);
    println!("(e) misses: {:#?}", fails[1]);
    println!("S4c2 = (e) + guard misses: {:#?}", fails[2]);
}
/// S4c measurement (the fixer of S4's first frame under an orbited camera with S4c): per row of `FIX_S4_LIMITS` and
/// orbit, the re-based lock's largest turn with S4b's rule, option (b), option (e) without the coverage guard and S4c2
/// (the production path, option (e) with the guard; its limit: the row's or `FIX_S4_RECORDED`'s), and with
/// `WTE_S4C_DETAIL` the per-press detail of the production path.
/// `cargo test -p wte_core --lib measure_s4c_first_frames -- --ignored --nocapture --test-threads=1`.
#[test]
#[ignore = "S4c measurement"]
fn measure_s4c_first_frames() {
    let detail = std::env::var("WTE_S4C_DETAIL").is_ok();
    let cases = drag_cases();
    println!("| fixture | orbit | limits | S4b: centre / mean up | (b) | (e) | S4c2 = (e) + guard |");
    println!("|---|---|---|---|---|---|---|");
    for &(name, strip, lc, lm, _, _) in FIX_S4_LIMITS.iter() {
        let case = cases.iter().find(|c| c.name == name).expect("a drag case");
        let half = if strip { Vec2::new(case.half.x, case.half.x / 8.0) } else { case.half };
        let what = if strip { format!("{name}, 8 : 1 strip") } else { name.to_owned() };
        for turn in [10.0f32, 20.0, 30.0, 45.0] {
            let (lc, lm) = FIX_S4_RECORDED.iter().find(|r| r.0 == name && r.1 == strip && r.2 == turn).map_or((lc, lm), |r| (r.3, r.4));
            let cols: Vec<String> = [SeedRule::S4b, SeedRule::B, SeedRule::EUnguarded, SeedRule::E]
                .into_iter()
                .map(|rule| {
                    if detail && rule == SeedRule::E {
                        println!("{what}, orbit {turn}, S4c:");
                    }
                    let (w, _, _) = with_rule(rule, || first_frame_turns_detail(case, half, turn, detail && rule == SeedRule::E));
                    format!("{:.3} / {:.3}{}", w[1][0], w[1][1], if w[1][0] > lc || w[1][1] > lm { " (over)" } else { "" })
                })
                .collect();
            println!("| {what} | {turn} | {lc} / {lm} | {} |", cols.join(" | "));
        }
    }
}

/// Fixer of S4c measurement (numbers for the main session's choice on check-S4c finding 1; no production path):
/// (1) the fixer of S4's first frame after an orbit (the rows of `FIX_S4_LIMITS`, every fourth press) with the re-based
/// lock as built (S4c) and with that lock corrected by a trial build: the first frame laid, the picture's mean up turn on
/// the new screen measured as the test measures it, the lock turned back by it on the screen and the first frame laid
/// again (once, twice): what an iterative first-frame correction would reach, at one or two more parameterizations per
/// press. (2) The cube corner positions S4c lays again (and position 27, clamped and kept): per build (S4c, S4b's rule)
/// whether the picture's points at -+0.8 hw are on the laid surface, `covered`, `lost_cut`, seams, flipped.
/// `cargo test -p wte_core --lib measure_fix4c_first_frame_correction -- --ignored --nocapture`.
#[test]
#[ignore = "fixer of S4c measurement"]
fn measure_fix4c_first_frame_correction() {
    let src = cells();
    let cases = drag_cases();
    let rows: Vec<(usize, f32)> = (0..FIX_S4_LIMITS.len()).flat_map(|r| [10.0f32, 20.0, 30.0, 45.0].map(|t| (r, t))).collect();
    let lines = par_rows(&rows, |&(row, turn)| {
        let (name, strip, lc, lm, _, _) = FIX_S4_LIMITS[row];
        let case = cases.iter().find(|c| c.name == name).expect("a drag case");
        let half = if strip { Vec2::new(case.half.x, case.half.x / 8.0) } else { case.half };
        let what = if strip { format!("{name}, 8 : 1 strip") } else { name.to_owned() };
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let m = half.x.min(half.y);
        let cam_b = orbited(&case.cam, turn);
        // Per iteration (0 = S4c's re-based lock, 1 and 2 = corrected) the largest turn (centre, mean up), and how many
        // presses the correction made worse (mean up).
        let mut worst = [[0.0f32; 2]; 3];
        let mut worse = [0usize; 2];
        let mut n = 0;
        for k in (0..hits.len()).step_by(4) {
            let (start, _) = steady_start(&model, &case.cam, &hits[k].0, half, WrapOptions::default());
            let placed = viewed(start, hits[k].0.dir);
            let Some(w0) = model.param(&src, &placed) else { continue };
            let ray_b = cam_b.ray_through(start.origin, 10.0);
            if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
                continue;
            }
            let Some(before) = look_on(&model, &w0, half, &cam_b) else { continue };
            n += 1;
            let mut lock = rebased_lock(&placed, Some(&w0), ray_b.dir, &cam_b);
            let mut last = None;
            for (it, w) in worst.iter_mut().enumerate() {
                let Some(moved) = steady_frame_at(&model, &cam_b, &placed, lock, &ray_b, m) else { break };
                let Some(w1) = model.param(&src, &viewed(moved, ray_b.dir)) else { break };
                let Some(after) = look_on(&model, &w1, half, &cam_b) else { break };
                let d = [wrap_deg(after.0 - before.0), wrap_deg(after.1 - before.1)];
                w[0] = w[0].max(d[0].abs());
                w[1] = w[1].max(d[1].abs());
                if let (Some(prev), true) = (last, it > 0) {
                    worse[it - 1] += usize::from(d[1].abs() > prev + 1e-3);
                }
                last = Some(d[1].abs());
                // The lock turned back on the screen by the picture's mean up turn (degrees clockwise from screen up).
                let a = lock.0.dot(cam_b.right).atan2(lock.0.dot(cam_b.up)) - d[1].to_radians();
                lock = (cam_b.right * a.sin() + cam_b.up * a.cos(), lock.1);
            }
        }
        let cell = |w: [f32; 2]| format!("{:.3} / {:.3}{}", w[0], w[1], if w[0] > lc || w[1] > lm { " (over)" } else { "" });
        format!("| {what} | {turn} | {lc} / {lm} | {} | {} ({} worse) | {} ({} worse) | {n} |", cell(worst[0]), cell(worst[1]), worse[0], cell(worst[2]), worse[1])
    });
    println!("| fixture | orbit | limits | S4c re-based | corrected once | corrected twice | presses |");
    println!("|---|---|---|---|---|---|---|");
    for l in lines {
        println!("{l}");
    }
    // (2) The cube corner's positions laid again by S4c (19, 20, 21, 26) and position 27 (clamped, kept).
    let case = drag_cases().into_iter().find(|c| c.name == "seam_cube(1.5) round a corner").expect("the corner case");
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
    let m = case.half.x.min(case.half.y);
    let hh = case.half.y;
    println!();
    println!("| corner position | build | arc | level_deg | -0.8 hw | +0.8 hw | covered | lost_cut | seams | flipped |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for k in [19usize, 20, 21, 26, 27] {
        let (ray, _) = &hits[k];
        let p = viewed(steady_frame_at(&model, &case.cam, &start, lock, ray, m).expect("a frame"), ray.dir);
        for (label, rule) in [("S4c2 = (e) + guard", SeedRule::E), ("(e)", SeedRule::EUnguarded), ("S4b's rule", SeedRule::S4b)] {
            let Some(w) = with_rule(rule, || model.param(&src, &p)) else { continue };
            let at = |x: f32| surface_angle(&model.mesh, &w, hh, Vec2::new(x, 0.0), &case.cam).map_or("none".to_owned(), |a| format!("{a:.2}"));
            let st = w.stats_for(&p);
            let i = w.steady_info();
            println!("| {k} | {label} | {} | {:+.2}{} | {} | {} | {:.4} | {:.4} | {} | {} |", i.arc_seed, i.level_deg, if i.level_clamped { " (clamped)" } else { "" }, at(-0.8 * case.half.x), at(0.8 * case.half.x), st.covered, st.lost_cut, st.seams, st.flipped);
        }
    }
}

// ----- S4c2 (the main session's decision on check-S4c's open items): the coverage guard on option (e) -----

/// One placement of `steady_s4c2_the_coverage_guard_keeps_the_build_that_covers_more`: the placement, whether the shortest
/// arc's build is expected, and the drag's camera and picture half size for its far points (the cube corner).
type GuardCase = (S4cPlacement, bool, Option<(Cam, Vec2)>);

/// `steady_s4c2_the_coverage_guard_keeps_the_build_that_covers_more` (S4c2, the main session's decision of 2026-12-02 on
/// check-S4c item ii): where the carried layout's levelling clamps and the shortest arc's build leaves the mean up
/// nearer the lock's, that build is kept only when it covers the picture's footprint at least as much (a tie: the
/// arc's). Round the cube corner (E0's drag) option (e) without the guard lays the picture again at positions 19, 20,
/// 21 and 26; at 19, 20 and 26 it cuts off a part of the picture (19, 20: about 7 %; 26: its point at -0.8 hw), and the
/// guard keeps the carried build (S4b's), which covers the picture at least as much as the build laid again (`covered`
/// at the placement's size, as the sweeps measure it) and has both far points on the surface; at 21 both cover the
/// footprint fully (a tie, their f64 sums 1.1e-16 apart) and the shortest arc's build is kept. On the noisy field's
/// (0, -4) and (4, -4) the shortest arc's build covers as much (1.00) and is kept: the mean up within 0.01 degree of the
/// lock's. Each placement is checked by `s4c_class` (the guard's record against the builds) and printed.
#[test]
fn steady_s4c2_the_coverage_guard_keeps_the_build_that_covers_more() {
    // Smooth over facets: this checks S4c's path (the fallback where no smooth surface lays the picture).
    with_surface("off", false, || {
        let src = cells();
        let corner = drag_cases().into_iter().find(|c| c.name == "seam_cube(1.5) round a corner").expect("the corner drag");
        let mut placements: Vec<GuardCase> = s4c_corner_placements(&[19, 20, 21, 26]).into_iter().map(|pl| {
            let arc = pl.0.ends_with("position 21");
            (pl, arc, Some((corner.cam, corner.half)))
        }).collect();
        let (model, v, cases) = noisy_field_cases();
        let model = std::sync::Arc::new(model);
        for ((x, y), p) in cases {
            if y == -4.0 && x >= 0.0 {
                placements.push(((format!("noisy field ({x}, {y})"), model.clone(), Projector { steady: true, lock_view: Some(v), ..p }), true, None));
            }
        }
        let mut fails = Vec::new();
        for ((what, model, p), arc_expected, far) in &placements {
            let set = s4c_builds(model, &src, p);
            let class = match s4c_class(what, p, &set) {
                Ok(c) => c,
                Err(e) => {
                    fails.push(e);
                    continue;
                }
            };
            let [(Some(prod), prod_rec), _, _, _, (Some(e), _)] = &set.b else { unreachable!("s4c_class checked the builds") };
            let (cp, ce) = (prod.stats_for(p).covered, e.stats_for(p).covered);
            let g = set.guard.expect("a clamped placement compares two builds");
            println!(
                "{what}: {class:?}; guard: left {:.2} / {:.2} deg, footprint covered {:.6} / {:.6} (carry / arc, arc - carry {:+.3e}); covered at the placement's size {cp:.4} (kept) / {ce:.4} ((e) without the guard)",
                g.residual[0].to_degrees(),
                g.residual[1].to_degrees(),
                g.covered[0],
                g.covered[1],
                g.covered[1] - g.covered[0]
            );
            if *arc_expected {
                // The noisy field's mean up is levelled in full; the cube corner's build laid again is clamped too (8.88
                // degrees left against the carry's 16.75).
                let levelled = far.is_some() || s4c_left(prod_rec).to_degrees() <= 0.01;
                if class != S4cClass::ArcRelaxed || cp < 0.9999 || (far.is_some() && g.covered[1] != g.covered[0]) || !levelled {
                    fails.push(format!("{what}: expected laid again with covered 1.00 and the mean up levelled: {class:?}, covered {cp}, left {:.4} deg", s4c_left(prod_rec).to_degrees()));
                }
            } else if class != S4cClass::ClampedCovered || cp < ce {
                fails.push(format!("{what}: expected the carry kept by the guard and covering at least as much: {class:?}, covered {cp} / {ce}"));
            }
            if let Some((cam, half)) = far {
                for x in [-0.8f32, 0.8] {
                    if surface_angle(&model.mesh, prod, half.y, Vec2::new(x * half.x, 0.0), cam).is_none() {
                        fails.push(format!("{what}: the picture's point at {x} hw is off the surface"));
                    }
                }
            }
        }
        assert!(fails.is_empty(), "{fails:#?}");
    });
}

/// S4c2 measurement (the guard's measure, build-S4c2.md): for every placement of `s4c_placements(1)` (and the cube
/// corner's drag) whose carried layout clamps and is compared with the shortest arc's build, the footprint's covered
/// share (the guard's bucketed measure, carry / arc) and the picture's `covered` as the sweeps measure it, carry / arc,
/// at the placement's size and at the sizes x 0.80 .. 1.25 that share its reach bucket (a fresh build of S4b's rule at
/// that size has the same bucketed reach): what a guard on the picture's own rectangle would decide at each size of one
/// bucket, where a reused parameterization must equal a fresh one.
/// `cargo test -p wte_core --lib measure_s4c2_guard_measure -- --ignored --nocapture`.
#[test]
#[ignore = "S4c2 measurement"]
fn measure_s4c2_guard_measure() {
    let src = cells();
    let placements = s4c_placements(1);
    let rows = par_rows(&placements, |(what, model, p)| {
        let set = s4c_builds(model, &src, p);
        let g = set.guard?;
        let [(Some(prod), _), (Some(carry), _), _, _, (Some(e), _)] = &set.b else { return None };
        let arc = if e.steady_info().arc_seed { e } else { return Some(format!("| {what} | the shortest arc leaves no less (carry kept by (e) too) | {g:?} | | |")) };
        let mut sizes = Vec::new();
        for f in [0.80f32, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2, 1.25] {
            let q = Projector { half_size: p.half_size * f, ..*p };
            let same = with_rule(SeedRule::S4b, || model.param(&src, &q)).is_some_and(|w| testkit::reach(&w) == testkit::reach(carry));
            if !same {
                continue;
            }
            let (cc, ca) = (carry.stats_for(&q).covered, arc.stats_for(&q).covered);
            sizes.push(format!("x{f:.2}: {cc:.4} / {ca:.4} ({})", if ca >= cc { "arc" } else { "carry" }));
        }
        Some(format!(
            "| {what} | {} | {:.6} / {:.6} (arc - carry {:+.3e}: {}) | {} |",
            if prod.steady_info().arc_seed { "laid again" } else { "carry kept" },
            g.covered[0],
            g.covered[1],
            g.covered[1] - g.covered[0],
            if g.covered[1] >= g.covered[0] { "arc" } else { "carry" },
            sizes.join("; ")
        ))
    });
    println!("| placement | S4c2 | footprint covered carry / arc (guard) | picture covered carry / arc per size of the bucket (a picture guard's choice) |");
    println!("|---|---|---|---|");
    for r in rows.into_iter().flatten() {
        println!("{r}");
    }
}

// ----- Smooth over facets (2026-12-03): a steady picture laid on the smooth surface fitted round it -----

/// Runs `f` with the smooth-surface knobs `mode` on this thread (reset afterwards): `off` S4c's path (no smooth
/// surface), `px` the production path, `pxa` the smooth surface also over an exact developable seed, `pxn` the smooth
/// surface without levelling; `old`: S4b's levelling window for it.
pub(crate) fn with_surface<R>(mode: &str, old: bool, f: impl FnOnce() -> R) -> R {
    let was = (base::smooth_knob::proxy_off(), base::smooth_knob::keep_exact_off(), base::level_knob::off(), base::smooth_knob::old_window());
    base::smooth_knob::set_proxy_off(mode == "off");
    base::smooth_knob::set_keep_exact_off(mode == "pxa");
    base::level_knob::set_off(mode == "pxn");
    base::smooth_knob::set_old_window(old);
    let r = f();
    base::smooth_knob::set_proxy_off(was.0);
    base::smooth_knob::set_keep_exact_off(was.1);
    base::level_knob::set_off(was.2);
    base::smooth_knob::set_old_window(was.3);
    r
}

/// The smooth surface against S4c's path over E0's seven drags and the developable drags (48 positions each): the
/// frame, the centre, the far points, the windowed mean up and the whole picture's turn on the screen (step / drift in
/// degrees), the largest per-point jump between two positions (over hw); per position the centre and mean up.
/// `WTE_SMOOTH_CASES` = `e0` / `dev` (default: both); `WTE_SMOOTH_VARIANTS` = comma-separated `mode[:old]`
/// (`with_surface`; default `off,px`).
#[test]
#[ignore = "smooth over facets measurement"]
fn measure_smooth_surface_drags() {
    let which = std::env::var("WTE_SMOOTH_CASES").unwrap_or_default();
    let cases: Vec<DragCase> = match which.as_str() {
        "dev" => developable_drag_cases(),
        "e0" => drag_cases(),
        _ => drag_cases().into_iter().chain(developable_drag_cases()).collect(),
    };
    let variants: Vec<(String, bool)> = std::env::var("WTE_SMOOTH_VARIANTS")
        .unwrap_or_else(|_| "off,px".into())
        .split(',')
        .map(|s| {
            let f: Vec<&str> = s.split(':').collect();
            (f[0].to_string(), f.get(1).is_some_and(|m| *m == "old"))
        })
        .collect();
    let jobs: Vec<(usize, usize)> = (0..cases.len()).flat_map(|c| (0..variants.len()).map(move |v| (c, v))).collect();
    let runs = par_rows(&jobs, |&(c, v)| {
        let (mode, old) = &variants[v];
        with_surface(mode, *old, || s4b_drag(&cases[c], S4bPath::S4b, false))
    });
    println!("| fixture | path | frame | centre | -0.8 hw | +0.8 hw | mean up | whole picture | jump / hw | relaxed | levelled (max) |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for ((c, v), run) in jobs.iter().zip(&runs) {
        println!(
            "| {} | {}{} | {} | {} | {} | {} | {} | {} | {:.3} | {} | {} ({:.2}) |",
            cases[*c].name,
            variants[*v].0,
            if variants[*v].1 { ":old" } else { "" },
            f2(run.frame),
            f2(run.centre),
            f2(run.left),
            f2(run.right),
            f2(run.mean_up),
            f2(run.affine),
            run.jump,
            run.relaxed,
            run.levelled,
            run.level_max
        );
    }
    for ((c, v), run) in jobs.iter().zip(&runs) {
        let cols: Vec<String> = run.detail.iter().map(|d| format!("{}{:.1}/{:.1}/L{:.1}", if d.0 { "r" } else { "e" }, d.2.unwrap_or(f32::NAN), d.3.unwrap_or(f32::NAN), d.1)).collect();
        println!("{} / {}: {}", cases[*c].name, variants[*v].0, cols.join(" "));
    }
}

/// Smooth over facets: a picture on WA1's cylinder (64 segments, away from the seam) against the true development (WA1's
/// comparison) for several widths: legacy, steady, steady with the smooth surface also over the exact seed, steady
/// without the smooth surface.
#[test]
#[ignore = "smooth over facets measurement"]
fn measure_proxy_cylinder_truth() {
    let src = cells();
    let model = Model::new(samples::cylinder(SEG, 1.0, 2.0), SIDE);
    let (pos, n, along0) = cylinder_anchor(Some(20), 0.1);
    for hw in [0.4f32, 0.6, 0.9, 1.3] {
        let half = Vec2::new(hw, 0.3);
        for (what, st, mode) in [("legacy", false, "off"), ("steady", true, "px"), ("steady, surface always", true, "pxa"), ("steady, no surface", true, "off")] {
            let p = wrapped(pos, n, Vec3::Y, half);
            let p = if st { steady(p) } else { p };
            let (param, surf) = with_surface(mode, false, || (model.param(&src, &p).expect("a parameterization"), crate::wrap_param::proxy_record::take()));
            let image = &model.bake(&param, &src, &p, BakeQuality::Full)[0];
            let errors = compare_cylinder(&model, image, &src, &p, along0, 0.1);
            println!("hw {hw}: {what}: share {:.5}, smooth surface {}, fit {surf:?}, {errors:?}", errors.share(), param.steady_info().smooth_surface);
        }
    }
}

/// Smooth over facets diagnostics: per drag position of one drag case (`WTE_DIAG_CASE`, index into `drag_cases` then
/// `developable_drag_cases`; mode `WTE_DIAG_MODE`, `with_surface`'s) the layout's statistics and the surface's fit
/// (steep share, slope, vertices, bend).
#[test]
#[ignore = "diagnostics"]
fn diag_smooth_drag_positions() {
    let cases: Vec<DragCase> = drag_cases().into_iter().chain(developable_drag_cases()).collect();
    let case = &cases[std::env::var("WTE_DIAG_CASE").ok().and_then(|c| c.parse().ok()).unwrap_or(0)];
    let mode = std::env::var("WTE_DIAG_MODE").unwrap_or_else(|_| "px".into());
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let half = case.half;
    let m = half.x.abs().min(half.y.abs());
    let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, half, WrapOptions::default());
    let src = cells();
    let only: Option<usize> = std::env::var("WTE_DIAG_POS").ok().and_then(|c| c.parse().ok());
    for (i, (ray, _)) in hits.iter().enumerate() {
        if only.is_some_and(|o| o != i) {
            continue;
        }
        let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
        let q = viewed(p, ray.dir);
        let (w, px) = with_surface(&mode, false, || (model.param(&src, &q), crate::wrap_param::proxy_record::take()));
        let Some(w) = w else {
            println!("{i}: none");
            continue;
        };
        let s = w.stats();
        let si = w.steady_info();
        let (mu, _) = mean_angles(&model.mesh, &w, half, &case.cam);
        println!(
            "{i:2}: o {:?} relaxed {} seams {} {:?} flipped {} stretch {:.3} cg {} covered {:.3} level {:.2} centre {:.1} mean {:.1} surface {} {:?}",
            p.origin.to_array().map(|x| (x * 1000.0).round() / 1000.0),
            s.relaxed,
            s.seams,
            s.seams_by_rule,
            s.flipped,
            s.stretch,
            s.cg_iters,
            s.covered,
            si.level_deg,
            surface_angle(&model.mesh, &w, half.y.abs(), Vec2::ZERO, &case.cam).unwrap_or(f32::NAN),
            mu.unwrap_or(f32::NAN),
            si.smooth_surface,
            px.map(|x| ((x.0 * 1000.0).round() / 1000.0, (x.1 * 100.0).round() / 100.0, x.2, (x.3 * 1000.0).round() / 1000.0))
        );
    }
}

/// Smooth over facets: the first frame of a drag pressed again under an orbited camera (as
/// `first_frame_turns_detail`): the largest turn on the new screen of the picture's up at the centre, its mean up and
/// the whole picture's turn (`affine_turn`), degrees, with the re-based lock and with the frame's-up lock, and the
/// presses measured (a press counts where both locks lay a first frame).
fn first_frame_turns6(case: &DragCase, half: Vec2, turn: f32) -> ([f32; 3], [f32; 3], usize) {
    let src = cells();
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let m = half.x.min(half.y);
    let cam_b = orbited(&case.cam, turn);
    let mut worst = [[0.0f32; 3]; 2];
    let mut n = 0;
    let whole = |w: &WrapParam| affine_turn(&picture_points(&model.mesh, w, half, &cam_b), half);
    for k in (0..hits.len()).step_by(4) {
        let (start, _) = steady_start(&model, &case.cam, &hits[k].0, half, WrapOptions::default());
        let placed = viewed(start, hits[k].0.dir);
        let Some(w0) = model.param(&src, &placed) else { continue };
        let ray_b = cam_b.ray_through(start.origin, 10.0);
        if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
            continue;
        }
        let (Some(before), Some(b2)) = (look_on(&model, &w0, half, &cam_b), whole(&w0)) else { continue };
        let locks = [rebased_lock(&placed, Some(&w0), ray_b.dir, &cam_b), lock_of(&placed, ray_b.dir, &cam_b)];
        let mut got = [[0.0f32; 3]; 2];
        let mut ok = true;
        for (i, lock) in locks.into_iter().enumerate() {
            let Some(moved) = steady_frame_at(&model, &cam_b, &placed, lock, &ray_b, m) else { ok = false; break };
            let Some(w1) = model.param(&src, &viewed(moved, ray_b.dir)) else { ok = false; break };
            let (Some(after), Some(a2)) = (look_on(&model, &w1, half, &cam_b), whole(&w1)) else { ok = false; break };
            got[i] = [wrap_deg(after.0 - before.0).abs(), wrap_deg(after.1 - before.1).abs(), wrap_deg(a2 - b2).abs()];
        }
        if !ok {
            continue;
        }
        n += 1;
        for i in 0..2 {
            for j in 0..3 {
                worst[i][j] = worst[i][j].max(got[i][j]);
            }
        }
    }
    (worst[0], worst[1], n)
}

/// Smooth over facets: `first_frame_turns6` over `FIX_S4_LIMITS`' rows and four orbits, S4c's path against the smooth
/// surface.
#[test]
#[ignore = "smooth over facets measurement"]
fn measure_proxy_first_frames() {
    let cases = drag_cases();
    let jobs: Vec<(usize, f32, &str)> = (0..FIX_S4_LIMITS.len()).flat_map(|r| [10.0f32, 20.0, 30.0, 45.0].into_iter().flat_map(move |t| ["off", "px"].into_iter().map(move |m| (r, t, m)))).collect();
    let rows = par_rows(&jobs, |&(r, turn, mode)| {
        let (name, strip, ..) = FIX_S4_LIMITS[r];
        let case = cases.iter().find(|c| c.name == name).expect("a drag case");
        let half = if strip { Vec2::new(case.half.x, case.half.x / 8.0) } else { case.half };
        with_surface(mode, false, || first_frame_turns6(case, half, turn))
    });
    println!("| fixture | orbit | path | re-based: centre / mean up / whole picture | frame's up: centre / mean up / whole picture | presses |");
    println!("|---|---|---|---|---|---|");
    for (&(r, turn, mode), (w, o, n)) in jobs.iter().zip(&rows) {
        let (name, strip, ..) = FIX_S4_LIMITS[r];
        println!("| {name}{} | {turn} | {mode} | {:.2} / {:.2} / {:.2} | {:.2} / {:.2} / {:.2} | {n} |", if strip { ", 8 : 1 strip" } else { "" }, w[0], w[1], w[2], o[0], o[1], o[2]);
    }
}

/// Smooth over facets diagnostics: per press of `first_frame_turns6` (`WTE_DIAG_CASE` index into `FIX_S4_LIMITS`,
/// `WTE_DIAG_TURN` the orbit) the laid build and the first frame: smooth surface, level, the surface's fit and the turns.
#[test]
#[ignore = "diagnostics"]
fn diag_proxy_first_frames() {
    let cases = drag_cases();
    let r: usize = std::env::var("WTE_DIAG_CASE").ok().and_then(|c| c.parse().ok()).unwrap_or(0);
    let turn: f32 = std::env::var("WTE_DIAG_TURN").ok().and_then(|c| c.parse().ok()).unwrap_or(45.0);
    let (name, strip, ..) = FIX_S4_LIMITS[r];
    let case = cases.iter().find(|c| c.name == name).expect("a drag case");
    let half = if strip { Vec2::new(case.half.x, case.half.x / 8.0) } else { case.half };
    let src = cells();
    let model = Model::new(case.raw.clone(), 256);
    let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
    let m = half.x.min(half.y);
    let cam_b = orbited(&case.cam, turn);
    let whole = |w: &WrapParam| affine_turn(&picture_points(&model.mesh, w, half, &cam_b), half);
    for k in (0..hits.len()).step_by(4) {
        let (start, _) = steady_start(&model, &case.cam, &hits[k].0, half, WrapOptions::default());
        let placed = viewed(start, hits[k].0.dir);
        let w0 = model.param(&src, &placed);
        let f0 = crate::wrap_param::proxy_record::take();
        let Some(w0) = w0 else { continue };
        let ray_b = cam_b.ray_through(start.origin, 10.0);
        if cast(&model, &ray_b).is_none_or(|h| h.position.distance(start.origin) > 0.05 * m) {
            continue;
        }
        let lock = rebased_lock(&placed, Some(&w0), ray_b.dir, &cam_b);
        let Some(moved) = steady_frame_at(&model, &cam_b, &placed, lock, &ray_b, m) else { continue };
        let w1 = model.param(&src, &viewed(moved, ray_b.dir));
        let f1 = crate::wrap_param::proxy_record::take();
        let Some(w1) = w1 else { continue };
        let i0 = w0.steady_info();
        let i1 = w1.steady_info();
        println!(
            "press {k}: laid surface {} level {:+.2} fit {f0:?} | first surface {} level {:+.2} fit {f1:?} | centre {:?} -> {:?} whole {:?} -> {:?} | origin moved {:.4} out turned {:.2}",
            i0.smooth_surface,
            i0.level_deg,
            i1.smooth_surface,
            i1.level_deg,
            look_on(&model, &w0, half, &cam_b),
            look_on(&model, &w1, half, &cam_b),
            whole(&w0),
            whole(&w1),
            moved.origin.distance(placed.origin),
            moved.axes().2.angle_between(placed.axes().2).to_degrees()
        );
    }
}

// ----- Smooth over facets: its own checks (2026-12-03) -----

/// Smooth over facets (the user's diagnosis, 2026-12-03: the sticker snapped where the point under it crossed a facet
/// edge or a vertex): 200 positions 1e-3 hw apart on a screen line through a vertex of the faceted icosphere of level 3
/// and of the faceted 8 x 6 ball, and through a vertex of the rough field (the whole new path: probe, lock, the ray as
/// the view): between two positions no point of the 9 x 5 picture grid moves by more than `CONTINUITY_LIMITS`' jump
/// beyond the grid's mean move, and the whole picture and the windowed mean up turn by at most its turn; the jump and
/// the whole picture's step are at most a fifth of S4c's path's on the same rays (`off`, printed).
#[test]
fn smooth_surface_is_continuous_through_a_vertex() {
    /// Name, jump (hw), turn (degrees): measured x 1.15 rounded up (the jump to 0.001 hw, at least 0.001; the turn to
    /// 0.01 degree, at least 0.05). Measured (2026-12-03): the icosphere 0.00007 hw, 0.00 / 0.00 degree; the 8 x 6 ball
    /// 0.00591 hw, whole picture 0.244, mean up 0.209 (unlevelled 0.00343 hw, 0.01 / 0.04: the levelling's samples take
    /// the up of the facet they lie on, which changes where one crosses a facet edge; S4c's path 0.146 hw, 2.59 / 0.83);
    /// the rough field 0.00020 hw, 0.00 / 0.00.
    const CONTINUITY_LIMITS: [(&str, f32, f32); 3] = [("faceted icosphere level 3", 0.001, 0.05), ("faceted uv_sphere(8, 6)", 0.007, 0.29), ("rough_field(24, 0.35, 7)", 0.001, 0.05)];
    let towards = Vec3::new(0.2, 0.3, 1.0).normalize();
    let mut cases: Vec<(&str, Model, Cam, Vec3, Vec2)> = Vec::new();
    for (name, raw) in [("faceted icosphere level 3", samples::faceted(&samples::bumpy_sphere(3, 0, 0.0))), ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)))] {
        let v = raw.triangles.iter().flat_map(|t| t.positions).max_by(|a, b| a.normalize().dot(towards).total_cmp(&b.normalize().dot(towards))).unwrap();
        cases.push((name, Model::new(raw, 256), Cam::looking(-v.normalize(), Vec3::Y), v, Vec2::new(0.4, 0.3)));
    }
    cases.push(("rough_field(24, 0.35, 7)", Model::new(rough_field(24, 0.35, 7), 256), Cam::looking(Vec3::NEG_Z, Vec3::Y), Vec3::new(1.0, 1.0, 0.0), Vec2::new(2.0, 1.5)));
    let mut fails = Vec::new();
    for (name, model, cam, through, half) in &cases {
        let rays = continuity_rays(model, cam, *through, half.x);
        let runs = par_rows(&["px", "off"], |m| with_surface(m, false, || s4b_drag_run(model, cam, &rays, *half, S4bPath::S4b, false)));
        let (px, off) = (&runs[0], &runs[1]);
        println!(
            "{name}: smooth surface: whole picture {}, mean up {}, jump {:.5} hw, relaxed {}; S4c's path: whole picture {}, mean up {}, jump {:.5} hw, relaxed {}",
            f2(px.affine),
            f2(px.mean_up),
            px.jump,
            px.relaxed,
            f2(off.affine),
            f2(off.mean_up),
            off.jump,
            off.relaxed
        );
        if px.affine.missing > 0 || px.mean_up.missing > 0 || px.relaxed > 0 {
            fails.push(format!("{name}: {} / {} positions without a value, {} relaxed (not the smooth surface)", px.affine.missing, px.mean_up.missing, px.relaxed));
        }
        let (jump, turn) = CONTINUITY_LIMITS.iter().find(|l| l.0 == *name).map_or((0.0, 0.0), |l| (l.1, l.2));
        if px.jump > jump || px.affine.step_max > turn || px.mean_up.step_max > turn {
            fails.push(format!("{name}: a step of {:.5} hw, the whole picture {:.4} / the mean up {:.4} degrees (limits {jump} / {turn})", px.jump, px.affine.step_max, px.mean_up.step_max));
        }
        if px.jump > 0.2 * off.jump || px.affine.step_max > 0.2 * off.affine.step_max.max(0.05) {
            fails.push(format!("{name}: a step of {:.5} hw / {:.4} degrees, not 5 x under S4c's {:.5} / {:.4}", px.jump, px.affine.step_max, off.jump, off.affine.step_max));
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Smooth over facets keeps the front's exact seed on a developable surface (`wrap_proxy::DEVELOPABLE_BEND`): over the
/// drags of `developable_drag_cases` (faceted cylinders of 8 and 12 sides, a smooth one) the production path's numbers
/// (mean up, whole picture, far points: step and drift; jump) are S4c's path's within 10 % + 0.05 degree (0.005 hw), and
/// no position is laid by the smooth surface where S4c's path lays an exact seed.
#[test]
fn smooth_surface_keeps_exact_developable_seeds() {
    let src = cells();
    let cases = developable_drag_cases();
    let runs = par_rows(&cases, |c| (with_surface("px", false, || s4b_drag(c, S4bPath::S4b, false)), with_surface("off", false, || s4b_drag(c, S4bPath::S4b, false))));
    let mut fails = Vec::new();
    for (case, (px, off)) in cases.iter().zip(&runs) {
        println!(
            "{}: mean up {} (S4c {}), whole picture {} ({}), -0.8 hw {} ({}), +0.8 hw {} ({}), jump {:.4} ({:.4}), relaxed {} ({})",
            case.name,
            f2(px.mean_up),
            f2(off.mean_up),
            f2(px.affine),
            f2(off.affine),
            f2(px.left),
            f2(off.left),
            f2(px.right),
            f2(off.right),
            px.jump,
            off.jump,
            px.relaxed,
            off.relaxed
        );
        for (what, a, b) in [("mean up", px.mean_up, off.mean_up), ("whole picture", px.affine, off.affine), ("-0.8 hw", px.left, off.left), ("+0.8 hw", px.right, off.right)] {
            if a.step_max > 1.1 * b.step_max + 0.05 || a.drift_max > 1.1 * b.drift_max + 0.05 || a.missing > b.missing {
                fails.push(format!("{}: {what} {} against S4c's {}", case.name, f2(a), f2(b)));
            }
        }
        if px.jump > 1.1 * off.jump + 0.005 {
            fails.push(format!("{}: jump {} against S4c's {}", case.name, px.jump, off.jump));
        }
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        for (k, (ray, _)) in hits.iter().enumerate().step_by(4) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let p = viewed(p, ray.dir);
            let a = model.param(&src, &p);
            let rec = crate::wrap_param::proxy_record::take();
            let (Some(a), Some(b)) = (a, with_surface("off", false, || model.param(&src, &p))) else { continue };
            if !b.stats().relaxed && b.steady_info().level_deg == 0.0 && (a.steady_info().smooth_surface || layout_print(&a) != layout_print(&b)) {
                fails.push(format!("{} position {k}: S4c's exact seed not kept (fit {rec:?})", case.name));
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Smooth over facets is not used where the surface round the picture has a sharp feature or turns too steep within the
/// picture: across an edge and round a corner of `seam_cube(1.5)` (E0's drags; facets steep against the smooth surface
/// over more than `STEEP_SHARE` of the area round the picture, or a flat face's exact seed) and a picture wrapped far
/// round the smooth ball (`MAX_SLOPE`) every build is S4c's (bit for bit, `smooth_surface` false). The faceted ball and
/// the rough field take the smooth surface at every position of E0's drags (every third one checked).
#[test]
fn smooth_surface_falls_back_at_sharp_features() {
    let src = cells();
    let mut fails = Vec::new();
    for case in drag_cases() {
        let sharp = case.name.starts_with("seam_cube");
        if !(sharp || matches!(case.name, "faceted uv_sphere(8, 6)" | "rough_field(24, 0.35, 7)")) {
            continue;
        }
        let model = Model::new(case.raw.clone(), 256);
        let hits = drag_line(&|r| cast(&model, r), &case.cam, case.from, case.to, 48);
        let (start, lock) = steady_start(&model, &case.cam, &hits[0].0, case.half, WrapOptions::default());
        let m = case.half.x.min(case.half.y);
        let (mut smooth, mut n) = (0, 0);
        for (k, (ray, _)) in hits.iter().enumerate().step_by(3) {
            let Some(p) = steady_frame_at(&model, &case.cam, &start, lock, ray, m) else { continue };
            let p = viewed(p, ray.dir);
            let Some(w) = model.param(&src, &p) else { continue };
            n += 1;
            smooth += usize::from(w.steady_info().smooth_surface);
            if sharp {
                let b = with_surface("off", false, || model.param(&src, &p)).expect("S4c's build");
                if w.steady_info().smooth_surface || steady_fingerprint(&w) != steady_fingerprint(&b) {
                    fails.push(format!("{} position {k}: not S4c's build", case.name));
                }
            }
        }
        println!("{}: {smooth} of {n} positions laid by the smooth surface", case.name);
        if !sharp && smooth != n {
            fails.push(format!("{}: {smooth} of {n} positions laid by the smooth surface", case.name));
        }
    }
    // A picture of 2.4 x 1.8 on the unit ball: the smooth surface's slope at its corners is beyond MAX_SLOPE.
    let model = Model::new(samples::uv_sphere(64, 32, 1.0), 256);
    let dir = Vec3::new(0.3, 0.5, 0.8).normalize();
    for half in [Vec2::new(1.2, 0.9), Vec2::new(0.4, 0.3)] {
        let p = steady(wrapped(dir, dir, Vec3::Y, half));
        let w = model.param(&src, &p).expect("a parameterization");
        let rec = crate::wrap_param::proxy_record::take();
        println!("uv_sphere(64, 32), half {half:?}: smooth surface {}, fit {rec:?}", w.steady_info().smooth_surface);
        let big = half.x > 1.0;
        if w.steady_info().smooth_surface == big {
            fails.push(format!("uv_sphere(64, 32), half {half:?}: smooth surface {}", w.steady_info().smooth_surface));
        }
        if big {
            let b = with_surface("off", false, || model.param(&src, &p)).expect("S4c's build");
            if steady_fingerprint(&w) != steady_fingerprint(&b) {
                fails.push("the big picture on the ball: not S4c's build".to_owned());
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Smooth over facets orients every facet by its neighbours from the anchor facet (`wrap_proxy::orientation`): the
/// faceted 8 x 6 ball and the rough field with every triangle wound the other way round, and with every third one,
/// lay the picture where the consistently wound mesh does (the surface points of a 16 x 16 grid of picture points within
/// 0.001 hw of each other, none on one side only), Jump small gaps off and on.
#[test]
fn smooth_surface_ignores_the_winding() {
    let src = cells();
    let ball_dir = Vec3::new(0.2, 0.3, 1.0).normalize();
    let rough = rough_field(24, 0.35, 7);
    let rough_hit = cast(&Model::new(rough.clone(), 64), &Ray::new(Vec3::new(0.3, 0.2, 5.0), Vec3::NEG_Z)).expect("the field");
    let cases = [
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)), wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.4, 0.3))),
        ("rough field", rough, wrapped(rough_hit.position, Vec3::Z, Vec3::Y, Vec2::new(2.0, 1.5))),
    ];
    let mut fails = Vec::new();
    for (what, raw, p) in cases {
        let mut all = raw.clone();
        samples::reverse_winding(&mut all);
        let mut third = raw.clone();
        for t in third.triangles.iter_mut().step_by(3) {
            t.positions.swap(1, 2);
            if let Some(n) = &mut t.normals {
                n.swap(1, 2);
            }
            if let Some(uv) = &mut t.uvs {
                uv.swap(1, 2);
            }
        }
        let plain = Model::new(raw, 256);
        for jump in [false, true] {
            let p = steady(Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..p });
            let w0 = plain.param(&src, &p).expect("a parameterization");
            if !w0.steady_info().smooth_surface {
                fails.push(format!("{what}, Jump {jump}: not laid by the smooth surface"));
            }
            for (how, mesh) in [("every triangle reversed", &all), ("every third triangle reversed", &third)] {
                let model = Model::new(mesh.clone(), 256);
                let w = model.param(&src, &p).expect("a parameterization");
                let (mut worst, mut lost) = (0.0f32, 0);
                for k in 0..256 {
                    let q = Vec2::new(-p.half_size.x + (2 * (k % 16) + 1) as f32 * p.half_size.x / 16.0, -p.half_size.y + (2 * (k / 16) + 1) as f32 * p.half_size.y / 16.0);
                    match (w0.surface_of(&plain.mesh, q), w.surface_of(&model.mesh, q)) {
                        (Some(a), Some(b)) => worst = worst.max(a.position.distance(b.position) / p.half_size.x),
                        (None, None) => {}
                        _ => lost += 1,
                    }
                }
                println!("{what}, Jump {jump}, {how}: smooth surface {}, picture points {worst:.2e} hw apart, {lost} on one side only", w.steady_info().smooth_surface);
                if !w.steady_info().smooth_surface || worst > 1e-3 || lost > 0 {
                    fails.push(format!("{what}, Jump {jump}, {how}: smooth surface {}, {worst:.2e} hw, {lost} lost", w.steady_info().smooth_surface));
                }
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Smooth over facets is steady-only: a legacy (not steady) build never fits the smooth surface, on the faceted ball,
/// the rough field and the dome with its antenna (no fit recorded, the default `SteadyInfo`, the layout bit-equal with
/// the smooth surface switched off).
#[test]
fn legacy_builds_never_use_the_smooth_surface() {
    let src = cells();
    let ball_dir = Vec3::new(0.2, 0.3, 1.0).normalize();
    let rough = rough_field(24, 0.35, 7);
    let rough_hit = cast(&Model::new(rough.clone(), 64), &Ray::new(Vec3::new(0.3, 0.2, 5.0), Vec3::NEG_Z)).expect("the field");
    let x = 0.15f32 * 0.35;
    let q = Vec3::new(x, (1.0 - x * x).sqrt(), 0.0);
    for (what, raw, p) in [
        ("faceted uv_sphere(8, 6)", samples::faceted(&samples::uv_sphere(8, 6, 1.0)), wrapped(ball_dir, ball_dir, Vec3::Y, Vec2::new(0.4, 0.3))),
        ("rough field", rough, wrapped(rough_hit.position, Vec3::Z, Vec3::Y, Vec2::new(2.0, 1.5))),
        ("dome with a welded rod", samples::dome_antenna_with(Antenna::Welded, 0.04, 0.3), wrapped(q, q, Vec3::NEG_Z, Vec2::splat(0.35))),
    ] {
        let model = Model::new(raw, 256);
        let _ = crate::wrap_param::proxy_record::take();
        let w = model.param(&src, &p).expect("a parameterization");
        assert!(crate::wrap_param::proxy_record::take().is_none(), "{what}: a legacy build fitted the smooth surface");
        let b = with_surface("off", false, || model.param(&src, &p)).expect("a parameterization");
        assert_eq!(w.steady_info(), SteadyInfo::default(), "{what}");
        assert_eq!(layout_print(&w), layout_print(&b), "{what}");
    }
}

/// Hand test 27 (2026-12-03, `steady_ring_is_round_at_smaller_sizes`): the user's ring of "Size 15 %" round the dome's
/// welded rod (half about 0.19 against `ring_placement`'s 0.35) fell back to case A, laid up the rod and torn: the base
/// fit's RMS gate counted the rod's top, which faces the axis (`base::analyse`, `pressed_rms`; 0.31 at half 0.2, 0.49
/// at 0.15, against `BASE_MAX_RMS` 0.15). The ring picture at half 0.25, 0.19 and 0.15 (Size 19, 15 and 12 % of this
/// dome) on the 48-segment dome, the welded and the separate rod (r 0.04, h 0.3) x Jump small gaps off / on x the S3
/// aims (tip, side, side through the probe, beside; not beside at 0.15, where 0.25 hw off the axis is on the rod's top):
/// a steady case other than A and `steady_ring_is_round_over_an_antenna`'s
/// limits - roundness at most the dome alone's + 0.02, the mean radius within 2 %, no sample off the surface or on the
/// rod - at 0.8 of the half size and at 0.5 where that ring stays clear of the rod (`|rho hw - |O*| | >= 2 r` about
/// the axis: smaller rings round a centre beside the rod run over the pressed rod, which shows the picture's points
/// under it), and no seam.
#[test]
fn steady_ring_is_round_at_smaller_sizes() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let alone = dome_alone_seg(r, h, 48);
    let models: Vec<(Antenna, Model)> = [Antenna::Welded, Antenna::Separate].into_iter().map(|k| (k, Model::new(samples::dome_antenna(k), 256))).collect();
    let mut rows: Vec<(String, usize, Projector)> = Vec::new();
    for (m, (kind, model)) in models.iter().enumerate() {
        for half in [0.25f32, 0.19, 0.15] {
            for jump in [false, true] {
                for (what, p) in s3_placements_at(model, *kind, r, h, jump, half) {
                    // "beside" aims 0.25 hw off the axis: at 0.15 that is within the rod (on its top, where the base
                    // fit's capsule barely reaches the dome: the tall-rod limit, `measure_rings_by_size`).
                    if what == "beside" && 0.25 * half <= r {
                        continue;
                    }
                    rows.push((format!("{kind:?}, half {half}, Jump {jump}, {what}"), m, p));
                }
            }
        }
    }
    assert!(rows.len() >= 40, "{} rows", rows.len());
    let results = par_rows(&rows, |row| ring_row(&models[row.1].1, &alone, &src, &row.2, r));
    let mut failures: Vec<String> = Vec::new();
    for (row, res) in rows.iter().zip(&results) {
        if res.case.is_none_or(|c| c == SteadyCase::A) {
            failures.push(format!("{}: case {:?} ({:?})", row.0, res.case, res.info));
        }
        let hw = row.2.half_size.x.abs();
        let off = DVec2::new(res.o_star.x, res.o_star.z).length();
        for (k, rho) in [0.5f32, 0.8].into_iter().enumerate() {
            if (f64::from(rho * hw) - off).abs() < 2.0 * f64::from(r) {
                continue;
            }
            let (a, b) = (res.ring[k], res.alone[k]);
            if a.roundness - b.roundness > 0.02 {
                failures.push(format!("{} ring {rho}: roundness {:.4} against the dome alone's {:.4}", row.0, a.roundness, b.roundness));
            }
            if (a.mean / b.mean - 1.0).abs() > 0.02 {
                failures.push(format!("{} ring {rho}: mean {:.4} against {:.4}", row.0, a.mean, b.mean));
            }
            if a.none > 0 || a.on_rod > 0 {
                failures.push(format!("{} ring {rho}: {} off the surface, {} on the rod", row.0, a.none, a.on_rod));
            }
        }
        if res.stats.seams > 0 {
            failures.push(format!("{}: seams {:?}", row.0, res.stats.seams_by_rule));
        }
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

/// Hand test 27 measurement: the ring round the dome's rod by picture size (half 0.35 down to 0.1) from above and from
/// 45 degrees, the cursor on the tip, on the side (0.15 up) and on the dome beside the rod (0.25 hw off the axis), both
/// rods, Jump off / on: the case, the base fit's own verdict (before `analyse` takes a fit refused on its RMS alone),
/// the islands, whether the smooth surface laid it, and the rings at 0.5 / 0.8 of the half size. Below half 0.15 the
/// rod (h 0.3) is taller than the base fit's capsule reaches from its tip (`BASE_HALF_LEN` x the reach): no base, case
/// A (the known limit of build-S3.md).
#[test]
#[ignore = "hand test 27 measurement"]
fn measure_rings_by_size() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let alone = dome_alone_seg(r, h, 48);
    let foot = (1.0 - r * r).sqrt();
    for kind in [Antenna::Welded, Antenna::Separate] {
        let model = Model::new(samples::dome_antenna(kind), 256);
        for half in [0.35f32, 0.25, 0.2, 0.175, 0.15, 0.1] {
            let hv = Vec2::splat(half);
            let top = Cam::looking(Vec3::NEG_Y, Vec3::NEG_Z);
            let oblique = Cam::looking(Vec3::new(0.0, -0.7, -0.7), Vec3::Y);
            let x = 0.25 * half;
            let aims: [(&str, Cam, Vec3); 4] = [
                ("tip, above", top, Vec3::new(0.0, foot + h, 0.0)),
                ("tip, 45", oblique, Vec3::new(0.0, foot + h, 0.0)),
                ("side, 45", oblique, Vec3::new(0.0, foot + 0.15, r)),
                ("beside, 45", oblique, Vec3::new(x, (1.0 - x * x).sqrt(), x)),
            ];
            for (what, cam, at) in aims {
                for jump in [true, false] {
                    let ray = cam.ray_through(at, 5.0);
                    let Some(hit) = cast(&model, &ray) else { continue };
                    let probe = crate::footprint::footprint_probe_by(&|ray: &Ray| cast(&model, ray), &ray, cam.right, cam.up, half).expect("a probe");
                    let mut p = wrapped(hit.position, probe.normal, cam.up, hv);
                    p.wrap = WrapOptions { jump_gaps: jump, overlap: false };
                    let p = steady(p);
                    let w = model.param(&src, &p).expect("param");
                    let fit = fit_of(&model, &p, testkit::reach(&w));
                    let row = ring_row(&model, &alone, &src, &p, r);
                    println!(
                        "{kind:?} half {half} {what} jump {jump}: case {:?} | base fit {} {} rms {:.3} inliers {:.2} disc {:.2} | islands {} ({}) refused {} smooth {} | round {:.4} / {:.4} centre {:.4} / {:.4} off {} / {} rod {} / {} | seams {} flipped {}",
                        row.case, fit.ok, fit.why, fit.rms, fit.inlier_share, fit.disc_share, row.info.islands, row.info.island_tris, row.info.refused,
                        row.info.smooth_surface, row.ring[0].roundness, row.ring[1].roundness, row.ring[0].centre_off, row.ring[1].centre_off,
                        row.ring[0].none, row.ring[1].none, row.ring[0].on_rod, row.ring[1].on_rod, row.stats.seams, row.stats.flipped,
                    );
                }
            }
        }
    }
}
