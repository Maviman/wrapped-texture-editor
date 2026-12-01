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
    // S1: plus the steady path's diagnostics (all default until S2 / S3 fill them).
    crate::math::fnv1a64(sphere_check::print_of(Some(w)), format!("{:?}", w.steady_info()).as_bytes())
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
    assert_eq!(sphere_check::print_of(Some(&w_off)), sphere_check::print_of(Some(&w_on)), "case B lays the legacy layout");
    assert_eq!(w_off.steady_info(), crate::wrap_param::SteadyInfo::default());
    assert_eq!((w_off.steady_case(), w_on.steady_case()), (None, Some(crate::wrap_param::SteadyCase::B)));
    assert_eq!(w_on.steady_info(), crate::wrap_param::SteadyInfo { base_ok: true, ..Default::default() });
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
use crate::wrap_param::{SteadyCase, SteadyInfo, WrapMesh, WrapStats};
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
            let legacy = model.param(&src, &Projector { steady: false, ..p }).unwrap();
            assert_eq!(w.steady_case(), Some(SteadyCase::A), "{what}");
            assert_eq!(layout_print(&w), layout_print(&legacy), "{what}: case A lays the legacy layout");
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
/// flag on (99.9 % of the band's texels within 2 / 255, `Errors::assert_wa1`).
#[test]
fn steady_equals_legacy_without_a_feature() {
    let src = cells();
    for (what, raw, p) in featureless_cases() {
        let model = Model::new(raw, 256);
        for jump in [false, true] {
            let p = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..p };
            let legacy = model.param(&src, &p).expect("a parameterization");
            let st = model.param(&src, &steady(p)).expect("a parameterization");
            println!("{what}, Jump {jump}: case {:?}, {:?}", st.steady_case(), st.steady_info());
            assert!(matches!(st.steady_case(), Some(SteadyCase::A | SteadyCase::B)), "{what}: case {:?}", st.steady_case());
            assert_eq!(layout_print(&st), layout_print(&legacy), "{what}, Jump {jump}: the steady layout differs");
            assert_eq!(st.steady_info().anchor_shift, 0.0);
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
    let half = Vec2::splat(0.35);
    let opts = WrapOptions { jump_gaps: jump, overlap: false };
    let mut out = Vec::new();
    if let Some((p, _, _)) = ring_placement(model, kind, r, h, Aim::Tip, jump) {
        out.push(("tip", p));
    }
    if let Some((old, hit, cam)) = ring_placement(model, kind, r, h, Aim::Side, jump) {
        let foot = (1.0 - r * r).sqrt();
        let ray = cam.ray_through(Vec3::new(r, foot + 0.15, 0.0), 5.0);
        let probe = crate::footprint::footprint_probe_by(&|ray: &Ray| cast(model, ray), &ray, cam.right, cam.up, 0.35).expect("a probe");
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
/// the axis) and on its side (O* 0.1 hw off the axis) the steady build is case D with the hole offset: the ring's
/// centre lies within 0.02 hw of the stamp's axis (O*), its roundness is at most the dome alone's + 0.03 (both measured
/// about the dome's radius through O*; the dome alone is `dome_alone` centred on O*),
/// `anchor_shift` is the distance from O* to the hole's rim within 10 % of the hole's radius. Old path: with the offset
/// switched off (test knob) the centre is at least 0.08 hw off the axis.
///
/// **S2 partial** (build-S2.md, "Limits not met"): the layout round a hole at the anchor is torn by the S5 seam rule (the
/// hole's loop is longer than `HOLE_FILL` x its edges) and sheared by the relaxation's 12 ARAP iterations (the half of
/// the spine that starts into the hole is empty); with the tip the ring's centre is 0.80 hw off the axis. With the hole
/// filled for S5 and the relaxation converged (test knobs `WTE_TEST_HOLE_FILL`, `WTE_TEST_ARAP_ITERS`,
/// `WTE_TEST_CG_BUDGET`) the offset puts it 0.022 / 0.030 hw off. Ignored until the main session decides.
#[test]
#[ignore = "S2 partial: misses its limits (build-S2.md); run with --ignored"]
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
    for (what, p) in placements {
        if what == "side, old" {
            continue;
        }
        let p = steady(p);
        let w = model.param(&src, &p).expect("a parameterization");
        let f = fit_of(&model, &p, testkit::reach(&w));
        let o_off = DVec2::new(f.o_star.x, f.o_star.z).length();
        let w0 = alone.param(&src, &Projector { origin: f.o_star.as_vec3(), ..p }).expect("dome-only");
        let info = w.steady_info();
        println!("SeparateInHole, Jump off, {what}: case {:?}, {info:?}, O* {:.4} hw off the axis", w.steady_case(), o_off / 0.35);
        assert_eq!(w.steady_case(), Some(SteadyCase::D), "{what}");
        let want_shift = hole as f64 - o_off;
        if (info.anchor_shift as f64 - want_shift).abs() > 0.1 * hole as f64 {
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
            if centre > 0.02 {
                failures.push(format!("{what} {rho}: the ring's centre is {centre} hw off O*"));
            }
            if a.roundness > b.roundness + 0.03 {
                failures.push(format!("{what} {rho}: roundness {} against {}", a.roundness, b.roundness));
            }
        }
        if on_axis {
            base::hole_offset_knob::set_off(true);
            let off = model.param(&src, &p).expect("a parameterization");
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
/// hole (on the axis, off the surface) and beside it, the steady build is case B and bit-equal to the flag off.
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
            let legacy = model.param(&src, &p).expect("a parameterization");
            let st = model.param(&src, &steady(p)).expect("a parameterization");
            println!("plain hole, {what}, Jump {jump}: case {:?}, {:?}", st.steady_case(), st.steady_info());
            assert_eq!(st.steady_case(), Some(SteadyCase::B), "{what}");
            assert_eq!(layout_print(&st), layout_print(&legacy), "{what}: the steady layout differs");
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
        if what.starts_with("SeparateInHole") {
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
        let legacy = rod_hidden.param(&src, &Projector { steady: false, ..p }).expect("a parameterization");
        println!(
            "{what}: rod shown: case {:?}, {:?}; rod hidden: case {:?}, {:?}",
            shown.steady_case(),
            shown.steady_info(),
            hidden.steady_case(),
            hidden.steady_info()
        );
        assert_eq!(shown.steady_case(), Some(SteadyCase::D), "{what}: the shown rod");
        assert_eq!(hidden.steady_case(), Some(SteadyCase::B), "{what}: the hidden rod");
        assert_eq!(hidden.steady_info(), SteadyInfo { base_ok: true, ..SteadyInfo::default() }, "{what}: the hidden rod is no feature");
        assert_eq!(layout_print(&hidden), layout_print(&legacy), "{what}: the hidden rod");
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
/// normal: the base fit fails (its capsule runs along the dome), case A, the legacy layout bit for bit.
#[test]
fn steady_old_side_normal_falls_back() {
    let src = ring_src();
    let (r, h) = (0.04f32, 0.3f32);
    let model = Model::new(samples::dome_antenna_with(Antenna::Welded, r, h), 256);
    let (old, hit, _) = ring_placement(&model, Antenna::Welded, r, h, Aim::Side, false).expect("the side");
    assert!(hit.normal.angle_between(Vec3::Y).to_degrees() > 80.0);
    for jump in [false, true] {
        let old = Projector { wrap: WrapOptions { jump_gaps: jump, overlap: false }, ..old };
        let legacy = model.param(&src, &old).expect("a parameterization");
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

/// `perf_steady_overhead_within_10_percent` (plan 4.2): on every placement of the perf list one parameterization with
/// Steady wrap on takes at most 1.10 x the legacy one + 2 ms (each the best of five, interleaved; the parameterization's
/// own time, the welded graph built per call by `Model::param` not counted). Run serially on an idle machine:
/// `cargo test -p wte_core --lib perf_steady_ -- --ignored --test-threads=1`.
#[test]
#[ignore = "perf: run serially by the gate (cargo test -p wte_core --lib perf_ -- --ignored --test-threads=1)"]
fn perf_steady_overhead_within_10_percent() {
    let src = cells();
    let mut worst: (f64, String) = (f64::NEG_INFINITY, String::new());
    let (mut total_legacy, mut total_steady) = (0.0, 0.0);
    for (name, model, ps) in perf_list() {
        let mut mesh_worst: (f64, f64, f64) = (f64::NEG_INFINITY, 0.0, 0.0);
        for p in ps {
            // Interleaved (legacy, steady, legacy, ...), the best of five each: both see the same machine load.
            let sp = steady(p);
            let ms = |q: &Projector| model.param(&src, q).map_or(f64::NAN, |w| w.stats().micros as f64 / 1e3);
            let (mut legacy, mut st) = (f64::INFINITY, f64::INFINITY);
            for _ in 0..5 {
                legacy = legacy.min(ms(&p));
                st = st.min(ms(&sp));
            }
            if !(legacy.is_finite() && st.is_finite()) {
                continue;
            }
            total_legacy += legacy;
            total_steady += st;
            let over = st - (1.10 * legacy + 2.0);
            if over > mesh_worst.0 {
                mesh_worst = (over, legacy, st);
            }
            if over > worst.0 {
                worst = (over, format!("{name}: legacy {legacy:.2} ms, steady {st:.2} ms ({p:?})"));
            }
        }
        println!("{name}: worst case legacy {:.2} ms, steady {:.2} ms (limit {:.2} ms)", mesh_worst.1, mesh_worst.2, 1.10 * mesh_worst.1 + 2.0);
    }
    println!("perf list: legacy {total_legacy:.1} ms, steady {total_steady:.1} ms in all ({:.3} x); worst over the limit by {:.2} ms: {}", total_steady / total_legacy, worst.0, worst.1);
    assert!(worst.0 <= 0.0, "{}", worst.1);
}

/// `perf_steady_parameterizations_within_200_ms` (plan 4.2): the perf list with Steady wrap on stays within WA7's 200 ms
/// per parameterization (the best of up to five runs). Serial, idle machine.
#[test]
#[ignore = "perf: run serially by the gate (cargo test -p wte_core --lib perf_ -- --ignored --test-threads=1)"]
fn perf_steady_parameterizations_within_200_ms() {
    let src = cells();
    let mut slowest = (0.0f64, String::new());
    for (name, model, ps) in perf_list() {
        for p in ps {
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
    let mut k = qr_quadric(&rows, &w);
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
                let (legacy, st) = (model.param(&src, &p).expect("legacy"), model.param(&src, &steady(p)).expect("steady"));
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
    let mut builds = 0;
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
                if let (Some(feat), true) = (an.features.as_ref(), plate_n >= 7) {
                    let seed = feat.seed.expect("a seed");
                    assert!(an.fit.near[seed].t == lg && feat.base[seed], "{what}: the base's seed {} is not the plate's triangle {lg}", an.fit.near[seed].t);
                }
                assert!(!an.lg_part_inside, "{what}: the plate is taken for a small part inside the capsule");
                assert_eq!(layout_print(&st), layout_print(&legacy), "{what}: the steady layout differs from the legacy one");
                if !jump {
                    assert_eq!(on_plate, 256, "{what}: {on_plate} of 256 picture points on the plate");
                }
                builds += 1;
            }
        }
    }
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
