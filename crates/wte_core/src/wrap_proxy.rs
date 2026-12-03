// Steady wrap, smooth over facets (2026-12-03; the user: "the jaggedness most likely comes from the way the point on the
// model (which aligns the sticker) interacts with vertices or even points on a model, which should be fixed for
// smoother transitions and alignments").
//
// A steady stamp is laid on a smooth surface fitted to the mesh round it, not on the facets: a robust quadric height
// field `H(X, Y)` over the vertices (weighted by their area seen along the fit's axis and a smooth window, Tukey rounds
// against bumps and noise, islands pressed by S3 left out), in a frame whose axis is the fitted surface's normal under
// the stamp's origin. The picture is laid on that surface by its radial arc length (each point at the length of the
// surface curve over the straight line from the centre, in the direction of that line: lengths from the centre are
// kept, the centre is isometric) and every facet takes the picture from the point of the surface straight along the
// axis from it. The layout is a continuous function of the stamp's position and frame: a drag never snaps where the
// point under the picture crosses a facet edge or a vertex (the front's exact seed and relaxation hinge whole facets
// round the facet under the anchor and tear at the vertices, so their layouts changed by whole facets between two drag
// positions on a low-poly model). Steep facets (an antenna's sides) take the picture pressed, as S3 presses islands.
//
// Where the surface round the picture has a sharp feature the smooth surface cannot follow (a box edge or corner:
// facets steeper than `STEEP_DEG` against it over more than `STEEP_SHARE` of the area round the picture, S3's islands
// not counted), or where the fitted surface itself turns too steep within the picture (`MAX_SLOPE`: a picture wrapped
// far round a ball or a bottle), the front and the relaxation lay it as before: they fold it exactly over a flat
// face's edge, which pressing could not. Where the surface is developable (`DEVELOPABLE_BEND`, its smaller curvature
// from the facets' normals: a plane, a cylinder, a cone's side) and the front's seed is exact, the exact seed is kept:
// it is the true development there and does not depend on the facet it starts from (the radial lengths are not exact
// off the principal directions: WA1's cylinder comparison 0.84-0.94 against 1.0). Multi-turn and closed spines, and
// Overlap, keep the old path too.
//
// The surface is fitted to the anchor's part only (another part under the picture, such as the body behind a raised
// panel, is not its surface; with Jump small gaps such parts take the picture from the surface along its axis). Each
// facet's side is propagated over shared edges from the anchor facet (and, for another part, from its facet nearest the
// viewer), so a mesh wound the other way round or mixed is laid as a consistently wound one.

use glam::{DVec2, DVec3};

use super::Patch;
use super::base;

/// The fit's window radius over the footprint's half diagonal.
pub const PROXY_RADIUS: f64 = 1.25;
/// At least this many vertices inside the fit's window (it is at least 1.25 x the distance of the last of this many
/// nearest vertices: on a coarse mesh it grows).
pub const PROXY_MIN_VERTS: usize = 10;
/// A facet whose normal is more than this many degrees off the smooth surface's is steep (it takes the picture pressed).
pub const STEEP_DEG: f64 = 60.0;
/// The smooth surface is not used when the steep facets (S3's islands not counted) take more than this share of the
/// surface area round the picture.
pub const STEEP_SHARE: f64 = 0.03;
/// ... or when the smooth surface's slope against its frame exceeds this at the footprint's corners (63 degrees).
pub const MAX_SLOPE: f64 = 2.0;
/// The smooth surface is developable (a cylinder, a cone's side, a plane) when it bends by at most this (radians) across
/// the footprint's half diagonal in its less curved direction: there the front's exact seed is kept (the true
/// development, which the radial lengths are not off the principal directions).
pub const DEVELOPABLE_BEND: f64 = 0.05;
/// A facet facing away from the smooth surface's normal by more than this (cosine) takes no picture (a shell's far side).
const FACING_MIN: f64 = -0.2;
/// Tukey's constant (as the base fit's).
const TUKEY_C: f64 = 4.685;
/// Gauss-Legendre nodes and weights (8 points on [-1, 1], symmetric: the positive half).
const GL_X: [f64; 4] = [0.183_434_642_495_649_8, 0.525_532_409_916_329, 0.796_666_477_413_626_7, 0.960_289_856_497_536_3];
const GL_W: [f64; 4] = [0.362_683_783_378_362, 0.313_706_645_877_887_3, 0.222_381_034_453_374_5, 0.101_228_536_290_376_3];

