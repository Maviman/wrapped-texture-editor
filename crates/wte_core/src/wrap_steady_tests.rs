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
    sphere_check::print_of(Some(w))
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
    let half = Vec2::splat(0.35);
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
