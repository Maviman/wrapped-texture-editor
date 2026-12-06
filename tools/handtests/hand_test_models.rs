//! Generator of the models and sticker pictures for hand tests 26-30 (steady wrap, smooth over facets), as
//! written to the stickers worktree's `target\wraplockin\`. Not built by the workspace: copy it to
//! `crates/wte_core/examples/` and run `cargo run --release -p wte_core --example hand_test_models -- OUT_DIR`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{DVec3, Vec2, Vec3};
use wte_core::image_io::{PngLevel, encode_png};
use wte_core::mesh::{RawMaterial, RawMesh, RawObjects, RawTriangle};
use wte_core::pixel::PixelBuf;
use wte_core::samples::{self, Antenna};

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("usage: hand_test_models OUT_DIR"));
    std::fs::create_dir_all(&dir).expect("create OUT_DIR");

    // Test 26 / 30: low-poly and jagged, flat facets.
    model(&dir, "t26_t30_lowpoly_ball", &samples::faceted(&samples::uv_sphere(8, 6, 1.0)), None);
    model(&dir, "t26_t30_icosphere", &per_face_atlas(&samples::faceted(&samples::bumpy_sphere(1, 0, 0.0))), None);
    model(&dir, "t26_t30_jagged_field", &samples::faceted(&rough_field(24, 0.35, 7)), None);
    model(&dir, "t26_box_sharp_edges", &samples::seam_cube(2.0), None);
    // Test 27: the dome with an antenna, joined (one surface) and as its own object.
    model(&dir, "t27_dome_antenna_joined", &with_smooth_normals(&samples::dome_antenna(Antenna::Welded)), None);
    let separate = with_smooth_normals(&samples::dome_antenna(Antenna::Separate));
    let dome_tris = samples::dome_antenna(Antenna::None).triangles.len();
    let objects = RawObjects {
        tri_object: (0..separate.triangles.len()).map(|i| u32::from(i >= dome_tris)).collect(),
        names: vec!["Dome".to_owned(), "Antenna".to_owned()],
    };
    model(&dir, "t27_dome_antenna_separate", &separate, Some(&objects));
    // Test 30: cans (cylinders), faceted and smooth.
    model(&dir, "t30_can_12_sided", &samples::faceted(&samples::cylinder(12, 0.5, 1.6)), None);
    model(&dir, "t30_can_smooth", &with_smooth_normals(&samples::cylinder(64, 0.5, 1.6)), None);

    // Sticker pictures.
    picture(&dir, "sticker_arrow.png", &samples::arrow_picture(512));
    picture(&dir, "sticker_ring.png", &samples::ring_picture(512));
    picture(&dir, "sticker_target.png", &target_picture(512));
    picture(&dir, "sticker_grid_arrow.png", &grid_arrow_picture(512));
}

fn model(dir: &Path, name: &str, raw: &RawMesh, objects: Option<&RawObjects>) {
    let tex = format!("{name}_texture.png");
    let mtl = format!("{name}.mtl");
    let names = [tex.clone()];
    let (obj, mtl_text) = match objects {
        Some(o) => samples::to_obj_objects(raw, o, &mtl, &names),
        None => samples::to_obj(raw, &mtl, &names),
    };
    std::fs::write(dir.join(format!("{name}.obj")), obj).expect("write obj");
    std::fs::write(dir.join(&mtl), mtl_text).expect("write mtl");
    let mut base = PixelBuf { width: 1024, height: 1024, data: vec![0; 1024 * 1024 * 4] };
    for px in base.data.chunks_exact_mut(4) {
        px.copy_from_slice(&[232, 232, 228, 255]);
    }
    picture(dir, &tex, &base);
    println!("{name}: {} triangles", raw.triangles.len());
}