/// The smooth surface under a steady stamp and its frame: origin `o` on the surface under the stamp's origin, axes
/// `x`, `y` (the picture's right and up there: the frame carried along the lock's view onto the tangent plane, as S4b
/// carries it onto a facet), `z` the surface's normal at `o` (facing the stamp's `out`); `H(X, Y) = k . (1, X, Y, X^2,
/// X Y, Y^2)` in world units over the frame's plane.
#[derive(Clone, Debug)]
pub(super) struct Proxy {
    pub(super) o: DVec3,
    pub(super) x: DVec3,
    pub(super) y: DVec3,
    pub(super) z: DVec3,
    k: [f64; 6],
    /// The vertices inside the fit's window (test builds record it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) verts: usize,
    /// The steep facets' share of the area round the picture and the largest slope at the footprint's corners.
    pub(super) steep_share: f64,
    pub(super) slope: f64,
    /// The footprint's half diagonal.
    half: f64,
    /// The surface's smaller principal curvature (magnitude) from the facets' normals (`normal_curvature`; NaN: none,
    /// the quadric's is used).
    kmin: f64,
    /// Per local triangle its orientation against the surface's side (`orientation`).
    orient: Vec<i8>,
}

/// What the smooth surface lays on one patch: the stored triangles (local triangle, corners, depth = the corners'
/// distance from the centre on the surface), per local triangle whether it is stored, steep (pressed), flipped, and its
/// orientation (+1: its winding faces the surface's normal).
pub(super) struct ProxyLaid {
    pub(super) tris: Vec<(u32, [DVec2; 3], [f64; 3])>,
    pub(super) stored: Vec<bool>,
    pub(super) steep: Vec<bool>,
    pub(super) flip: Vec<bool>,
    pub(super) orient: Vec<i8>,
}

fn quad(x: f64, y: f64) -> [f64; 6] {
    [1.0, x, y, x * x, x * y, y * y]
}

fn eval(k: &[f64; 6], x: f64, y: f64) -> f64 {
    k[0] + k[1] * x + k[2] * y + k[3] * x * x + k[4] * x * y + k[5] * y * y
}