/// The importer's generated normals (`mesh_build` step 6: the area-weighted sum of the face normals of all triangles
/// meeting in a position) stored in the file, so the import shows no "normals generated" note.
fn with_smooth_normals(raw: &RawMesh) -> RawMesh {
    let key = |p: Vec3| p.to_array().map(|c| (c + 0.0).to_bits());
    let face = |t: &RawTriangle| {
        let [a, b, c] = t.positions.map(|p| p.as_dvec3());
        (b - a).cross(c - a)
    };
    let mut sum: HashMap<[u32; 3], DVec3> = HashMap::new();
    for t in &raw.triangles {
        let f = face(t);
        for p in t.positions {
            *sum.entry(key(p)).or_insert(DVec3::ZERO) += f;
        }
    }
    let mut out = raw.clone();
    for t in &mut out.triangles {
        if t.normals.is_none() {
            let f = face(t).normalize_or_zero().as_vec3();
            t.normals = Some(t.positions.map(|p| {
                let s = sum[&key(p)];
                if s.length() > 1e-9 { s.normalize().as_vec3() } else { f }
            }));
        }
    }
    out
}

/// Every triangle its own UV island in a square grid of cells, all at one texel density (the icosphere's own UVs fold
/// over the texture's edge).
fn per_face_atlas(raw: &RawMesh) -> RawMesh {
    let cols = (raw.triangles.len() as f32).sqrt().ceil().max(1.0) as usize;
    let cell = 1.0 / cols as f32;
    let flat = |t: &RawTriangle| -> [Vec2; 3] {
        let [a, b, c] = t.positions;
        let n = (b - a).cross(c - a).normalize_or_zero();
        let e1 = (b - a).normalize_or_zero();
        let e2 = n.cross(e1);
        [Vec2::ZERO, Vec2::new((b - a).length(), 0.0), Vec2::new((c - a).dot(e1), (c - a).dot(e2))]
    };
    let extent = raw.triangles.iter().map(|t| {
        let q = flat(t);
        let (lo, hi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
        (hi - lo).max_element()
    }).fold(0.0f32, f32::max);
    let scale = cell * 0.84 / extent.max(1e-9);
    let mut out = raw.clone();
    for (k, t) in out.triangles.iter_mut().enumerate() {
        let q = flat(t);
        let lo = q[0].min(q[1]).min(q[2]);
        let corner = Vec2::new((k % cols) as f32 * cell, (k / cols) as f32 * cell) + Vec2::splat(0.08 * cell);
        // v grows downwards in the raw UVs (row 0 at the top): mirror y so the island keeps its winding on the texture.
        t.uvs = Some(q.map(|p| {
            let u = corner + (p - lo) * scale;
            Vec2::new(u.x, corner.y + 0.84 * cell - (u.y - corner.y))
        }));
    }
    out
}

fn picture(dir: &Path, name: &str, img: &PixelBuf) {
    let png = encode_png(img.width, img.height, &img.data, PngLevel::High).expect("encode png");
    std::fs::write(dir.join(name), png).expect("write png");
}

/// The E0 / steady tests' jagged field (`wrap_steady_tests::rough_field`): `n x n` quads of side 1 in the XY plane
/// facing +Z, every vertex lifted by a deterministic noise in `[-amp, amp]`.
fn rough_field(n: u32, amp: f32, seed: u64) -> RawMesh {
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
    let tri = |p: [Vec3; 3], q: [Vec2; 3]| RawTriangle { positions: p, normals: None, uvs: Some(q), material: 0 };
    let mut t = Vec::new();
    for j in 0..n {
        for i in 0..n {
            t.push(tri([at(i, j), at(i + 1, j), at(i + 1, j + 1)], [uv(i, j), uv(i + 1, j), uv(i + 1, j + 1)]));
            t.push(tri([at(i, j), at(i + 1, j + 1), at(i, j + 1)], [uv(i, j), uv(i + 1, j + 1), uv(i, j + 1)]));
        }
    }
    RawMesh { triangles: t, materials: vec![RawMaterial { name: "Rough".to_owned(), base_color: [0.8, 0.8, 0.8, 1.0], double_sided: false, texture: Some(0) }] }
}

/// Composites `color` over `img` where the signed distance `sd` (picture half sizes, y up, centre 0) is inside,
/// anti-aliased over one pixel.
fn layer(img: &mut PixelBuf, color: [u8; 3], sd: impl Fn(Vec2) -> f32) {
    let (w, s) = (img.width, img.width as f32);
    for y in 0..img.height {
        for x in 0..w {
            let p = Vec2::new(2.0 * (x as f32 + 0.5) / s - 1.0, 1.0 - 2.0 * (y as f32 + 0.5) / s);
            let a = (0.5 - sd(p) * 0.5 * s).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let i = ((y * w + x) * 4) as usize;
            let d = &mut img.data[i..i + 4];
            let da = f32::from(d[3]) / 255.0;
            let oa = a + da * (1.0 - a);
            for k in 0..3 {
                d[k] = ((f32::from(color[k]) * a + f32::from(d[k]) * da * (1.0 - a)) / oa).round() as u8;
            }
            d[3] = (oa * 255.0).round() as u8;
        }
    }
}

fn ring(p: Vec2, r: f32, w: f32) -> f32 {
    (p.length() - r).abs() - w
}

fn rect(p: Vec2, c: Vec2, h: Vec2) -> f32 {
    let q = (p - c).abs() - h;
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0)
}

/// A counter-clockwise triangle (y up): positive outside.
fn triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let edge = |p: Vec2, a: Vec2, b: Vec2| (p - a).perp_dot((b - a).normalize_or_zero());
    edge(p, a, b).max(edge(p, b, c)).max(edge(p, c, a))
}

/// A round design for the dome with an antenna: three rings, a centre dot, a crosshair and a red mark at the top.
fn target_picture(size: u32) -> PixelBuf {
    let mut img = PixelBuf { width: size, height: size, data: vec![0; (size * size * 4) as usize] };
    let navy = [30, 60, 160];
    let orange = [235, 120, 30];
    layer(&mut img, [60, 60, 60], |p| rect(p, Vec2::ZERO, Vec2::new(0.012, 0.95)).min(rect(p, Vec2::ZERO, Vec2::new(0.95, 0.012))));
    layer(&mut img, navy, |p| ring(p, 0.8, 0.05));
    layer(&mut img, orange, |p| ring(p, 0.55, 0.035));
    layer(&mut img, navy, |p| ring(p, 0.3, 0.03));
    layer(&mut img, orange, |p| p.length() - 0.07);
    layer(&mut img, [220, 50, 40], |p| triangle(p, Vec2::new(0.09, 0.86), Vec2::new(0.0, 0.99), Vec2::new(-0.09, 0.86)));
    img
}

/// An opaque square with a grid (8 x 8 cells), a circle and a red up arrow, to see stretch and turn on a can.
fn grid_arrow_picture(size: u32) -> PixelBuf {
    let mut img = PixelBuf { width: size, height: size, data: vec![0; (size * size * 4) as usize] };
    layer(&mut img, [250, 250, 246], |p| rect(p, Vec2::ZERO, Vec2::splat(1.0)));
    layer(&mut img, [160, 160, 160], |p| {
        let mut d = f32::MAX;
        for k in -3..=3 {
            let c = k as f32 * 0.25;
            d = d.min(rect(p, Vec2::new(c, 0.0), Vec2::new(0.006, 1.0))).min(rect(p, Vec2::new(0.0, c), Vec2::new(1.0, 0.006)));
        }
        d
    });
    layer(&mut img, [40, 40, 40], |p| -(rect(p, Vec2::ZERO, Vec2::splat(0.975))));
    layer(&mut img, [30, 90, 200], |p| ring(p, 0.62, 0.02));
    layer(&mut img, [215, 45, 40], |p| {
        let shaft = rect(p, Vec2::new(0.0, -0.17), Vec2::new(0.07, 0.43));
        let head = triangle(p, Vec2::new(0.3, 0.26), Vec2::new(0.0, 0.78), Vec2::new(-0.3, 0.26));
        shaft.min(head)
    });
    img
}