/// Weighted least squares of the quadric over `rows` (X, Y, Z) with weights `w`.
fn wls(rows: &[DVec3], w: &[f64]) -> Option<[f64; 6]> {
    let mut a = [[0.0f64; 6]; 6];
    let mut b = [0.0f64; 6];
    for (r, &wi) in rows.iter().zip(w) {
        if wi == 0.0 {
            continue;
        }
        let f = quad(r.x, r.y);
        for i in 0..6 {
            b[i] += wi * f[i] * r.z;
            for j in 0..6 {
                a[i][j] += wi * f[i] * f[j];
            }
        }
    }
    // A small ridge on the slope and curvature terms: a direction the vertices do not determine (a low-poly cylinder
    // has vertices on its rims only: within a small window maybe one rim, a line) is taken as flat; a determined fit
    // moves by about 1e-6 of its size.
    let total: f64 = w.iter().sum();
    for (i, row) in a.iter_mut().enumerate().skip(1) {
        row[i] += 1e-6 * total;
    }
    // Gaussian elimination with partial pivoting (6 x 6).
    let scale = (0..6).map(|i| a[i][i].abs()).fold(0.0f64, f64::max);
    if !(scale > 0.0 && scale.is_finite()) {
        return None;
    }
    for c in 0..6 {
        let p = (c..6).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() <= 1e-12 * scale {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..6 {
            let f = a[r][c] / a[c][c];
            let pivot = a[c];
            for (x, y) in a[r][c..].iter_mut().zip(&pivot[c..]) {
                *x -= f * y;
            }
            b[r] -= f * b[c];
        }
    }
    let mut k = [0.0f64; 6];
    for c in (0..6).rev() {
        let s: f64 = (c + 1..6).map(|j| a[c][j] * k[j]).sum();
        k[c] = (b[c] - s) / a[c][c];
    }
    k.iter().all(|v| v.is_finite()).then_some(k)
}

/// A unit vector perpendicular to `z`, from `hint` where it has a component off `z`.
fn perp(hint: DVec3, z: DVec3) -> DVec3 {
    (hint - z * hint.dot(z)).try_normalize().unwrap_or_else(|| z.any_orthonormal_vector())
}

/// Each local triangle's orientation against the side `z` faces (+1: its winding faces it), propagated over shared
/// edges from the anchor triangle, whose own winding against `z` decides (consistently wound neighbours run their shared
/// edge in opposite directions, as `Layout::orientation` orients); every part the anchor's does not reach the same way
/// from its triangle nearest the viewer along `z` (an antenna's tip, not a side whose winding barely faces either way;
/// a closed part's front). A mesh wound the other way round, or mixed, is oriented as a consistently wound one, and a
/// shell's far side stays facing away.
fn orientation(patch: &Patch, anchor: u32, z: DVec3) -> Vec<i8> {
    let n = patch.tv.len();
    let mut o = vec![0i8; n];
    let mut stack = Vec::new();
    let mut seeds: Vec<(f64, u32)> = (0..n as u32).map(|t| (patch.corners(t).iter().map(|c| c.dot(z)).sum::<f64>(), t)).collect();
    seeds.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    for s in std::iter::once(anchor).chain(seeds.into_iter().map(|e| e.1)) {
        if o[s as usize] != 0 {
            continue;
        }
        o[s as usize] = if patch.geo[s as usize].dot(z) < 0.0 { -1 } else { 1 };
        stack.push(s);
        while let Some(t) = stack.pop() {
            for k in 0..3 {
                let [_, b] = super::edge_of(patch.tv[t as usize], k);
                for (u, ku) in patch.across(t, k) {
                    if o[u as usize] == 0 {
                        let [ua, _] = super::edge_of(patch.tv[u as usize], ku);
                        o[u as usize] = if ua == b { o[t as usize] } else { -o[t as usize] };
                        stack.push(u);
                    }
                }
            }
        }
    }
    o
}

/// One robust fit in the frame at `o` with axis `z` (`hint`: the frame's x direction) over the vertices of the patch's
/// part `part` (the anchor's: another part under the picture, a raised panel's body behind it, is no part of its
/// surface) within the window `radius` (grown to `PROXY_MIN_VERTS` vertices): the quadric in world units over the
/// frame's plane, the frame's x and y, the radius used and the vertices inside it. `None`: fewer than 6 weighted
/// vertices or singular.
#[allow(clippy::too_many_arguments)]
fn fit_in(patch: &Patch, part: u32, o: DVec3, z: DVec3, hint: DVec3, radius: f64, pressed: &[bool], orient: &[i8]) -> Option<([f64; 6], DVec3, DVec3, f64, usize)> {
    let x = perp(hint, z);
    let y = z.cross(x);
    let nv = patch.pos.len();
    // Each vertex's share of its triangles' area seen along the axis (islands pressed by S3 left out).
    let mut va = vec![0.0f64; nv];
    for (t, c) in patch.tv.iter().enumerate() {
        if patch.degenerate(t as u32) || pressed.get(t).copied().unwrap_or(false) || patch.part[c[0] as usize] != part {
            continue;
        }
        let p = patch.corners(t as u32);
        let a = 0.5 * (p[1] - p[0]).cross(p[2] - p[0]).length() * (patch.geo[t].dot(z) * f64::from(orient[t])).max(0.0) / 3.0;
        if a > 0.0 && a.is_finite() {
            for &v in c {
                va[v as usize] += a;
            }
        }
    }
    let mut pts: Vec<(DVec3, f64, f64)> = Vec::new();
    for (v, &a) in va.iter().enumerate() {
        if a > 0.0 {
            let q = patch.pos[v] - o;
            let (lx, ly, lz) = (q.dot(x), q.dot(y), q.dot(z));
            pts.push((DVec3::new(lx, ly, lz), (lx * lx + ly * ly).sqrt(), a));
        }
    }
    // At least 1.25 x the distance of the `PROXY_MIN_VERTS`-th nearest vertex (continuous in the origin: a window that
    // grew only while fewer vertices were inside jumped by a quarter where one crossed its rim).
    let mut r = radius;
    let mut d: Vec<f64> = pts.iter().map(|p| p.1).collect();
    if d.len() >= PROXY_MIN_VERTS {
        let (_, far, _) = d.select_nth_unstable_by(PROXY_MIN_VERTS - 1, f64::total_cmp);
        r = r.max(1.25 * *far);
    }
    if !(r > 0.0 && r.is_finite()) {
        return None;
    }
    let mut rows = Vec::new();
    let mut w0 = Vec::new();
    for (p, d, a) in &pts {
        if *d < r {
            let u = 1.0 - (d / r) * (d / r);
            rows.push(*p / r);
            w0.push(a * u * u);
        }
    }
    let count = w0.iter().filter(|&&w| w > 0.0).count();
    if count < 6 {
        return None;
    }
    // The plain weighted fit, then three Tukey rounds with the weighted mean absolute residual as the scale
    // (continuous in the weights: a drag moves the window smoothly, so does the fit).
    let mut k = wls(&rows, &w0)?;
    let floor = 1e-6 * patch.diag / r;
    for _ in 0..3 {
        let res: Vec<f64> = rows.iter().map(|q| q.z - eval(&k, q.x, q.y)).collect();
        let (sw, sa) = res.iter().zip(&w0).fold((0.0f64, 0.0f64), |(sw, sa), (e, w)| (sw + w, sa + w * e.abs()));
        let s = (1.2533 * sa / sw).max(floor);
        let w: Vec<f64> = res
            .iter()
            .zip(&w0)
            .map(|(e, &w)| {
                let u = e / (TUKEY_C * s);
                if u.abs() < 1.0 { w * (1.0 - u * u).powi(2) } else { 0.0 }
            })
            .collect();
        if w.iter().filter(|&&v| v > 0.0).count() < 6 {
            break;
        }
        k = wls(&rows, &w)?;
    }
    // Back to world units: Z = r H(X / r, Y / r).
    let kw = [k[0] * r, k[1], k[2], k[3] / r, k[4] / r, k[5] / r];
    Some((kw, x, y, r, count))
}

/// The smaller principal curvature (magnitude) of the surface round `o` from its facets' normals: the weighted least
/// squares fit of the facets' slopes against the frame `(x, y, z)` (`z` the surface's normal at `o`) as an affine
/// function of their centroids' position, `grad H = g0 + A p`, over the facets of the anchor's part whose centroid lies
/// within `radius` of the axis (weighted by area, facing and the fit's window; steep facets, S3's islands and facets
/// facing away left out); the smaller eigenvalue magnitude of `A`'s symmetric part. Exact for a plane, a cylinder and a
/// faceted cylinder however coarse (every facet's normal is the surface's: the slopes along the axis are 0), where the
/// quadric's height fit over a coarse cylinder's few far vertices is not (the smooth 64-segment cylinder's two rings
/// gave 0.11 - 0.23 against 1.0). `None` with fewer than three facets or centroids on a line.
#[allow(clippy::too_many_arguments)]
fn normal_curvature(patch: &Patch, part: u32, o: DVec3, x: DVec3, y: DVec3, z: DVec3, radius: f64, pressed: &[bool], orient: &[i8]) -> Option<f64> {
    let cos_steep = STEEP_DEG.to_radians().cos();
    let (mut m, mut bx, mut by) = (glam::DMat3::ZERO, DVec3::ZERO, DVec3::ZERO);
    let mut count = 0usize;
    for (t, c) in patch.tv.iter().enumerate() {
        if patch.degenerate(t as u32) || pressed.get(t).copied().unwrap_or(false) || patch.part[c[0] as usize] != part {
            continue;
        }
        let n = patch.geo[t] * f64::from(orient[t]);
        let f = n.dot(z);
        if f.is_nan() || f < cos_steep {
            continue;
        }
        let p = patch.corners(t as u32);
        let q = (p[0] + p[1] + p[2]) / 3.0 - o;
        let (px, py) = (q.dot(x), q.dot(y));
        let d = (px * px + py * py).sqrt() / radius;
        if d.is_nan() || d >= 1.0 {
            continue;
        }
        let u = 1.0 - d * d;
        let w = 0.5 * (p[1] - p[0]).cross(p[2] - p[0]).length() * f * u * u;
        if !(w > 0.0 && w.is_finite()) {
            continue;
        }
        let r = DVec3::new(1.0, px / radius, py / radius);
        m += glam::DMat3::from_cols(r * r.x, r * r.y, r * r.z) * w;
        bx += r * (-n.dot(x) / f * w);
        by += r * (-n.dot(y) / f * w);
        count += 1;
    }
    let det = m.determinant().abs();
    if count < 3 || det.is_nan() || det <= 1e-12 * m.x_axis.x.powi(3) {
        return None;
    }
    let inv = m.inverse();
    let (gx, gy) = (inv * bx, inv * by);
    // Back to world units: the slopes' derivatives over `radius`.
    let (a, c, b) = (gx.y / radius, gy.z / radius, 0.5 * (gx.z + gy.y) / radius);
    let (mean, dev) = (0.5 * (a + c), (0.25 * (a - c) * (a - c) + b * b).sqrt());
    let k = (mean + dev).abs().min((mean - dev).abs());
    k.is_finite().then_some(k)
}

impl Proxy {
    /// The smooth surface round the stamp's origin `origin` (the axis through it along the averaged normal `ns`, which
    /// faces `out`), the picture's frame `right` / `up` carried onto it along the lock's view `view` (by the shortest arc
    /// from `out` without one), its window from the bucketed footprint `footprint` (the picture's half extents with its
    /// border, along `right` and `up`). `None` when it cannot be fitted.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fit(patch: &Patch, anchor: u32, origin: DVec3, ns: DVec3, right: DVec3, up: DVec3, out: DVec3, view: Option<DVec3>, footprint: [f64; 2], pressed: &[bool]) -> Option<Proxy> {
        let half = (footprint[0] * footprint[0] + footprint[1] * footprint[1]).sqrt();
        if !(half > 0.0 && half.is_finite() && origin.is_finite() && ns.is_finite()) {
            return None;
        }
        let z0 = if ns.dot(out) < 0.0 { -ns } else { ns };
        // Pass 1 about the averaged normal; pass 2 about the fitted surface's normal under the origin, from the
        // surface's point there.
        let orient = orientation(patch, anchor, z0);
        let part = patch.part[patch.tv[anchor as usize][0] as usize];
        let (k1, x1, y1, _, _) = fit_in(patch, part, origin, z0, right, PROXY_RADIUS * half, pressed, &orient)?;
        let o = origin + z0 * k1[0];
        let z = (z0 - x1 * k1[1] - y1 * k1[2]).try_normalize()?;
        let (k, xf, yf, radius, verts) = fit_in(patch, part, o, z, right, PROXY_RADIUS * half, pressed, &orient)?;
        // The fitted surface's point under the origin and its normal (pass 2's slope at the origin is small but not 0).
        let o = o + z * k[0];
        let zn = (z - xf * k[1] - yf * k[2]).try_normalize()?;
        // The picture's right and up on the tangent plane: carried along the view (S4b), else by the shortest arc.
        let (x, y) = view.and_then(|v| base::oblique_axes(right, up, zn, v)).unwrap_or_else(|| {
            let r = glam::DQuat::from_rotation_arc(out.normalize(), zn) * right;
            let r = perp(r, zn);
            (r, zn.cross(r))
        });
        // The quadric in the new frame (x, y, zn) at o: refitted is not needed for continuity; re-expressed by sampling
        // pass 2's surface on a small stencil and solving the 6 x 6 system exactly (the frames differ by a turn about
        // the axis and the tilt `k[1], k[2]`, a few degrees).
        let mut rows = Vec::with_capacity(25);
        for j in -2..=2 {
            for i in -2..=2 {
                let (u, v) = (i as f64 * 0.25 * radius, j as f64 * 0.25 * radius);
                let p = o + xf * u + yf * v + z * (eval(&k, u, v) - k[0]);
                let q = p - o;
                rows.push(DVec3::new(q.dot(x), q.dot(y), q.dot(zn)) / radius);
            }
        }
        let kn = wls(&rows, &[1.0; 25])?;
        let k = [kn[0] * radius, kn[1], kn[2], kn[3] / radius, kn[4] / radius, kn[5] / radius];
        let kmin = normal_curvature(patch, part, o, x, y, zn, radius, pressed, &orient).unwrap_or(f64::NAN);
        let mut px = Proxy { o, x, y, z: zn, k, verts, steep_share: 0.0, slope: 0.0, half, kmin, orient };
        px.slope = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .iter()
            .map(|&(a, b)| px.grad(a * footprint[0], b * footprint[1]).length())
            .fold(0.0f64, f64::max);
        // The steep facets' share of the surface round the picture (within the footprint's half diagonal of the axis,
        // near the surface, facing it).
        let (mut total, mut steep) = (0.0f64, 0.0f64);
        let cos_steep = STEEP_DEG.to_radians().cos();
        for t in 0..patch.tv.len() {
            if patch.degenerate(t as u32) || pressed.get(t).copied().unwrap_or(false) {
                continue;
            }
            let p = patch.corners(t as u32);
            let c = px.local((p[0] + p[1] + p[2]) / 3.0);
            if (c.x * c.x + c.y * c.y).sqrt() > half || (c.z - px.height(c.x, c.y)).abs() > half {
                continue;
            }
            let f = patch.geo[t].dot(px.normal(c.x, c.y)) * f64::from(px.orient[t]);
            if f < FACING_MIN {
                continue;
            }
            let a = 0.5 * (p[1] - p[0]).cross(p[2] - p[0]).length();
            total += a;
            if f < cos_steep {
                steep += a;
            }
        }
        px.steep_share = if total > 0.0 { steep / total } else { 1.0 };
        Some(px)
    }

    /// Whether the smooth surface lays the picture (no sharp feature round it, not too steep within it).
    pub(super) fn usable(&self) -> bool {
        self.steep_share <= STEEP_SHARE && self.slope <= MAX_SLOPE && self.k.iter().all(|v| v.is_finite())
    }

    /// How far the surface bends across the footprint's half diagonal in its less curved direction (radians: the smaller
    /// principal curvature's magnitude x the half diagonal; the curvature from the facets' normals, `normal_curvature`,
    /// else the quadric's at the origin).
    pub(super) fn bend(&self) -> f64 {
        if self.kmin.is_finite() {
            return self.kmin * self.half;
        }
        let k = &self.k;
        // The Hessian [[2 k3, k4], [k4, 2 k5]]: eigenvalues m +- d.
        let (m, d) = (k[3] + k[5], ((k[3] - k[5]).powi(2) + k[4] * k[4]).sqrt());
        (m + d).abs().min((m - d).abs()) * self.half
    }

    /// Whether the surface is developable round the picture (`DEVELOPABLE_BEND`).
    pub(super) fn developable(&self) -> bool {
        self.bend() <= DEVELOPABLE_BEND
    }

    /// `p - o` in the frame.
    pub(super) fn local(&self, p: DVec3) -> DVec3 {
        let q = p - self.o;
        DVec3::new(q.dot(self.x), q.dot(self.y), q.dot(self.z))
    }

    fn height(&self, x: f64, y: f64) -> f64 {
        eval(&self.k, x, y)
    }

    fn grad(&self, x: f64, y: f64) -> DVec2 {
        let k = &self.k;
        DVec2::new(k[1] + 2.0 * k[3] * x + k[4] * y, k[2] + k[4] * x + 2.0 * k[5] * y)
    }

    /// The surface's unit normal (world) over the frame point `(x, y)`.
    fn normal(&self, x: f64, y: f64) -> DVec3 {
        let g = self.grad(x, y);
        (self.z - self.x * g.x - self.y * g.y).normalize_or_zero()
    }

    /// The picture point of the surface over the frame point `(x, y)`: along the straight line from the centre, at the
    /// length of the surface curve over it (8-point Gauss-Legendre of `sqrt(1 + H'(t)^2)`); and that length.
    pub(super) fn picture_at(&self, x: f64, y: f64) -> (DVec2, f64) {
        let r = (x * x + y * y).sqrt();
        if r.is_nan() || r <= 0.0 {
            return (DVec2::ZERO, 0.0);
        }
        let (a, b) = (x / r, y / r);
        let k = &self.k;
        // H along the line: k0 + t (k1 a + k2 b) + t^2 (k3 a^2 + k4 a b + k5 b^2).
        let (lin, sq) = (k[1] * a + k[2] * b, k[3] * a * a + k[4] * a * b + k[5] * b * b);
        let f = |t: f64| (1.0 + (lin + 2.0 * sq * t).powi(2)).sqrt();
        let h = 0.5 * r;
        let s: f64 = GL_X.iter().zip(&GL_W).map(|(&gx, &gw)| gw * (f(h * (1.0 - gx)) + f(h * (1.0 + gx)))).sum::<f64>() * h;
        (DVec2::new(a, b) * s, s)
    }

    /// The layout of the patch: every triangle of the anchor's part reached from the anchor triangle (`anchor`) over
    /// triangles that meet the footprint (`footprint`), face the surface and lie near it (with Jump small gaps, `jump`,
    /// such triangles of the other parts too), each corner at the picture point of the surface along the axis from it.
    pub(super) fn lay(&self, patch: &Patch, anchor: u32, footprint: [f64; 2], jump: bool, pressed: &[bool]) -> ProxyLaid {
        let (ntri, nv) = (patch.tv.len(), patch.pos.len());
        let half = (footprint[0] * footprint[0] + footprint[1] * footprint[1]).sqrt();
        let mut at: Vec<Option<(DVec2, f64)>> = vec![None; nv];
        let corner = |v: u32, at: &mut Vec<Option<(DVec2, f64)>>| -> (DVec2, f64) {
            *at[v as usize].get_or_insert_with(|| {
                let l = self.local(patch.pos[v as usize]);
                self.picture_at(l.x, l.y)
            })
        };
        let cos_steep = STEEP_DEG.to_radians().cos();
        // 0 = not looked at, 1 = stored, 2 = refused.
        let mut state = vec![0u8; ntri];
        let mut out = ProxyLaid { tris: Vec::new(), stored: vec![false; ntri], steep: vec![false; ntri], flip: vec![false; ntri], orient: vec![0; ntri] };
        let mut look = |t: u32, state: &mut Vec<u8>, at: &mut Vec<Option<(DVec2, f64)>>, force: bool| -> bool {
            if state[t as usize] != 0 {
                return state[t as usize] == 1;
            }
            let c = patch.tv[t as usize];
            let qs = c.map(|v| corner(v, at));
            let q = qs.map(|e| e.0);
            let p = patch.corners(t);
            let cl = self.local((p[0] + p[1] + p[2]) / 3.0);
            let n = self.normal(cl.x, cl.y);
            let geo = patch.geo[t as usize];
            let facing = geo.dot(n) * f64::from(self.orient[t as usize]);
            let ok = q.iter().all(|e| e.is_finite())
                && super::relax::meets(&q, footprint)
                && (patch.degenerate(t) || facing >= FACING_MIN)
                && (cl.z - self.height(cl.x, cl.y)).abs() <= half;
            if !(ok || force) {
                state[t as usize] = 2;
                return false;
            }
            state[t as usize] = 1;
            let ti = t as usize;
            out.stored[ti] = true;
            out.orient[ti] = self.orient[ti];
            out.steep[ti] = !patch.degenerate(t) && (facing < cos_steep || pressed.get(ti).copied().unwrap_or(false));
            let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
            out.flip[ti] = !patch.degenerate(t) && !out.steep[ti] && area * out.orient[ti] as f64 <= 0.0;
            out.tris.push((t, q, qs.map(|e| e.1)));
            true
        };
        // The anchor's part: flooded from the anchor triangle over shared edges.
        let mut queue = vec![anchor];
        look(anchor, &mut state, &mut at, true);
        while let Some(t) = queue.pop() {
            for k in 0..3 {
                for (u, _) in patch.across(t, k) {
                    if state[u as usize] == 0 && look(u, &mut state, &mut at, false) {
                        queue.push(u);
                    }
                }
            }
        }
        // Jump small gaps: the other parts' triangles under the picture, pressed with it.
        if jump {
            let part = patch.part[patch.tv[anchor as usize][0] as usize];
            for t in 0..ntri as u32 {
                if state[t as usize] == 0 && patch.part[patch.tv[t as usize][0] as usize] != part {
                    look(t, &mut state, &mut at, false);
                }
            }
        }
        out.tris.sort_by_key(|e| e.0);
        out
    }
}
