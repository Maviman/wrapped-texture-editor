// Owner: steady wrap, packages S2, S3 and S4 (docs/plans/STEADY_WRAP_PLAN.md 3.3, 3.4, 3.5, 3.6; ARCHITECTURE.md 6.5a
// "Steady wrap"). The base surface under a steady wrapped stamp's picture: a robust quadric height field fitted to the
// triangles in a capsule round the stamp's axis (B1), and the small raised or sunken parts on it (islands, B2): their
// detection (S2) and their pressing onto the base (S3: a welded island re-embedded through `Patch.pos`, a separate part
// with Jump small gaps projected after the relaxation). `wrap_param_from` decides from these which layout a steady
// build takes (plan 3.4, cases A-D). S4 (B3): levelling, a rigid turn of the relaxed layout about the picture's centre
// that zeroes its mean angle against the stamp's frame near the centre. A child module of `wrap_param` (like
// `wrap_relax`): it reads the welded graph and the patch.
//
// Choices the plan leaves open, documented at the items below:
// - The fit is built in units of `r_f` (`x / r_f`, `y / r_f`, `h / r_f`) and its coefficients are kept in those units,
//   so the regularity test of the Cholesky solve (relative to the largest diagonal element) does not depend on the
//   model's units (check-S1 finding 1 was this fault in the probe).
// - The capsule is gathered with a row of spheres along its axis (radius 1.5 r_f, 2 r_f apart; at most 65 spheres, so
//   a capsule longer than 64 r_f takes wider ones, see `capsule`) instead of the one sphere of radius sqrt(r_f^2 + L^2)
//   that holds it: every triangle whose centroid lies in the capsule is in one of them, so the filtered set is the
//   same, and a picture much longer than wide does not query a sphere twice its length round its centre.
// - A triangle's centroid, area and normal come from the welded graph's positions (the patch's geometry).
//
// Deterministic: f64, serial, ascending triangle id; no map iteration decides an order.

use std::collections::BTreeMap;

use glam::{DVec2, DVec3};

use super::relax::SeamEdge;
use super::{NONE, Patch, WrapMesh, edge_of, tri_geo};
use crate::bvh::Bvh;
use crate::footprint::solve_spd;
use crate::ids::TriId;
use crate::mesh::MeshData;
use crate::stamp::Projector;

/// The capsule's radius over the smaller bucketed reach (`r_f`).
pub const BASE_RADIUS: f64 = 0.9;
/// The capsule's half length along the axis over the larger bucketed reach (`L`).
pub const BASE_HALF_LEN: f64 = 2.0;
/// The fit is refused when its inliers hold less than this share of the fit set's projected area.
pub const BASE_MIN_INLIER: f64 = 0.5;
/// The fit is refused when its inliers' projected area is under this share of the disc `pi r_f^2`.
pub const BASE_MIN_DISC: f64 = 0.3;
/// The fit is refused when the weighted RMS height residual of the whole fit set exceeds this times `r_f`.
pub const BASE_MAX_RMS: f64 = 0.15;
/// Tukey's biweight constant of the robust rounds.
pub const TUKEY_C: f64 = 4.685;
/// Height flag: a vertex this many `sigma_h` off the fitted surface is high ...
pub const ISLAND_SIGMA: f64 = 4.0;
/// ... and at least this times `r_f` off it.
pub const ISLAND_MIN_H: f64 = 0.02;
/// Slope flag: a triangle whose normal is more than this many degrees from the blurred normal.
pub const ISLAND_SLOPE_DEG: f64 = 60.0;
/// Slope flag: the blur grid's cell over `r_f`.
pub const BLUR_CELL: f64 = 0.5;
/// Slope flag: the blurred normal counts only when its length (the summed area-weighted normals over the summed area)
/// is at least this.
pub const BLUR_MIN: f64 = 0.3;
/// An island's rim may enclose at most this share of the picture's bucketed footprint `4 reach[0] reach[1]`.
pub const ISLAND_MAX_AREA: f64 = 0.20;
/// S3 (plan 3.5 item 5): the re-embedding's Gauss-Seidel sweeps stop when the largest move is under this times `r_f` ...
pub const EMBED_TOL: f64 = 1e-10;
/// ... or after this many sweeps.
pub const EMBED_SWEEPS: u32 = 2000;
/// S4 (plan 3.6, levelling): the window's radius over the smaller bucketed reach (a triangle's weight falls to 0 there).
/// Smooth over facets (2026-12-03): the view levelling of a layout the smooth surface laid takes it over the larger
/// reach (`level_rho`'s `wide`): the window covers the picture's length, so the turn follows the whole picture's look.
pub const LEVEL_WINDOW: f64 = 0.5;
/// S4: no turn when the layout's mean angle is at most this many degrees.
pub const LEVEL_MIN_DEG: f64 = 0.25;
/// S4: the turn is at most this many degrees (and at most `asin(min(1, 0.5 across / along))` of the bucketed reach).
pub const LEVEL_MAX_DEG: f64 = 15.0;
/// S4b (levelling seen along the lock's view): the sample grid's points per window radius (the grid's spacing is the
/// window's radius over this; about `pi LEVEL_GRID^2` points lie in the window).
pub const LEVEL_GRID: u32 = 8;
/// The fit set takes the triangles facing the axis (`geo . z > 0`); the feature set also those within this of
/// edge-on (`geo . z > -0.2`: an antenna's sides belong to it, the far side of a shell does not).
const FEATURE_FACING: f64 = -0.2;
/// Most sphere spacings along the capsule (a longer capsule takes this many, each longer than `r_f`).
const CAPSULE_SPHERES: f64 = 64.0;

/// One triangle near the axis: mesh id, centroid relative to the frame origin, area and unit normal (zero when
/// degenerate), from the welded graph.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Near {
    pub(crate) t: TriId,
    pub(crate) c: DVec3,
    pub(crate) area: f64,
    pub(crate) geo: DVec3,
}

/// Every visible triangle the welded graph keeps whose centroid lies in the capsule round the axis `z` through `o`:
/// within `r_f` of the axis and within `len` along it (plan 3.3 step 1); ascending id.
fn capsule(mesh: &MeshData, bvh: &Bvh, g: &WrapMesh, o: DVec3, z: DVec3, r_f: f64, len: f64) -> Vec<Near> {
    let mut ids: Vec<TriId> = Vec::new();
    let mut found: Vec<(TriId, f32)> = Vec::new();
    let mut query = |centre: DVec3, radius: f64| {
        let c = centre.as_vec3();
        if c.is_finite() && radius.is_finite() {
            bvh.query_sphere_dist(mesh, c, radius as f32, &mut found);
            #[cfg(test)]
            capsule_hits::add(found.len());
            ids.extend(found.iter().map(|e| e.0));
        }
    };
    if !(r_f > 0.0 && len >= 0.0 && r_f.is_finite() && len.is_finite()) {
        return Vec::new();
    }
    // Centres 2 s apart from -len to len and beyond, s = r_f: a centroid within r_f of the axis lies within s along it of
    // a centre, so within sqrt(r_f^2 + s^2) = sqrt(2) r_f < 1.5 r_f of it. A capsule longer than CAPSULE_SPHERES r_f
    // (a picture about 29 times longer than wide, a long text line) takes CAPSULE_SPHERES + 1 centres, s = len /
    // CAPSULE_SPHERES, radius 1.5 sqrt((r_f^2 + s^2) / 2) >= 1.06 sqrt(r_f^2 + s^2): one sphere of radius
    // sqrt(r_f^2 + len^2) round the whole capsule returned up to 4.4 times the legacy collect's candidates on a surface
    // across the axis (check-S2.md).
    let s = if len / r_f > CAPSULE_SPHERES { len / CAPSULE_SPHERES } else { r_f };
    let radius = if s == r_f { 1.5 * r_f } else { 1.5 * (0.5 * (r_f * r_f + s * s)).sqrt() };
    let steps = ((2.0 * len) / (2.0 * s)).ceil() as i64;
    for j in 0..=steps {
        query(o + z * (-len + 2.0 * s * j as f64), radius);
    }
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .filter_map(|t| {
            if g.collapsed(t) {
                return None;
            }
            let p = g.corners[t as usize].map(|v| g.pos[v as usize]);
            let c = (p[0] + p[1] + p[2]) / 3.0 - o;
            let along = c.dot(z);
            if (c - z * along).length() > r_f || along.abs() > len {
                return None;
            }
            let area = 0.5 * (p[1] - p[0]).cross(p[2] - p[0]).length();
            Some(Near { t, c, area, geo: tri_geo(p) })
        })
        .collect()
}

/// The quadric's features at `(X, Y)` (units of `r_f`).
fn quad(x: f64, y: f64) -> [f64; 6] {
    [1.0, x, y, x * x, x * y, y * y]
}

fn eval(k: &[f64; 6], x: f64, y: f64) -> f64 {
    quad(x, y).iter().zip(k).map(|(a, b)| a * b).sum()
}

/// Weighted least squares of the quadric over `rows` (`(X, Y, H)`) with weights `w` (6 x 6 normal equations in row
/// order, Cholesky); `None` when singular.
fn wls(rows: &[DVec3], w: &[f64]) -> Option<[f64; 6]> {
    let mut a = [0.0f64; 36];
    let mut b = [0.0f64; 6];
    for (r, &wi) in rows.iter().zip(w) {
        if wi == 0.0 {
            continue;
        }
        let f = quad(r.x, r.y);
        for i in 0..6 {
            b[i] += wi * f[i] * r.z;
            for j in 0..6 {
                a[i * 6 + j] += wi * f[i] * f[j];
            }
        }
    }
    let k = solve_spd(&a, &b, 6)?;
    Some([k[0], k[1], k[2], k[3], k[4], k[5]])
}

/// The weighted median of `v` (value, weight): the first value (ascending, stable) at which the running weight reaches
/// half the total.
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

/// One pass of the fit (plan 3.3 step 2) in the frame `(x, y, z)` at `o`.
struct Pass {
    frame: [DVec3; 3],
    near: Vec<Near>,
    /// Per `near`: in the fit set (`geo . z > 0`).
    fit: Vec<bool>,
    /// Per fit-set triangle (in `near` order): its centroid `(X, Y, H)` (units of `r_f`), base weight
    /// (`area x geo . z`), final weight and residual `H - fit` (units of `r_f`).
    rows: Vec<DVec3>,
    base_w: Vec<f64>,
    w: Vec<f64>,
    res: Vec<f64>,
    k: [f64; 6],
}

/// Plan 3.3 steps 1-2: collect the capsule round `z` and fit the quadric (three Tukey rounds); `Err(why)` when fewer than
/// 6 fit triangles or a singular system.
#[allow(clippy::too_many_arguments)]
fn fit_pass(mesh: &MeshData, bvh: &Bvh, g: &WrapMesh, o: DVec3, frame: [DVec3; 3], r_f: f64, len: f64, diag: f64) -> Result<Pass, &'static str> {
    let [x, y, z] = frame;
    let near = capsule(mesh, bvh, g, o, z, r_f, len);
    let fit: Vec<bool> = near.iter().map(|n| n.geo.dot(z) > 0.0).collect();
    let (mut rows, mut base_w) = (Vec::new(), Vec::new());
    for (n, _) in near.iter().zip(&fit).filter(|e| *e.1) {
        rows.push(DVec3::new(n.c.dot(x), n.c.dot(y), n.c.dot(z)) / r_f);
        base_w.push(n.area * n.geo.dot(z));
    }
    if rows.len() < 6 {
        return Err("fewer than 6 fit triangles");
    }
    let mut w = base_w.clone();
    // S3 (build-S3.md): the Tukey rounds start from the weighted median height (a level plane), not from the least
    // squares fit of every triangle: an island covering 10 % or more of the footprint (16 % of the disc) pulled that
    // fit half way up, its scale took the island in, and three rounds never let it go (a plateau at 19 % of the
    // footprint, plan S3's size test, was never found: the plan's 20 % rule, D6, was out of reach).
    let mut start: Vec<(f64, f64)> = rows.iter().zip(&base_w).map(|(r, &bw)| (r.z, bw)).collect();
    let mut k = [weighted_median(&mut start), 0.0, 0.0, 0.0, 0.0, 0.0];
    let floor = 1e-6 * diag / r_f;
    for _ in 0..3 {
        let mut dev: Vec<(f64, f64)> = rows.iter().zip(&base_w).map(|(r, &bw)| ((r.z - eval(&k, r.x, r.y)).abs(), bw)).collect();
        let s = (1.4826 * weighted_median(&mut dev)).max(floor);
        w = rows
            .iter()
            .zip(&base_w)
            .map(|(r, &bw)| {
                let u = (r.z - eval(&k, r.x, r.y)) / (TUKEY_C * s);
                if u.abs() < 1.0 { bw * (1.0 - u * u).powi(2) } else { 0.0 }
            })
            .collect();
        k = wls(&rows, &w).ok_or("singular")?;
    }
    let res = rows.iter().map(|r| r.z - eval(&k, r.x, r.y)).collect();
    Ok(Pass { frame, near, fit, rows, base_w, w, res, k })
}

/// The base surface under a steady stamp (plan 3.3). The numbers behind `ok` (`rms`, the shares, `fit_tris`, `len`) are
/// read by the tests and the measurements only.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct BaseFit {
    /// The fit is usable (`base_ok`).
    pub(crate) ok: bool,
    /// Why not (empty when usable).
    pub(crate) why: &'static str,
    /// The frame's origin (the stamp's origin) and axes `(x', y', z')`; `z'` = `nbar`. The stamp's own axes when the
    /// first pass failed.
    pub(crate) origin: DVec3,
    pub(crate) frame: [DVec3; 3],
    /// The quadric `H = k . (1, X, Y, X^2, X Y, Y^2)` in units of `r_f`.
    pub(crate) k: [f64; 6],
    /// The axis cut with the fitted surface.
    pub(crate) o_star: DVec3,
    /// Robust height scale of the inliers (world units).
    pub(crate) sigma_h: f64,
    /// Weighted RMS residual of the whole fit set over `r_f`; the inliers' share of the fit set's projected area; their
    /// projected area over `pi r_f^2`; the fit set's size.
    pub(crate) rms: f64,
    pub(crate) inlier_share: f64,
    pub(crate) disc_share: f64,
    pub(crate) fit_tris: usize,
    pub(crate) r_f: f64,
    pub(crate) len: f64,
    /// The second pass's capsule (ascending id) and per triangle its final Tukey weight (0: an outlier, or not in the
    /// fit set) and whether it is in the fit set.
    pub(crate) near: Vec<Near>,
    pub(crate) weight: Vec<f64>,
    pub(crate) in_fit: Vec<bool>,
    /// Per `near` triangle its base weight (`area x geo . z`, 0 outside the fit set) and residual over `r_f` (0 outside
    /// the fit set): the terms of `rms`.
    pub(crate) base_w: Vec<f64>,
    pub(crate) res: Vec<f64>,
    /// Hand test 27 (2026-12-03): `rms` without the pressed raised parts (`analyse`); NaN when not needed (the fit was
    /// usable on `rms` alone or refused for another reason).
    pub(crate) rms_pressed: f64,
}

impl BaseFit {
    /// `p - origin` in the fit frame.
    pub(crate) fn local(&self, p: DVec3) -> DVec3 {
        let q = p - self.origin;
        DVec3::new(q.dot(self.frame[0]), q.dot(self.frame[1]), q.dot(self.frame[2]))
    }

    /// The fitted surface's height at frame coordinates `(x, y)` (world units).
    pub(crate) fn height(&self, x: f64, y: f64) -> f64 {
        self.r_f * eval(&self.k, x / self.r_f, y / self.r_f)
    }

    /// The height of world point `p` over the fitted surface (along `z'`).
    pub(crate) fn off(&self, p: DVec3) -> f64 {
        let l = self.local(p);
        l.z - self.height(l.x, l.y)
    }

    /// `nbar`.
    pub(crate) fn nbar(&self) -> DVec3 {
        self.frame[2]
    }
}

/// Plan 3.3: the base fit of the steady stamp `p` with bucketed reach `reach`.
pub(crate) fn base_fit(mesh: &MeshData, bvh: &Bvh, g: &WrapMesh, p: &Projector, reach: [f64; 2]) -> BaseFit {
    let diag = g.diag;
    let (right, up, out) = p.axes();
    let (right, up, out) = (right.as_dvec3(), up.as_dvec3(), out.as_dvec3());
    let origin = p.origin.as_dvec3();
    let r_f = BASE_RADIUS * reach[0].min(reach[1]);
    let len = BASE_HALF_LEN * reach[0].max(reach[1]);
    let bad = |why: &'static str, frame: [DVec3; 3]| BaseFit {
        ok: false,
        why,
        origin,
        frame,
        k: [0.0; 6],
        o_star: origin,
        sigma_h: 0.0,
        rms: f64::NAN,
        inlier_share: 0.0,
        disc_share: 0.0,
        fit_tris: 0,
        r_f,
        len,
        near: Vec::new(),
        weight: Vec::new(),
        in_fit: Vec::new(),
        base_w: Vec::new(),
        res: Vec::new(),
        rms_pressed: f64::NAN,
    };
    if !(r_f > 0.0 && r_f.is_finite() && origin.is_finite()) {
        return bad("no reach", [right, up, out]);
    }
    // Pass 1 in the stamp's frame.
    let first = match fit_pass(mesh, bvh, g, origin, [right, up, out], r_f, len, diag) {
        Ok(f) => f,
        Err(why) => return bad(why, [right, up, out]),
    };
    // Step 3: the fitted normal at the axis, then pass 2 round it.
    let z2 = (out - right * first.k[1] - up * first.k[2]).normalize_or_zero();
    let x2 = (right - z2 * right.dot(z2)).try_normalize().or_else(|| (up - z2 * up.dot(z2)).try_normalize()).unwrap_or(DVec3::ZERO);
    if z2 == DVec3::ZERO || x2 == DVec3::ZERO {
        return bad("singular", [right, up, out]);
    }
    let frame = [x2, z2.cross(x2), z2];
    let pass = match fit_pass(mesh, bvh, g, origin, frame, r_f, len, diag) {
        Ok(f) => f,
        Err(why) => return bad(why, frame),
    };
    // Step 4: the results.
    let total: f64 = pass.base_w.iter().sum();
    let inlier_w: f64 = pass.base_w.iter().zip(&pass.w).filter(|e| *e.1 > 0.0).map(|e| *e.0).sum();
    let mut dev: Vec<(f64, f64)> = pass.res.iter().zip(&pass.base_w).zip(&pass.w).filter(|e| *e.1 > 0.0).map(|((r, bw), _)| (r.abs(), *bw)).collect();
    let sigma_h = (1.4826 * weighted_median(&mut dev) * r_f).max(1e-4 * diag);
    let rms = if total > 0.0 { (pass.res.iter().zip(&pass.base_w).map(|(r, bw)| bw * r * r).sum::<f64>() / total).sqrt() } else { f64::NAN };
    let inlier_share = if total > 0.0 { inlier_w / total } else { 0.0 };
    let disc_share = inlier_w / (std::f64::consts::PI * r_f * r_f);
    let mut weight = vec![0.0f64; pass.near.len()];
    let (mut base_w, mut res) = (vec![0.0f64; pass.near.len()], vec![0.0f64; pass.near.len()]);
    let mut row = 0;
    for (i, &f) in pass.fit.iter().enumerate() {
        if f {
            weight[i] = pass.w[row];
            base_w[i] = pass.base_w[row];
            res[i] = pass.res[row];
            row += 1;
        }
    }
    let mut fit = BaseFit {
        ok: true,
        why: "",
        origin,
        frame: pass.frame,
        k: pass.k,
        o_star: origin + z2 * (pass.k[0] * r_f),
        sigma_h,
        rms,
        inlier_share,
        disc_share,
        fit_tris: pass.rows.len(),
        r_f,
        len,
        near: pass.near,
        weight,
        in_fit: pass.fit,
        base_w,
        res,
        rms_pressed: f64::NAN,
    };
    // Step 5 (a NaN share or residual refuses the fit).
    if inlier_share.is_nan() || inlier_share < BASE_MIN_INLIER {
        fit.ok = false;
        fit.why = "inlier weight";
    } else if disc_share.is_nan() || disc_share < BASE_MIN_DISC {
        fit.ok = false;
        fit.why = "disc share";
    } else if rms.is_nan() || rms > BASE_MAX_RMS {
        fit.ok = false;
        fit.why = "rms";
    }
    fit
}

/// The features of the base (plan 3.5 items 1-4): per `BaseFit::near` triangle whether it is in the feature set,
/// flagged (height or slope) and on the base; the seed; the islands accepted (welded) and how many were refused.
#[derive(Clone, Debug, Default)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Features {
    pub(crate) feature: Vec<bool>,
    pub(crate) flagged: Vec<bool>,
    pub(crate) base: Vec<bool>,
    /// The legacy anchor Lg when it is an unflagged inlier, else the unflagged inlier triangle nearest the axis (index
    /// into `near`).
    pub(crate) seed: Option<usize>,
    /// Accepted welded islands: their triangles (indices into `near`, ascending).
    pub(crate) islands: Vec<Vec<usize>>,
    /// Components with a flagged triangle that are not accepted islands: their triangles (indices into `near`,
    /// ascending; S3: so that a refused component that is a projected part, plan 3.5 item 8, is not counted).
    pub(crate) refused_comps: Vec<Vec<usize>>,
}

/// The index of mesh triangle `t` in `near` (ascending id).
fn index_of(near: &[Near], t: TriId) -> Option<usize> {
    near.binary_search_by_key(&t, |n| n.t).ok()
}

/// The mesh triangles across each edge of mesh triangle `t` in the welded graph: per corner `k` the other half-edges of
/// the edge opposite it (their triangles), ascending.
fn across(g: &WrapMesh, t: TriId, k: usize) -> impl Iterator<Item = TriId> + '_ {
    let e = g.he_edge[t as usize * 3 + k];
    let hes: &[u32] = if e == NONE { &[] } else { g.edge_hes(e) };
    hes.iter().map(|&h| h / 3).filter(move |&u| u != t)
}

/// Plan 3.5 items 1-4 on a usable base fit. `lg` = the legacy anchor triangle (Lg of plan 3.4), when known.
pub(crate) fn features(fit: &BaseFit, g: &WrapMesh, reach: [f64; 2], lg: Option<TriId>) -> Features {
    let near = &fit.near;
    let n = near.len();
    let z = fit.nbar();
    let feature: Vec<bool> = near.iter().map(|t| t.geo.dot(z) > FEATURE_FACING).collect();
    // 1. Height flag: a corner more than max(ISLAND_SIGMA sigma_h, ISLAND_MIN_H r_f) off the fitted surface.
    let limit = (ISLAND_SIGMA * fit.sigma_h).max(ISLAND_MIN_H * fit.r_f);
    let high = |v: u32| fit.off(g.pos[v as usize]).abs() > limit;
    let mut flagged: Vec<bool> = (0..n).map(|i| feature[i] && g.corners[near[i].t as usize].iter().any(|&v| high(v))).collect();
    // 2. Slope flag: the area-weighted normals summed per grid cell (cells in sorted key order, triangles in id order),
    // the blurred normal of a triangle = the sum over the 27 cells round its centroid's over their area.
    let cell = BLUR_CELL * fit.r_f;
    let key = |c: DVec3| -> [i64; 3] { [(c.x / cell).floor() as i64, (c.y / cell).floor() as i64, (c.z / cell).floor() as i64] };
    let mut grid: BTreeMap<[i64; 3], (DVec3, f64)> = BTreeMap::new();
    for (i, t) in near.iter().enumerate() {
        if feature[i] {
            let e = grid.entry(key(t.c)).or_insert((DVec3::ZERO, 0.0));
            e.0 += t.geo * t.area;
            e.1 += t.area;
        }
    }
    // The blurred normal depends only on the cell: once per occupied cell (the 27 cells in a fixed order).
    let blurred: BTreeMap<[i64; 3], DVec3> = grid
        .keys()
        .map(|k| {
            let (mut sum, mut area) = (DVec3::ZERO, 0.0);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(e) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                            sum += e.0;
                            area += e.1;
                        }
                    }
                }
            }
            (*k, if area > 0.0 { sum / area } else { DVec3::ZERO })
        })
        .collect();
    let cos_slope = ISLAND_SLOPE_DEG.to_radians().cos();
    for i in 0..n {
        if !feature[i] || flagged[i] || near[i].geo == DVec3::ZERO {
            continue;
        }
        let ns = blurred.get(&key(near[i].c)).copied().unwrap_or(DVec3::ZERO);
        let len = ns.length();
        if len >= BLUR_MIN && near[i].geo.dot(ns / len) < cos_slope {
            flagged[i] = true;
        }
    }
    // 3. The seed (the unflagged inlier nearest the axis; ties: nearer the fitted surface, then the lower id) and the
    // base (the unflagged feature triangles joined to it over welded edges). check-S2: when Lg is itself an unflagged
    // inlier the centre lies on the base, and Lg is the seed. Two parallel layers in the capsule (a separate panel or
    // decal plate a little in front of the body) are both inliers of the fit between them, and the triangle nearest
    // the axis could lie on the hidden layer behind: Lg on the plate was then off the base (case D) and the picture
    // went onto the body behind the plate, for some centres and not for others.
    let usable = |i: usize| fit.in_fit[i] && fit.weight[i] > 0.0 && !flagged[i];
    let seed = lg.and_then(|t| index_of(near, t)).filter(|&i| usable(i)).or_else(|| {
        let mut seed: Option<(f64, f64, usize)> = None;
        for i in (0..n).filter(|&i| usable(i)) {
            let c = near[i].c;
            let radial = (c - z * c.dot(z)).length();
            let h = fit.off(fit.origin + c).abs();
            if seed.is_none_or(|(r, hh, _)| radial < r || (radial == r && h < hh)) {
                seed = Some((radial, h, i));
            }
        }
        seed.map(|s| s.2)
    });
    let mut base = vec![false; n];
    if let Some(s) = seed {
        base[s] = true;
        let mut stack = vec![s];
        while let Some(i) = stack.pop() {
            for k in 0..3 {
                for u in across(g, near[i].t, k) {
                    if let Some(j) = index_of(near, u)
                        && feature[j]
                        && !flagged[j]
                        && !base[j]
                    {
                        base[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
    }
    // 3-4. The other feature triangles' components over welded edges, each tested as a welded island.
    let mut comp = vec![NONE; n];
    let mut islands = Vec::new();
    let mut refused_comps = Vec::new();
    let max_area = ISLAND_MAX_AREA * 4.0 * reach[0] * reach[1];
    for start in 0..n {
        if !feature[start] || base[start] || comp[start] != NONE {
            continue;
        }
        let id = start as u32;
        comp[start] = id;
        let mut members = vec![start];
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            for k in 0..3 {
                for u in across(g, near[i].t, k) {
                    if let Some(j) = index_of(near, u)
                        && feature[j]
                        && !base[j]
                        && comp[j] == NONE
                    {
                        comp[j] = id;
                        members.push(j);
                        stack.push(j);
                    }
                }
            }
        }
        members.sort_unstable();
        if !members.iter().any(|&i| flagged[i]) {
            continue;
        }
        if island_ok(fit, g, near, &members, &comp, id, &base, max_area) {
            islands.push(members);
        } else {
            refused_comps.push(members);
        }
    }
    Features { feature, flagged, base, seed, islands, refused_comps }
}

/// Plan 3.5 item 4: a component (`members`, ascending, all with component id `id`) is an accepted welded island when
/// every border edge is shared with exactly one base triangle and the border edges form one closed loop (the rim); it
/// is manifold with disc topology (`V - E + F = 1`); no triangle of it has a neighbour outside the feature set (a border
/// edge's other side is base, so it is in the feature set); and the rim encloses at most `max_area` in the fit frame.
/// (Whether it holds a flagged triangle is tested by the caller.)
#[allow(clippy::too_many_arguments)]
fn island_ok(fit: &BaseFit, g: &WrapMesh, near: &[Near], members: &[usize], comp: &[u32], id: u32, base: &[bool], max_area: f64) -> bool {
    let mut verts: Vec<u32> = Vec::new();
    let mut edges = 0usize;
    let mut rim: Vec<[u32; 2]> = Vec::new();
    for &i in members {
        let t = near[i].t;
        let c = g.corners[t as usize];
        verts.extend(c);
        for k in 0..3 {
            let e = g.he_edge[t as usize * 3 + k];
            if e == NONE {
                return false;
            }
            let hes = g.edge_hes(e);
            let inside: Vec<u32> = hes.iter().copied().filter(|&h| index_of(near, h / 3).is_some_and(|j| comp[j] == id)).collect();
            // Each undirected edge once: at its first half-edge inside the component.
            if inside.first() != Some(&(t * 3 + k as u32)) {
                continue;
            }
            edges += 1;
            let others: Vec<u32> = hes.iter().map(|&h| h / 3).filter(|&u| index_of(near, u).is_none_or(|j| comp[j] != id)).collect();
            match (inside.len(), others.len()) {
                (2, 0) => {}
                (1, 1) => {
                    if !index_of(near, others[0]).is_some_and(|j| base[j]) {
                        return false;
                    }
                    rim.push(edge_of(c, k));
                }
                _ => return false,
            }
        }
    }
    verts.sort_unstable();
    verts.dedup();
    if verts.len() as i64 - edges as i64 + members.len() as i64 != 1 || rim.len() < 3 {
        return false;
    }
    // One closed loop: every rim vertex has two rim edges, and a walk from the first goes round all of them.
    let mut ends: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for [a, b] in &rim {
        ends.entry(*a).or_default().push(*b);
        ends.entry(*b).or_default().push(*a);
    }
    if ends.values().any(|v| v.len() != 2) {
        return false;
    }
    let first = rim[0][0];
    let (mut prev, mut at) = (first, rim[0][1]);
    let mut loop_pts: Vec<DVec2> = vec![fit.local(g.pos[first as usize]).truncate()];
    let mut steps = 1usize;
    while at != first {
        loop_pts.push(fit.local(g.pos[at as usize]).truncate());
        let next = &ends[&at];
        let go = if next[0] != prev { next[0] } else { next[1] };
        prev = at;
        at = go;
        steps += 1;
        if steps > rim.len() {
            return false;
        }
    }
    if steps != rim.len() {
        return false;
    }
    let mut area = 0.0;
    for i in 0..loop_pts.len() {
        let (a, b) = (loop_pts[i], loop_pts[(i + 1) % loop_pts.len()]);
        area += a.x * b.y - a.y * b.x;
    }
    (0.5 * area).abs() <= max_area
}

/// Steady wrap (plan 3.3-3.5 items 1-4) for one build: the base fit and, when it is usable, its features; whether the
/// legacy anchor's welded part lies inside the capsule (`part_inside_capsule`; false without a usable fit).
#[derive(Clone, Debug)]
pub(crate) struct Analysis {
    pub(crate) fit: BaseFit,
    pub(crate) features: Option<Features>,
    pub(crate) lg_part_inside: bool,
    /// S3 (plan 3.5 item 8): with Jump small gaps, the separate small parts under the picture (projected islands).
    pub(crate) projected: Vec<ProjPart>,
}

impl Analysis {
    /// The refused components that are not projected parts (`SteadyInfo::refused` before the pressing).
    pub(crate) fn refused(&self) -> u32 {
        let Some(f) = self.features.as_ref() else { return 0 };
        let taken = |c: &Vec<usize>| self.projected.iter().any(|pp| c.iter().all(|&i| pp.tris.binary_search(&self.fit.near[i].t).is_ok()));
        f.refused_comps.iter().filter(|c| !taken(c)).count() as u32
    }
}

/// `lg` = the legacy anchor triangle (Lg of plan 3.4).
///
/// Hand test 27 (2026-12-03): a fit refused on `rms` alone is taken when the residual without the raised parts the
/// build presses is within `BASE_MAX_RMS` (`pressed_rms`): the RMS gate is there to refuse a surface that is no quadric
/// (a box's edge or corner, a wave), not the antenna the steady build exists for. A rod's flat top faces the axis, so it
/// is in the fit set, and its residual grows as the picture shrinks: a ring of half width 0.19 round the dome's 0.3 rod
/// (the user's "Size 15 %") gave 0.31 to 0.49 against 0.15 and fell back to case A, laid up the rod and torn.
pub(crate) fn analyse(mesh: &MeshData, bvh: &Bvh, g: &WrapMesh, p: &Projector, reach: [f64; 2], lg: Option<TriId>) -> Analysis {
    let mut fit = base_fit(mesh, bvh, g, p, reach);
    let mut features = fit.ok.then(|| features(&fit, g, reach, lg));
    if !fit.ok && fit.why == "rms" {
        let f = self::features(&fit, g, reach, lg);
        let rms = pressed_rms(&fit, &f, g, bvh, reach);
        fit.rms_pressed = rms;
        if rms <= BASE_MAX_RMS {
            fit.ok = true;
            fit.why = "";
            features = Some(f);
        }
    }
    let lg_part_inside = fit.ok && lg.is_some_and(|t| part_inside_capsule(&fit, bvh, g, t));
    let projected = match &features {
        Some(f) if p.wrap.jump_gaps => projected_parts(&fit, f, g, bvh, reach),
        _ => Vec::new(),
    };
    Analysis { fit, features, lg_part_inside, projected }
}

/// `fit`'s weighted RMS residual (over `r_f`) without the raised parts a steady build presses: the accepted welded
/// islands' triangles and the separate small parts' (`projected_parts`, whether Jump small gaps is on or not: with it
/// off the part is left as it is and the picture goes onto the base round it, case D); NaN without fit-set weight left.
/// A box's edge or corner has no such part (the other face is no island: its rim is not closed round a small area), so
/// it is refused as before.
fn pressed_rms(fit: &BaseFit, feat: &Features, g: &WrapMesh, bvh: &Bvh, reach: [f64; 2]) -> f64 {
    let mut skip = vec![false; fit.near.len()];
    for &i in feat.islands.iter().flatten() {
        skip[i] = true;
    }
    for part in projected_parts(fit, feat, g, bvh, reach) {
        for t in part.tris {
            if let Some(i) = index_of(&fit.near, t) {
                skip[i] = true;
            }
        }
    }
    let (mut sum, mut total) = (0.0, 0.0);
    for i in (0..fit.near.len()).filter(|&i| fit.in_fit[i] && !skip[i]) {
        sum += fit.base_w[i] * fit.res[i] * fit.res[i];
        total += fit.base_w[i];
    }
    if total > 0.0 { (sum / total).sqrt() } else { f64::NAN }
}

/// S3 (plan 3.5 item 8, as the main session reads it: "the part's triangles inside the capsule's feature set"): a
/// separate small part under the picture, pressed by projection when Jump small gaps is on. Its triangles in the
/// capsule's feature set (mesh ids, ascending): the ones that get the picture (a closed rod's bottom, facing away, is
/// left as it is).
#[derive(Clone, Debug)]
pub(crate) struct ProjPart {
    pub(crate) tris: Vec<TriId>,
}

/// Plan 3.5 item 8: the welded parts other than the seed's that lie inside the capsule (every vertex: `part_vertices`,
/// case D's rule of check-S2), have a flagged, non-base feature triangle, at least half of whose feature-set area is
/// flagged, and whose feature triangles' projected area along `nbar` is at most `ISLAND_MAX_AREA x 4 reach[0]
/// reach[1]`. Ascending by their lowest triangle in the capsule; a part is walked once.
pub(crate) fn projected_parts(fit: &BaseFit, feat: &Features, g: &WrapMesh, bvh: &Bvh, reach: [f64; 2]) -> Vec<ProjPart> {
    let near = &fit.near;
    let Some(seed) = feat.seed else { return Vec::new() };
    let seed_t = near[seed].t;
    let z = fit.nbar();
    let max_area = ISLAND_MAX_AREA * 4.0 * reach[0] * reach[1];
    let mut done = vec![false; near.len()];
    let mut out = Vec::new();
    for i in 0..near.len() {
        if done[i] || !feat.feature[i] || feat.base[i] || !feat.flagged[i] {
            continue;
        }
        let (inside, verts) = part_vertices(fit, bvh, g, near[i].t);
        // Every triangle at a visited vertex is on that part: looked at once.
        let mut tris: Vec<TriId> = verts.iter().flat_map(|&v| g.vtris(v).iter().copied()).filter(|&u| !g.collapsed(u) && !bvh.is_hidden(u)).collect();
        tris.sort_unstable();
        tris.dedup();
        for &u in &tris {
            if let Some(j) = index_of(near, u) {
                done[j] = true;
            }
        }
        done[i] = true;
        if !inside || tris.binary_search(&seed_t).is_ok() {
            continue;
        }
        let members: Vec<usize> = tris.iter().filter_map(|&u| index_of(near, u)).filter(|&j| feat.feature[j]).collect();
        let area: f64 = members.iter().map(|&j| near[j].area).sum();
        let flagged: f64 = members.iter().filter(|&&j| feat.flagged[j]).map(|&j| near[j].area).sum();
        let shadow: f64 = members.iter().map(|&j| (near[j].area * near[j].geo.dot(z)).max(0.0)).sum();
        if area > 0.0 && flagged >= 0.5 * area && shadow <= max_area {
            out.push(ProjPart { tris: members.iter().map(|&j| near[j].t).collect() });
        }
    }
    out
}

/// check-S2 (plan decision D6: a raised part is small): whether the welded part of mesh triangle `t` (its visible
/// triangles, joined over welded vertices) lies inside the fit's capsule: every vertex within `r_f` of the axis and
/// within `L` along it. Only such a part can be a separate small raised part under the centre (case D); a part that runs
/// out of the capsule is a surface in its own right (a panel or decal plate larger than the picture, also one quad
/// whose triangles' centroids lie outside the capsule, so that the fit sees only the body behind it). The walk stops at
/// the first vertex outside, so it visits at most the part's vertices inside the capsule. Ascending order, no map
/// iteration decides anything.
pub(crate) fn part_inside_capsule(fit: &BaseFit, bvh: &Bvh, g: &WrapMesh, t: TriId) -> bool {
    part_vertices(fit, bvh, g, t).0
}

/// S3: `part_inside_capsule` and the vertices its walk visited (ascending): the whole part when it lies inside, else
/// the vertices up to the first one outside.
pub(crate) fn part_vertices(fit: &BaseFit, bvh: &Bvh, g: &WrapMesh, t: TriId) -> (bool, Vec<u32>) {
    if g.collapsed(t) || bvh.is_hidden(t) {
        return (false, Vec::new());
    }
    let z = fit.nbar();
    let inside = |v: u32| {
        let c = g.pos[v as usize] - fit.origin;
        let along = c.dot(z);
        (c - z * along).length() <= fit.r_f && along.abs() <= fit.len
    };
    let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut stack: Vec<u32> = g.corners[t as usize].to_vec();
    while let Some(v) = stack.pop() {
        if !seen.insert(v) {
            continue;
        }
        if !inside(v) {
            return (false, seen.into_iter().collect());
        }
        for &u in g.vtris(v) {
            if g.collapsed(u) || bvh.is_hidden(u) {
                continue;
            }
            stack.extend(g.corners[u as usize].iter().copied().filter(|w| !seen.contains(w)));
        }
    }
    (true, seen.into_iter().collect())
}

/// The closest point of triangle `(a, b, c)` to `p` (f64; Ericson, as `bvh::closest_point_on_triangle`).
pub(crate) fn closest_point(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> DVec3 {
    let ratio = |num: f64, den: f64| if den != 0.0 { (num / den).clamp(0.0, 1.0) } else { 0.0 };
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * ratio(d1, d1 - d3);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * ratio(d2, d2 - d6);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ratio(d4 - d3, (d4 - d3) + (d5 - d6));
    }
    let sum = va + vb + vc;
    if !(sum != 0.0 && sum.is_finite()) {
        let (da, db, dc) = (ap.length_squared(), bp.length_squared(), cp.length_squared());
        return if da <= db && da <= dc { a } else if db <= dc { b } else { c };
    }
    a + ab * (vb / sum) + ac * (vc / sum)
}

/// Plan 3.4 step 3: the spine anchor of a steady layout: of the patch triangles of part `part` (the seed's), the one
/// nearest `o` (on the patch's positions; ties within `tie`: facing `out` most, then the lowest local id) and its
/// closest point. `None` when the part has no usable triangle. S3 (the main session's decision: "anchor off the
/// island"): a triangle `skip` marks (a pressed one; `skip` empty: none) is never the anchor.
pub(super) fn nearest_anchor(patch: &Patch, part: u32, o: DVec3, out: DVec3, tie: f64, skip: &[bool]) -> Option<(u32, DVec3)> {
    let mut dist: Vec<(u32, f64, DVec3)> = Vec::new();
    let mut best = f64::INFINITY;
    for t in 0..patch.tv.len() as u32 {
        if patch.degenerate(t) || patch.part[patch.tv[t as usize][0] as usize] != part || skip.get(t as usize).copied().unwrap_or(false) {
            continue;
        }
        let [a, b, c] = patch.corners(t);
        let q = closest_point(o, a, b, c);
        let d = q.distance(o);
        if d.is_finite() {
            best = best.min(d);
            dist.push((t, d, q));
        }
    }
    let mut pick: Option<(f64, u32, DVec3)> = None;
    for (t, d, q) in dist {
        if d > best + tie {
            continue;
        }
        let facing = patch.geo[t as usize].dot(out);
        if pick.is_none_or(|(f, b, _)| facing > f || (facing == f && t < b)) {
            pick = Some((facing, t, q));
        }
    }
    pick.map(|(_, t, q)| (t, q))
}

/// The steady layout's frame normal at the anchor triangle `t` (plan 3.4 step 3): its normal on the patch's positions,
/// flipped to face `out` (`out` itself for a degenerate triangle).
pub(super) fn anchor_normal(patch: &Patch, t: u32, out: DVec3) -> DVec3 {
    let g = patch.geo[t as usize];
    if g == DVec3::ZERO {
        out
    } else if g.dot(out) < 0.0 {
        -g
    } else {
        g
    }
}

/// Smooth over facets: the disc of the smooth surface's first normal (`smooth_normal`), its radius over the smaller
/// bucketed reach (the same scale as the levelling's window).
pub const SMOOTH_ANCHOR: f64 = 0.5;
/// Smooth anchor: the quadrature's sub-triangle edge, at most this share of the disc's radius.
const SMOOTH_STEP: f64 = 0.25;
/// Smooth anchor: at most this many quadrature subdivisions per triangle edge.
const SMOOTH_MAX_SUB: usize = 48;

/// Smooth over facets (the user's diagnosis, 2026-12-03: the sticker's alignment snapped to the facet under its centre
/// point): the surface normal at `point` averaged over a disc of radius `rho` round it, so that it changes continuously
/// while the point slides over facet edges and vertices (the axis the smooth surface is first fitted along). Each triangle of the anchor's part (pressed islands left out)
/// adds its unit normal (turned to face `nu`, the anchor facet's normal facing `out`) times the integral of the kernel
/// `(1 - (d / rho)^2)^2` over its area (`d` = distance from `point`), by a fixed sub-triangle quadrature: the weight is a
/// continuous function of `point`, and a triangle leaves or enters the disc with weight 0. `None` when the disc holds
/// no weight (the caller keeps `nu`).
pub(super) fn smooth_normal(patch: &Patch, anchor: u32, point: DVec3, rho: f64, nu: DVec3, pressed: &[bool]) -> Option<DVec3> {
    if !(rho > 0.0 && rho.is_finite() && point.is_finite()) {
        return None;
    }
    let part = patch.part[patch.tv[anchor as usize][0] as usize];
    let r2 = rho * rho;
    let kernel = |x: DVec3| {
        let q = (x - point).length_squared() / r2;
        if q < 1.0 { (1.0 - q) * (1.0 - q) } else { 0.0 }
    };
    let mut sum = DVec3::ZERO;
    for t in 0..patch.tv.len() as u32 {
        if patch.degenerate(t) || patch.part[patch.tv[t as usize][0] as usize] != part || pressed.get(t as usize).copied().unwrap_or(false) {
            continue;
        }
        let [a, b, c] = patch.corners(t);
        if closest_point(point, a, b, c).distance_squared(point) >= r2 {
            continue;
        }
        let g = patch.geo[t as usize];
        if g == DVec3::ZERO {
            continue;
        }
        let g = if g.dot(nu) < 0.0 { -g } else { g };
        let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
        let n = ((longest / (SMOOTH_STEP * rho)).ceil() as usize).clamp(1, SMOOTH_MAX_SUB);
        // The n x n sub-triangles of the barycentric grid: n^2 of equal area, each sampled at its centroid.
        let (e1, e2) = ((b - a) / n as f64, (c - a) / n as f64);
        let mut w = 0.0;
        for i in 0..n {
            for j in 0..n - i {
                let base = a + e1 * i as f64 + e2 * j as f64;
                w += kernel(base + (e1 + e2) / 3.0);
                if i + j + 1 < n {
                    w += kernel(base + (e1 + e2) * (2.0 / 3.0));
                }
            }
        }
        let area = 0.5 * (b - a).cross(c - a).length();
        sum += g * (w * area / (n * n) as f64);
    }
    sum.try_normalize().filter(|n| n.dot(nu) > 0.0)
}

/// S4b: the anchor frame's `(right, up)` on the anchor triangle's plane (normal `nu`) carried by the oblique
/// projection along the lock's view `v` (unit): `up_a = up - v (up . nu) / (v . nu)` normalised, `right_a = up_a x nu`.
/// `up` (as `Projector::moved_locked` makes it) is itself the projection of the screen direction along the ray, so
/// `up_a` shows the same direction on the screen as the frame's up, on whichever facet the anchor lies. When the up
/// points along the view the right is carried instead (`right_a = right - v (right . nu) / (v . nu)`, `up_a = nu x
/// right_a`), as the lock does. `None` when the plane is seen edge-on (`|v . nu| < LOCK_MIN_FACING`) or no direction
/// is left: the caller takes the shortest arc (plan C8).
pub(super) fn oblique_axes(right: DVec3, up: DVec3, nu: DVec3, v: DVec3) -> Option<(DVec3, DVec3)> {
    let vn = v.dot(nu);
    if vn.is_nan() || vn.abs() < f64::from(crate::stamp_bake::LOCK_MIN_FACING) {
        return None;
    }
    let carry = |a: DVec3| {
        let b = a - v * (a.dot(nu) / vn);
        let b = b - nu * b.dot(nu);
        let len = b.length();
        (len.is_finite() && len >= 1e-4).then(|| b / len)
    };
    if let Some(u) = carry(up) {
        return Some((u.cross(nu), u));
    }
    let r = carry(right)?;
    Some((r, nu.cross(r)))
}

/// S3 (plan 3.5 items 4-8): what the pressing did to one patch.
#[derive(Clone, Debug, Default)]
pub(super) struct Pressing {
    /// Per local triangle: pressed (a re-embedded welded island's or a projected part's).
    pub(super) pressed: Vec<bool>,
    /// Welded islands re-embedded.
    pub(super) welded: u32,
    /// Accepted islands refused while pressing (not whole in the patch, or folded in the embedding).
    pub(super) refused: u32,
    /// Per projected part in the patch: its part in the patch and its local triangles (ascending).
    pub(super) projected: Vec<(u32, Vec<u32>)>,
}

impl Pressing {
    /// An island was pressed (re-embedded, or found to be projected).
    pub(super) fn any(&self) -> bool {
        self.welded > 0 || !self.projected.is_empty()
    }
}

/// S3 (plan 3.5 items 5 and 8): presses the accepted islands of `feat` (welded: re-embedded through `Patch.pos`) and
/// finds the projected parts `parts` in the patch. An island not whole in the patch, or one whose embedding folds, is
/// refused and stays real geometry. Only `pos`, `geo`, `min_edge` and `max_edge` of the patch are written.
pub(super) fn press(patch: &mut Patch, fit: &BaseFit, feat: &Features, parts: &[ProjPart]) -> Pressing {
    let mut out = Pressing { pressed: vec![false; patch.tv.len()], ..Pressing::default() };
    for island in &feat.islands {
        let local: Option<Vec<u32>> = island.iter().map(|&i| patch.tris.binary_search(&fit.near[i].t).ok().map(|l| l as u32)).collect();
        match local {
            Some(local) if embed(patch, fit, &local) => {
                for &t in &local {
                    out.pressed[t as usize] = true;
                }
                out.welded += 1;
            }
            _ => out.refused += 1,
        }
    }
    for part in parts {
        let local: Vec<u32> = part.tris.iter().filter_map(|t| patch.tris.binary_search(t).ok().map(|l| l as u32)).collect();
        // check-S3: a part the seeded patch does not reach (beyond the jump gap) stays real geometry: refused.
        let Some(&first) = local.first() else {
            out.refused += 1;
            continue;
        };
        for &t in &local {
            out.pressed[t as usize] = true;
        }
        out.projected.push((patch.part[patch.tv[first as usize][0] as usize], local));
    }
    out
}

/// Plan 3.5 item 5: re-embeds the welded island `island` (local triangles, ascending) onto the base. Rim vertices (with
/// a triangle outside the island) keep their real positions; interior vertices get fit-frame `(x, y)` from the harmonic
/// system with uniform weights (build-S3.md: not the plan's mean-value weights, which collapse a tall rod), Gauss-Seidel
/// in position-rank order until the largest move is under `EMBED_TOL x r_f` or after `EMBED_SWEEPS` sweeps; then
/// `z = fit(x, y)`. False (nothing written) when an island triangle comes out with a
/// non-positive area against the island's orientation in `(x, y)` (a strongly non-convex rim folds it).
pub(super) fn embed(patch: &mut Patch, fit: &BaseFit, island: &[u32]) -> bool {
    let n = patch.pos.len();
    let mut in_island = vec![false; patch.tv.len()];
    for &t in island {
        in_island[t as usize] = true;
    }
    let mut verts: Vec<u32> = island.iter().flat_map(|&t| patch.tv[t as usize]).collect();
    verts.sort_unstable();
    verts.dedup();
    let mut interior: Vec<u32> = verts.iter().copied().filter(|&v| patch.vtris(v).iter().all(|&u| in_island[u as usize])).collect();
    interior.sort_by_key(|&v| (patch.rank[v as usize], v));
    // Uniform (Tutte) weights per interior vertex: each neighbour over an edge counted once per triangle side (an
    // interior edge has two), ascending neighbour. build-S3.md: the plan's mean-value weights of the real 3D triangles
    // make the map conformal, so a tube of height h and radius r is pressed into an annulus of radius ratio about
    // e^(-h / r) (E0 finding 2: inner rings far below a texel at h / r 25); two neighbours of that fan then got spine
    // feet far apart and the S1 closure rule cut the picture there (96 segments, h / r 25, a frame turned by 45
    // degrees). Uniform weights are positive too (no overshoot, no fold for a convex rim) and shrink a ring step by
    // about the segment angle only.
    let weights: Vec<Vec<(u32, f64)>> = interior
        .iter()
        .map(|&i| {
            let mut w: Vec<(u32, f64)> = Vec::new();
            for &t in patch.vtris(i) {
                let c = patch.tv[t as usize];
                let k = c.iter().position(|&v| v == i).unwrap_or(0);
                for v in [c[(k + 1) % 3], c[(k + 2) % 3]] {
                    if v == i {
                        continue;
                    }
                    match w.iter_mut().find(|e| e.0 == v) {
                        Some(e) => e.1 += 0.5,
                        None => w.push((v, 0.5)),
                    }
                }
            }
            w.sort_by_key(|e| e.0);
            w
        })
        .collect();
    // Fit-frame (x, y) of the island's vertices (the rim's stay).
    let mut xy: Vec<DVec2> = vec![DVec2::ZERO; n];
    for &v in &verts {
        xy[v as usize] = fit.local(patch.pos[v as usize]).truncate();
    }
    let tol = EMBED_TOL * fit.r_f;
    for _ in 0..EMBED_SWEEPS {
        let mut last = 0.0f64;
        for (k, &i) in interior.iter().enumerate() {
            let (mut sum, mut ws) = (DVec2::ZERO, 0.0);
            for &(j, w) in &weights[k] {
                sum += xy[j as usize] * w;
                ws += w;
            }
            if ws > 0.0 && ws.is_finite() {
                let to = sum / ws;
                last = last.max(to.distance(xy[i as usize]));
                xy[i as usize] = to;
            }
        }
        if last < tol || last.is_nan() {
            break;
        }
    }
    // The fold test: every island triangle with the orientation of the island as a whole.
    let signed = |t: u32| {
        let q = patch.tv[t as usize].map(|v| xy[v as usize]);
        (q[1] - q[0]).perp_dot(q[2] - q[0])
    };
    let total: f64 = island.iter().map(|&t| signed(t)).sum();
    let folded = |t: u32| {
        let v = signed(t) * total.signum();
        v <= 0.0 || v.is_nan()
    };
    if !(total.is_finite() && total != 0.0) || island.iter().any(|&t| folded(t)) {
        return false;
    }
    let [fx, fy, fz] = fit.frame;
    for &v in &interior {
        let q = xy[v as usize];
        patch.pos[v as usize] = fit.origin + fx * q.x + fy * q.y + fz * fit.height(q.x, q.y);
    }
    patch.refresh_around(&interior);
    true
}

/// Plan 3.5 item 8: the stored triangles of a projected part (`part`: its local triangles) in one layer: each corner at
/// the least-squares affine map of fit-frame `(x, y)` -> layout over the corners of the laid, unpressed triangles of
/// `stored` (local triangle, corners, depths) whose centroid lies within three part radii of the part's axis (its
/// vertices' mean in `(x, y)`); depth `g` = the largest of those triangles'. Empty when fewer than three triangles or a
/// singular map.
pub(super) fn project_part(patch: &Patch, fit: &BaseFit, stored: &[(u32, [DVec2; 3], [f64; 3])], laid: &[bool], pressed: &[bool], part: &[u32]) -> Vec<(u32, [DVec2; 3], [f64; 3])> {
    let xy = |v: u32| fit.local(patch.pos[v as usize]).truncate();
    let mut verts: Vec<u32> = part.iter().flat_map(|&t| patch.tv[t as usize]).collect();
    verts.sort_unstable();
    verts.dedup();
    if verts.is_empty() {
        return Vec::new();
    }
    let centre = verts.iter().map(|&v| xy(v)).sum::<DVec2>() / verts.len() as f64;
    let radius = verts.iter().map(|&v| xy(v).distance(centre)).fold(0.0f64, f64::max).max(1e-9 * patch.diag);
    let (mut a, mut bx, mut by) = ([0.0f64; 9], [0.0f64; 3], [0.0f64; 3]);
    let (mut count, mut g_max) = (0usize, 0.0f64);
    for (t, q, g) in stored {
        let t = *t as usize;
        if !laid.get(t).copied().unwrap_or(false) || pressed.get(t).copied().unwrap_or(false) {
            continue;
        }
        let c = patch.tv[t];
        let mid = (xy(c[0]) + xy(c[1]) + xy(c[2])) / 3.0;
        if mid.distance(centre) > 3.0 * radius || !q.iter().all(|p| p.is_finite()) {
            continue;
        }
        count += 1;
        g_max = g.iter().copied().filter(|x| x.is_finite()).fold(g_max, f64::max);
        for k in 0..3 {
            let d = (xy(c[k]) - centre) / radius;
            let f = [d.x, d.y, 1.0];
            for i in 0..3 {
                bx[i] += f[i] * q[k].x;
                by[i] += f[i] * q[k].y;
                for j in 0..3 {
                    a[i * 3 + j] += f[i] * f[j];
                }
            }
        }
    }
    if count < 3 {
        return Vec::new();
    }
    let (Some(mx), Some(my)) = (solve_spd(&a, &bx, 3), solve_spd(&a, &by, 3)) else { return Vec::new() };
    let map = |v: u32| {
        let d = (xy(v) - centre) / radius;
        DVec2::new(mx[0] * d.x + mx[1] * d.y + mx[2], my[0] * d.x + my[1] * d.y + my[2])
    };
    part.iter().map(|&t| (t, patch.tv[t as usize].map(map), [g_max; 3])).filter(|e| e.1.iter().all(|p| p.is_finite())).collect()
}

/// S4 (plan 3.6 steps 1-3): the mean angle of a laid layout against the stamp's frame.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct LevelAngle {
    /// `phibar`, radians: the turn from the frame's `right` towards its `up` (seen from `out`) of the layout's x axis on
    /// the surface, averaged over the window.
    pub(crate) phi: f64,
    /// The weights' sum and the triangles with a positive weight.
    pub(crate) weight: f64,
    pub(crate) count: u32,
}

/// Plan 3.6 steps 1-3: the windowed mean angle of the layout `tris` (local triangle, layout corners, depths; the
/// picture's centre at (0, 0)) against the frame `[right, up, out]`. Per laid, non-degenerate, unpressed triangle: the
/// linear map from its layout corners to its patch corners, seen along `out` in the frame's `(right, up)` plane, and
/// that map's angle; weight `area x max(0, n . out) x max(0, 1 - (d / rho)^2)^2`, `d` = the layout distance of its
/// centroid from the centre. `n` is the triangle's winding normal turned with the layout's orientation (the plan's
/// "orient < 0 mirrors": a triangle laid mirrored against its winding, or flipped by the relaxation, counts with its
/// normal reversed, so the far side of a shell and a folded triangle weigh nothing).
///
/// The angle is that of the map's closest rotation (`atan2(c - b, a + d)` of the 2 x 2 map `[[a, b], [c, d]]` from
/// layout to `(right, up)`), not the plan's angle of the image of the layout's x axis alone: the two are equal for a
/// conformal map, and the rotation's angle turns by exactly `theta` when the layout is turned by `theta` (the image of
/// the x axis also picks up a term of the triangle's shear, so the plan's own check, `|phibar| < 0.01` degrees after
/// the turn, would depend on the layout's anisotropy; build-S4.md, deviation 1).
pub(super) fn level_angle(patch: &Patch, tris: &[(u32, [DVec2; 3], [f64; 3])], laid: &[bool], pressed: &[bool], frame: [DVec3; 3], rho: f64) -> LevelAngle {
    let [right, up, out] = frame;
    let (mut s, mut c, mut weight, mut count) = (0.0f64, 0.0f64, 0.0f64, 0u32);
    for (t, q, _) in tris {
        let t = *t;
        if !laid.get(t as usize).copied().unwrap_or(false) || patch.degenerate(t) || pressed.get(t as usize).copied().unwrap_or(false) {
            continue;
        }
        let (e1, e2) = (q[1] - q[0], q[2] - q[0]);
        let det = e1.perp_dot(e2);
        if !(det != 0.0 && det.is_finite()) {
            continue;
        }
        let p = patch.corners(t);
        let (f1, f2) = (p[1] - p[0], p[2] - p[0]);
        // The surface images of the layout's axes: `[e1 e2] (al, be) = (1, 0)` and `(0, 1)`.
        let x3 = (f1 * e2.y - f2 * e1.y) / det;
        let y3 = (f2 * e1.x - f1 * e2.x) / det;
        let facing = det.signum() * patch.geo[t as usize].dot(out);
        let area = 0.5 * f1.cross(f2).length();
        let d = (q[0] + q[1] + q[2]).length() / 3.0;
        let window = (1.0 - (d / rho) * (d / rho)).max(0.0);
        let w = area * facing.max(0.0) * window * window;
        if !(w > 0.0 && w.is_finite()) {
            continue;
        }
        let (a, b, cc, dd) = (x3.dot(right), y3.dot(right), x3.dot(up), y3.dot(up));
        let phi = (cc - b).atan2(a + dd);
        if !phi.is_finite() {
            continue;
        }
        s += w * phi.sin();
        c += w * phi.cos();
        weight += w;
        count += 1;
    }
    LevelAngle { phi: if count > 0 { s.atan2(c) } else { 0.0 }, weight, count }
}

/// Plan 3.6 step 4: the levelling turn of a layout whose mean angle is `m` (radians; 0 when it is skipped: the weights'
/// sum under `1e-12 diag^2`, fewer than three triangles, or `|phibar| <= LEVEL_MIN_DEG`): `phibar` clamped to
/// `+-min(LEVEL_MAX_DEG, asin(min(1, 0.5 across / along)))` of the bucketed reach `[along, across]`.
///
/// Between `LEVEL_MIN_DEG` and twice it the turn ramps up linearly to the whole mean angle (build-S4.md, deviation 2):
/// a turn that sets in at full size jumps by `LEVEL_MIN_DEG` (0.25 degree) when the mean angle crosses it during a
/// drag, more than the plan's own continuity limit (0.2 degree per step, `steady_levelling_is_continuous`: 0.28 on
/// the faceted icosphere). From `2 LEVEL_MIN_DEG` on the turn is the plan's.
pub(super) fn level_turn(m: &LevelAngle, reach: [f64; 2], diag: f64) -> f64 {
    let min = LEVEL_MIN_DEG.to_radians();
    // A NaN weight sum counts as too small.
    let enough = m.weight.partial_cmp(&(1e-12 * diag * diag)).is_some_and(|o| o != std::cmp::Ordering::Less);
    if !enough || m.count < 3 || !m.phi.is_finite() || m.phi.abs() <= min {
        return 0.0;
    }
    let ramp = ((m.phi.abs() - min) / min).min(1.0);
    let lim = LEVEL_MAX_DEG.to_radians().min((0.5 * reach[1] / reach[0]).min(1.0).asin());
    if lim.is_finite() { (m.phi * ramp).clamp(-lim, lim) } else { 0.0 }
}

/// Plan 3.6 step 4: turns every stored corner of `tris` and every seam-edge end of `seams` by `theta` (radians,
/// counter-clockwise) about the picture's centre (0, 0): a rigid turn, so lengths, areas, depths, flips and the centre
/// are unchanged.
pub(super) fn turn_layout(tris: &mut [(u32, [DVec2; 3], [f64; 3])], seams: &mut [SeamEdge], theta: f64) {
    let (sn, cs) = theta.sin_cos();
    let turn = |v: DVec2| DVec2::new(cs * v.x - sn * v.y, sn * v.x + cs * v.y);
    for (_, q, _) in tris.iter_mut() {
        for c in q.iter_mut() {
            *c = turn(*c);
        }
    }
    for e in seams.iter_mut() {
        for c in e.ends.iter_mut() {
            *c = turn(*c);
        }
    }
}

/// B3, levelling (plan 3.6): measures the layout's mean angle in the window `LEVEL_WINDOW x min(reach)` and turns the
/// layout by it (clamped; `level_turn`). Returns the turn (radians, 0 when skipped).
#[allow(clippy::too_many_arguments)]
pub(super) fn level(patch: &Patch, tris: &mut [(u32, [DVec2; 3], [f64; 3])], seams: &mut [SeamEdge], laid: &[bool], pressed: &[bool], frame: [DVec3; 3], reach: [f64; 2], diag: f64) -> f64 {
    let m = level_angle(patch, tris, laid, pressed, frame, LEVEL_WINDOW * reach[0].min(reach[1]));
    let theta = level_turn(&m, reach, diag);
    if theta != 0.0 {
        turn_layout(tris, seams, theta);
    }
    theta
}

/// S4b: the screen of the lock's view `v` (unit, into the screen) as two unit directions `(e_right, e_up)`: `e_up` =
/// the frame's `up` seen along `v` (its part perpendicular to `v`), `e_right = e_up x (-v)`. When the up points along
/// the view the frame's right is used (`e_right` = its part perpendicular to `v`, `e_up = (-v) x e_right`).
fn view_screen(right: DVec3, up: DVec3, v: DVec3) -> Option<(DVec3, DVec3)> {
    let flat = |a: DVec3| {
        let b = a - v * a.dot(v);
        let len = b.length();
        (len.is_finite() && len >= 1e-6).then(|| b / len)
    };
    if let Some(u) = flat(up) {
        return Some((u.cross(-v), u));
    }
    let r = flat(right)?;
    Some((r, (-v).cross(r)))
}

/// S4b: one stored triangle the view levelling can sample: its layout corners, the surface images of the layout's x and
/// y axes (world units per layout unit) and its weight factor (its facing of the view).
struct ViewTri {
    q: [DVec2; 3],
    x3: DVec3,
    y3: DVec3,
    facing: f64,
}

/// S4b: levelling seen along the lock's view: the picture's screen angle at a fixed grid of picture points in the window
/// (`LEVEL_GRID` per window radius; picture-space area weights, independent of the tessellation) and the triangles
/// under them.
pub(super) struct ViewLevel {
    tris: Vec<ViewTri>,
    /// Uniform cells over `[-rho, rho]^2` (side `cell`), each with the candidates whose layout box meets it, in stored order.
    cells: Vec<Vec<u32>>,
    side: usize,
    cell: f64,
    rho: f64,
    /// The fixed picture points within `rho` of the centre and their weights (picture area x the window's fall-off
    /// `(1 - (d / rho)^2)^2`, so the angle changes continuously as the surface moves under the samples).
    samples: Vec<(DVec2, f64)>,
    e_right: DVec3,
    e_up: DVec3,
    v: DVec3,
}

impl ViewLevel {
    /// The view levelling of layout `tris` (picture centre at (0, 0)) against the frame `[right, up, out]` seen along `v`
    /// (unit), window radius `rho`. Candidates: laid, non-degenerate, unpressed stored triangles with finite corners
    /// that face the view (the winding normal turned with the layout's orientation, as `level_angle`) and whose layout
    /// box meets the window (a disc about the centre, so a turned sample stays in it). `None` when the frame has no
    /// direction on the screen of `v` or the window is empty.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(patch: &Patch, tris: &[(u32, [DVec2; 3], [f64; 3])], laid: &[bool], pressed: &[bool], frame: [DVec3; 3], v: DVec3, rho: f64, wide: bool) -> Option<ViewLevel> {
        let [right, up, _] = frame;
        let (e_right, e_up) = view_screen(right, up, v)?;
        if !(rho > 0.0 && rho.is_finite()) {
            return None;
        }
        let (h, samples) = level_samples(rho, wide);
        let side = 2 * LEVEL_GRID as usize;
        let mut cells: Vec<Vec<u32>> = vec![Vec::new(); side * side];
        let mut list = Vec::new();
        for (t, q, _) in tris {
            let Some(w) = WindowTri::of(patch, *t, q, laid, pressed, rho) else { continue };
            let facing = (w.det.signum() * patch.geo[*t as usize].dot(-v)).max(0.0);
            if !(facing > 0.0 && w.x3.is_finite() && w.y3.is_finite()) {
                continue;
            }
            let k = list.len() as u32;
            list.push(ViewTri { q: *q, x3: w.x3, y3: w.y3, facing });
            for cy in window_cell(w.lo.y, rho, h)..=window_cell(w.hi.y, rho, h) {
                for cx in window_cell(w.lo.x, rho, h)..=window_cell(w.hi.x, rho, h) {
                    cells[cy * side + cx].push(k);
                }
            }
        }
        Some(ViewLevel { tris: list, cells, side, cell: h, rho, samples, e_right, e_up, v })
    }

    /// The candidate containing layout point `s` (the first in stored order; `None` off the laid surface).
    fn under(&self, s: DVec2) -> Option<&ViewTri> {
        if !(s.x.abs() <= self.rho && s.y.abs() <= self.rho) {
            return None;
        }
        let cx = window_cell(s.x, self.rho, self.cell);
        let cy = window_cell(s.y, self.rho, self.cell);
        self.cells[cy * self.side + cx].iter().map(|&k| &self.tris[k as usize]).find(|tri| in_tri(&tri.q, s))
    }

    /// The windowed mean angle (radians, counter-clockwise on the screen from the frame's up seen along `v`) of the
    /// picture's up over the samples, with the layout turned by `theta` (counter-clockwise, as `turn_layout`) first.
    pub(super) fn angle(&self, theta: f64) -> LevelAngle {
        let (sn, cs) = theta.sin_cos();
        let (mut s, mut c, mut weight, mut count) = (0.0f64, 0.0f64, 0.0f64, 0u32);
        for &(p, w0) in &self.samples {
            // The picture point `p` of the turned layout lies at `R(-theta) p` of this one; the picture's up there is
            // `R(-theta) (0, 1) = (sin, cos)` of this layout.
            let at = DVec2::new(cs * p.x + sn * p.y, -sn * p.x + cs * p.y);
            let Some(tri) = self.under(at) else { continue };
            let u3 = tri.x3 * sn + tri.y3 * cs;
            let us = u3 - self.v * u3.dot(self.v);
            let phi = (-us.dot(self.e_right)).atan2(us.dot(self.e_up));
            let w = w0 * tri.facing;
            if !(phi.is_finite() && w > 0.0 && w.is_finite()) {
                continue;
            }
            s += w * phi.sin();
            c += w * phi.cos();
            weight += w;
            count += 1;
        }
        LevelAngle { phi: if count > 0 { s.atan2(c) } else { 0.0 }, weight, count }
    }

    /// The turn (radians) that zeroes `angle`, starting from the mean angle `m0 = angle(0).phi`: a Newton iteration
    /// with a difference quotient (the screen is not conformal to the layout, so the angle is not linear in the turn),
    /// the slope kept within 0.2 .. 5, at most 16 steps, the turn kept within `+-limit`.
    pub(super) fn zeroing_turn(&self, m0: f64, limit: f64) -> f64 {
        let (mut theta, mut f) = (0.0f64, m0);
        for _ in 0..16 {
            if f.is_nan() || f.abs() < 1e-12 {
                break;
            }
            let d = 1e-5f64.copysign(f);
            let g = self.angle(theta + d).phi;
            let slope = ((f - g) / d).clamp(0.2, 5.0);
            let next = (theta + f / slope).clamp(-limit, limit);
            if next == theta {
                break;
            }
            theta = next;
            f = self.angle(theta).phi;
        }
        theta
    }
}

/// S4b: what `level_view` did: the turn (radians, 0 when skipped) and (S4c) whether the clamp stopped the zeroing turn
/// short and the mean angle left after the turn (radians, the same measure; NaN when nothing could be measured).
#[derive(Copy, Clone, Debug)]
pub(super) struct ViewLevelled {
    pub(super) theta: f64,
    pub(super) clamped: bool,
    pub(super) after: f64,
}

impl ViewLevelled {
    /// S4c: the size of the mean angle left after the levelling (radians; infinite when nothing could be measured).
    pub(super) fn residual(&self) -> f64 {
        if self.after.is_finite() { self.after.abs() } else { f64::INFINITY }
    }
}

/// S4b: levelling measured along the lock's view (`ViewLevel`): the windowed mean screen angle of the picture's up at
/// the fixed sample grid; the skip and the ramp of `level_turn` on it; the turn that zeroes it (`zeroing_turn`, so the
/// angle measured again after the turn is zero though the screen is not conformal to the layout), clamped as
/// `level_turn` clamps; applied by `turn_layout`. S4c: also whether it was clamped and the mean angle after the turn.
#[allow(clippy::too_many_arguments)]
pub(super) fn level_view(patch: &Patch, tris: &mut [(u32, [DVec2; 3], [f64; 3])], seams: &mut [SeamEdge], laid: &[bool], pressed: &[bool], frame: [DVec3; 3], v: DVec3, reach: [f64; 2], diag: f64, wide: bool) -> ViewLevelled {
    let rho = level_rho(reach, wide);
    let Some(view) = ViewLevel::new(patch, tris, laid, pressed, frame, v, rho, wide) else {
        return ViewLevelled { theta: 0.0, clamped: false, after: f64::NAN };
    };
    let m = view.angle(0.0);
    let Some((ramp, lim)) = level_scale(&m, reach, diag) else { return ViewLevelled { theta: 0.0, clamped: false, after: m.phi } };
    let zeroing = view.zeroing_turn(m.phi, std::f64::consts::FRAC_PI_2) * ramp;
    let theta = zeroing.clamp(-lim, lim);
    let after = if theta != 0.0 { view.angle(theta).phi } else { m.phi };
    if theta != 0.0 {
        turn_layout(tris, seams, theta);
    }
    ViewLevelled { theta, clamped: zeroing.abs() > lim, after }
}

/// S4b: the view levelling's window radius, `LEVEL_WINDOW` x the smaller bucketed reach; `wide` (a layout the smooth
/// surface laid, 2026-12-03): x the larger one (test builds: `s4b_knob`'s `window` instead when set; with
/// `smooth_knob::set_old_window` S4b's window also for `wide`).
fn level_rho(reach: [f64; 2], wide: bool) -> f64 {
    #[cfg(test)]
    let window = Some(s4b_knob::get().window).filter(|w| *w > 0.0).unwrap_or(LEVEL_WINDOW);
    #[cfg(not(test))]
    let window = LEVEL_WINDOW;
    #[cfg(test)]
    let wide = wide && !smooth_knob::old_window();
    window * if wide { reach[0].max(reach[1]) } else { reach[0].min(reach[1]) }
}

/// The view levelling's clamp, `+-min(LEVEL_MAX_DEG, asin(min(1, 0.5 across / along)))` of the bucketed reach
/// `[along, across]` (radians).
fn level_lim(reach: [f64; 2]) -> f64 {
    LEVEL_MAX_DEG.to_radians().min((0.5 * reach[1] / reach[0]).min(1.0).asin())
}

/// S4b: whether the view levelling turns a layout whose mean angle is `m`, and by which share of the zeroing turn: `None`
/// when it is skipped (the weights' sum under `1e-12 diag^2`, fewer than three samples, `|phi| <= LEVEL_MIN_DEG`, no
/// finite clamp); else the ramp (linear from `LEVEL_MIN_DEG` to twice it) and the clamp (radians).
fn level_scale(m: &LevelAngle, reach: [f64; 2], diag: f64) -> Option<(f64, f64)> {
    let min = LEVEL_MIN_DEG.to_radians();
    let enough = m.weight.partial_cmp(&(1e-12 * diag * diag)).is_some_and(|o| o != std::cmp::Ordering::Less);
    if !enough || m.count < 3 || !m.phi.is_finite() || m.phi.abs() <= min {
        return None;
    }
    let ramp = ((m.phi.abs() - min) / min).min(1.0);
    let lim = level_lim(reach);
    lim.is_finite().then_some((ramp, lim))
}

/// S4b: the regular grid of the view levelling's sample points within `rho` of the picture's centre (`LEVEL_GRID` per
/// radius, row by row from the lowest) with their weights (picture area x the window's fall-off `(1 - (d / rho)^2)^2`;
/// `wide`, a layout the smooth surface laid: `1 - (d / rho)^2`, the whole picture weighted more evenly), and the grid's
/// spacing.
fn level_samples(rho: f64, wide: bool) -> (f64, Vec<(DVec2, f64)>) {
    #[cfg(test)]
    let wide = wide && !smooth_knob::old_window();
    let n = i64::from(LEVEL_GRID);
    let h = rho / n as f64;
    let mut samples = Vec::new();
    for j in -n..=n {
        for i in -n..=n {
            let s = DVec2::new(i as f64 * h, j as f64 * h);
            let d = s.length() / rho;
            if d < 1.0 {
                let k = 1.0 - d * d;
                let k = if wide { k } else { k * k };
                samples.push((s, k * h * h));
            }
        }
    }
    (h, samples)
}

/// S4b: the cell (row or column, `0 .. 2 LEVEL_GRID`) of coordinate `x` in the window's uniform grid of side `h` over
/// `[-rho, rho]`.
fn window_cell(x: f64, rho: f64, h: f64) -> usize {
    let side = 2 * LEVEL_GRID as usize;
    (((x + rho) / h).floor().max(0.0) as usize).min(side - 1)
}

/// S4b: layout point `s` lies in the triangle `q` (barycentric weights all at least 0).
fn in_tri(q: &[DVec2; 3], s: DVec2) -> bool {
    let [a, b, c] = *q;
    let area = (b - a).perp_dot(c - a);
    let w0 = (c - b).perp_dot(s - b) / area;
    let w1 = (a - c).perp_dot(s - c) / area;
    let w2 = 1.0 - w0 - w1;
    w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
}

/// S4b: one stored triangle the view levelling may sample, without its facing of a view: laid, non-degenerate,
/// unpressed, finite corners, a layout box meeting the window `[-rho, rho]^2`, a non-zero finite orientation; the layout
/// -> surface map's images of the layout's axes.
struct WindowTri {
    det: f64,
    x3: DVec3,
    y3: DVec3,
    lo: DVec2,
    hi: DVec2,
}

impl WindowTri {
    fn of(patch: &Patch, t: u32, q: &[DVec2; 3], laid: &[bool], pressed: &[bool], rho: f64) -> Option<WindowTri> {
        if !laid.get(t as usize).copied().unwrap_or(false) || patch.degenerate(t) || pressed.get(t as usize).copied().unwrap_or(false) {
            return None;
        }
        if !q.iter().all(|c| c.is_finite()) {
            return None;
        }
        let lo = q[0].min(q[1]).min(q[2]);
        let hi = q[0].max(q[1]).max(q[2]);
        if lo.x > rho || lo.y > rho || hi.x < -rho || hi.y < -rho {
            return None;
        }
        let (e1, e2) = (q[1] - q[0], q[2] - q[0]);
        let det = e1.perp_dot(e2);
        if !(det != 0.0 && det.is_finite()) {
            return None;
        }
        let p = patch.corners(t);
        let (f1, f2) = (p[1] - p[0], p[2] - p[0]);
        let x3 = (f1 * e2.y - f2 * e1.y) / det;
        let y3 = (f2 * e1.x - f1 * e2.x) / det;
        Some(WindowTri { det, x3, y3, lo, hi })
    }
}

/// Fixer of S4 (check-S4 finding 1): how a steady build's laid picture shows on the screen of any view, so that the
/// lock of a drag pressed under another camera than the one its layout was levelled along keeps the picture as it lies
/// (`WrapParam::steady_look`, `lock_up`). A steady layout depends on its frame only through the anchor frame (carried
/// along the drag's view onto the anchor plane) and, where the view levelling acts, through that levelling; both are
/// fixed by `anchor_up` and, for a layout the levelling turns, by the picture's up at the levelling's samples.
#[derive(Clone, Debug, Default)]
pub(crate) struct Look {
    /// The laid layout's anchor up (world, unit, on the anchor plane): the anchor frame's up turned by the layout's turn
    /// (the levelling's; test builds: and the turn by hand), so that the unlevelled layout under this anchor up is the
    /// laid one.
    anchor_up: DVec3,
    /// The anchor plane's normal (unit, facing `out`).
    nu: DVec3,
    /// The layout is one the levelling acts on (a relaxed single open turn; the samples below are kept).
    levelled: bool,
    /// The levelling's samples (`level_samples`): weight and the range of their candidates in `cands`.
    samples: Vec<(f64, u32, u32)>,
    /// Per sample the stored triangles containing it (`WindowTri`, stored order): the picture's up on the surface (`y3`)
    /// and the triangle's normal turned with the layout's orientation (its facing of `-v` decides, as in `ViewLevel`).
    cands: Vec<(DVec3, DVec3)>,
    /// The bucketed reach (the levelling's window and clamp) and the model diagonal (its skip).
    reach: [f64; 2],
    diag: f64,
    /// The prediction's correction (layout radians, added to `turn_for`'s turn): at the layout's own lock view the turn
    /// that gives back the frame's own anchor up exactly, minus the predicted one (0 without a view: a steady layout made
    /// without one, or one the levelling does not act on). The prediction is exact where the levelling zeroes the mean
    /// in full or skips; the ramp, a zeroing that stopped short and the screen's non-conformity leave it a few hundredths
    /// of a degree off, which would otherwise turn the frame at a press under the very view the layout was laid along.
    calib: f64,
    /// S4c, test builds (option (b)'s measurements, `SeedRule::B`): the frame's normal (`out`, unit) of a layout laid by
    /// the shortest arc, from which a drag's first frame lays its anchor frame the same way (`arc_turn`).
    #[cfg(test)]
    arc_out: Option<DVec3>,
}

impl Look {
    /// The look of a layout the levelling does not act on (an exact seed, several turns, a closed spine): its anchor
    /// frame alone.
    pub(super) fn anchor(anchor_up: DVec3, nu: DVec3) -> Look {
        Look { anchor_up: on_plane(anchor_up, nu), nu, ..Look::default() }
    }

    /// The look of a layout the levelling acts on, `tris` as laid (after the turn), with the levelling's samples:
    /// `frame_up` is the anchor frame's up the layout was made with and `turned` the layout's turn (so `anchor_up` is
    /// `frame_up` turned by it), `view` the lock's view it was levelled along (unit; `None`: S4's levelling about `out`),
    /// where the prediction is calibrated (`calib`). S4c: `arc` = the frame's up carried onto the anchor plane along
    /// `view` for a layout laid by the shortest arc (the anchor up its levelling aimed at, which a press along `view` must
    /// give back); `out` = the frame's normal (test builds: option (b)'s prediction).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn levelled(
        patch: &Patch,
        tris: &[(u32, [DVec2; 3], [f64; 3])],
        laid: &[bool],
        pressed: &[bool],
        frame: [DVec3; 2],
        nu: DVec3,
        turned: f64,
        view: Option<DVec3>,
        reach: [f64; 2],
        diag: f64,
        out: DVec3,
        arc: Option<DVec3>,
        wide: bool,
    ) -> Look {
        let [right_n, up_n] = frame;
        let (sn, cs) = turned.sin_cos();
        let mut look = Look { anchor_up: on_plane(up_n * cs + right_n * sn, nu), nu, levelled: true, reach, diag, ..Look::default() };
        #[cfg(test)]
        {
            look.arc_out = out.try_normalize().filter(|_| arc.is_some());
        }
        #[cfg(not(test))]
        let _ = out;
        let rho = level_rho(reach, wide);
        if !(rho > 0.0 && rho.is_finite()) {
            return look;
        }
        let (h, points) = level_samples(rho, wide);
        let side = 2 * LEVEL_GRID as usize;
        let mut cells: Vec<Vec<u32>> = vec![Vec::new(); side * side];
        let mut list: Vec<([DVec2; 3], DVec3, DVec3)> = Vec::new();
        for (t, q, _) in tris {
            let Some(w) = WindowTri::of(patch, *t, q, laid, pressed, rho) else { continue };
            if !(w.x3.is_finite() && w.y3.is_finite()) {
                continue;
            }
            let k = list.len() as u32;
            list.push((*q, w.y3, patch.geo[*t as usize] * w.det.signum()));
            for cy in window_cell(w.lo.y, rho, h)..=window_cell(w.hi.y, rho, h) {
                for cx in window_cell(w.lo.x, rho, h)..=window_cell(w.hi.x, rho, h) {
                    cells[cy * side + cx].push(k);
                }
            }
        }
        for (s, w0) in points {
            let start = look.cands.len() as u32;
            if s.x.abs() <= rho && s.y.abs() <= rho {
                let cell = &cells[window_cell(s.y, rho, h) * side + window_cell(s.x, rho, h)];
                look.cands.extend(cell.iter().map(|&k| &list[k as usize]).filter(|e| in_tri(&e.0, s)).map(|e| (e.1, e.2)));
            }
            look.samples.push((w0, start, look.cands.len() as u32 - start));
        }
        // At the layout's own view the answer is known: the anchor up the layout was made with, `-turned` from
        // `anchor_up`. S4c, laid by the shortest arc: the frame's up carried along the view onto the anchor plane (the
        // up the levelling aimed at; the anchor up made by the shortest arc shows another direction on the screen).
        if let Some(t) = view.and_then(|v| look.turn_for(v)) {
            let target = match arc {
                None => -turned,
                Some(carried) => {
                    let (a0, c) = (look.anchor_up, on_plane(carried, nu));
                    c.dot(a0.cross(nu)).atan2(c.dot(a0))
                }
            };
            let c = target - t;
            if c.is_finite() {
                look.calib = c;
            }
        }
        look
    }

    /// The windowed mean angle of the laid picture's up on the screen of `v` (unit) against `e_up` (as
    /// `ViewLevel::angle(0.0)` measures it against the frame's up seen along `v`).
    fn mean(&self, v: DVec3, e_right: DVec3, e_up: DVec3) -> LevelAngle {
        let (mut s, mut c, mut weight, mut count) = (0.0f64, 0.0f64, 0.0f64, 0u32);
        for &(w0, start, len) in &self.samples {
            let cands = &self.cands[start as usize..(start + len) as usize];
            let Some((u3, facing)) = cands.iter().map(|(u3, n)| (*u3, n.dot(-v).max(0.0))).find(|e| e.1 > 0.0) else { continue };
            let us = u3 - v * u3.dot(v);
            let phi = (-us.dot(e_right)).atan2(us.dot(e_up));
            let w = w0 * facing;
            if !(phi.is_finite() && w > 0.0 && w.is_finite()) {
                continue;
            }
            s += w * phi.sin();
            c += w * phi.cos();
            weight += w;
            count += 1;
        }
        LevelAngle { phi: if count > 0 { s.atan2(c) } else { 0.0 }, weight, count }
    }

    /// The frame's up, seen along `v` (unit, perpendicular to `v`), under which a steady build with the lock's view `v`
    /// lays this picture again where it lies (the first frame of a drag pressed along `v` at the same point): `a(t)` seen
    /// along `v`, `t` = `turn_for(v)` + `calib`. `None` when the anchor plane is seen edge-on along `v` (the first frame
    /// takes the shortest arc there) or no direction is left.
    pub(super) fn lock_up(&self, v: DVec3) -> Option<DVec3> {
        let v = v.try_normalize()?;
        let t = self.turn_for(v)? + self.calib;
        let (a0, r0) = (self.anchor_up, self.anchor_up.cross(self.nu));
        let a = if t == 0.0 { a0 } else { a0 * t.cos() + r0 * t.sin() };
        let w = a - v * a.dot(v);
        let len = w.length();
        (len.is_finite() && len >= 1e-6).then(|| w / len)
    }

    /// The predicted turn `t` (layout radians) of `lock_up` along `v` (unit), before the calibration. With the layout's
    /// anchor up `a0`, `r0 = a0 x nu` and `a(t) = cos t a0 + sin t r0`, the unlevelled layout under the anchor up `a(t)` is
    /// the laid one turned by `t` (the anchor frame carried along `v` onto the anchor plane fixes it), and the first
    /// frame's levelling turns that by about `-t_R ramp(mu)` (clamped): `mu` the laid picture's mean up on the screen of
    /// `v` against `a0` (measured as the levelling measures), `t_R` the anchor up whose screen direction along `v` is
    /// that mean (the mean's screen direction carried onto the anchor plane along `v`). So `t = clamp(t_R ramp(mu),
    /// +-lim)`: 0 where the levelling would skip, `t_R` where it zeroes in full (exact: the first frame's levelled mean
    /// is the laid one's), the clamp where it is clamped. 0 for a layout the levelling does not act on (its anchor frame
    /// alone fixes it). `None` when the anchor plane is seen edge-on along `v` or `a0` has no direction on its screen.
    fn turn_for(&self, v: DVec3) -> Option<f64> {
        let (a0, nu) = (self.anchor_up, self.nu);
        let vn = v.dot(nu);
        if vn.is_nan() || vn.abs() < f64::from(crate::stamp_bake::LOCK_MIN_FACING) || a0 == DVec3::ZERO {
            return None;
        }
        let r0 = a0.cross(nu);
        if !self.levelled {
            return Some(0.0);
        }
        let (e_right, e_up) = view_screen(r0, a0, v)?;
        let m = self.mean(v, e_right, e_up);
        // S4c, test builds (option (b), `SeedRule::B`): a layout laid by the shortest arc is laid by it again at the first
        // frame (`arc_turn`). The production rule (option (e)) lays the first frame carried along the view and lays it
        // again by the shortest arc only where that clamps: the prediction below (build-S4c.md: predicting the switch
        // made the fixer of S4's rows worse, so it is not predicted).
        #[cfg(test)]
        if let (super::SeedRule::B, Some(n)) = (super::seed_turn_knob::rule(), self.arc_out) {
            let d = e_up * m.phi.cos() - e_right * m.phi.sin();
            let c = d - v * (d.dot(nu) / vn);
            return Some(self.arc_turn(&m, c.dot(r0).atan2(c.dot(a0)), v, n));
        }
        let Some((ramp, lim)) = level_scale(&m, self.reach, self.diag) else { return Some(0.0) };
        // The screen direction of the laid picture's mean up, carried onto the anchor plane along `v`.
        let d = e_up * m.phi.cos() - e_right * m.phi.sin();
        let c = d - v * (d.dot(nu) / vn);
        let t_r = c.dot(r0).atan2(c.dot(a0));
        Some(if t_r.is_finite() { (t_r * ramp).clamp(-lim, lim) } else { 0.0 })
    }

    /// S4c, test builds (option (b), `SeedRule::B`): `turn_for` of a layout laid by the shortest arc from `n`. A drag's
    /// first frame along `v` whose up
    /// shows `a(t)` on the screen lays its seed by the shortest arc, at the anchor up `a(t + delta)` (`arc_delta`), and
    /// levels it towards `a(t)`'s screen direction: the unlevelled layout is the laid one turned by `t + delta`, its mean
    /// lies `phi = t_R + delta` from the aim (`t_R` as `turn_for`), and the levelling turns it back by `clamp(phi
    /// ramp(phi))`. So `t = clamp(phi ramp(phi), +-lim) - delta` (`-delta` where the levelling would skip; the skip and
    /// the ramp read on `phi`, an angle on the anchor plane, in place of the screen's mean angle): `t_R` where the
    /// levelling zeroes in full, as for a carried layout. `delta` is taken at `t_R`, then once more at the turn found.
    #[cfg(test)]
    fn arc_turn(&self, m: &LevelAngle, t_r: f64, v: DVec3, n: DVec3) -> f64 {
        if !t_r.is_finite() {
            return 0.0;
        }
        let mut t = t_r;
        for _ in 0..2 {
            let delta = self.arc_delta(t, v, n).unwrap_or(0.0);
            let phi = t_r + delta;
            t = match level_scale(&LevelAngle { phi, ..*m }, self.reach, self.diag) {
                Some((ramp, lim)) => (phi * ramp).clamp(-lim, lim) - delta,
                None => -delta,
            };
            if !t.is_finite() {
                return 0.0;
            }
        }
        t
    }

    /// S4c: the angle (layout radians, counter-clockwise as `turn_for`'s turns) from the anchor up `a(t)` to the anchor up
    /// that a frame along `v` with the normal `n` whose up shows `a(t)` on the screen gets by the shortest arc from `n`
    /// onto the anchor plane (the frame's up: `a(t)` carried onto the plane of `n` along `v`). `None` where the plane of
    /// `n` is seen edge-on or no direction is left.
    #[cfg(test)]
    fn arc_delta(&self, t: f64, v: DVec3, n: DVec3) -> Option<f64> {
        let (a0, nu) = (self.anchor_up, self.nu);
        let a = a0 * t.cos() + a0.cross(nu) * t.sin();
        let vn = v.dot(n);
        if vn.is_nan() || vn.abs() < f64::from(crate::stamp_bake::LOCK_MIN_FACING) {
            return None;
        }
        let u = a - v * (a.dot(n) / vn);
        let u = (u - n * u.dot(n)).try_normalize()?;
        let x = glam::DQuat::from_rotation_arc(n, nu) * u;
        let d = x.dot(a.cross(nu)).atan2(x.dot(a));
        d.is_finite().then_some(d)
    }

    /// Test builds: the windowed mean angle of the laid picture's up on the screen of `v` against `up` seen along `v` (as
    /// the levelling measures it against the frame's up; `None` when `up` has no direction there).
    #[cfg(test)]
    pub(crate) fn mean_against(&self, v: DVec3, right: DVec3, up: DVec3) -> Option<LevelAngle> {
        let (e_right, e_up) = view_screen(right, up, v)?;
        Some(self.mean(v, e_right, e_up))
    }
}

/// `a` projected onto the plane perpendicular to `nu` (unit) and normalised (zero when nothing is left).
fn on_plane(a: DVec3, nu: DVec3) -> DVec3 {
    (a - nu * a.dot(nu)).normalize_or_zero()
}

/// Test builds (S4b, build-S4b.md): per calling thread the measuring variants of a steady build with a lock's view: the
/// carry alone (the levelling as S4 built it, `carry_only`), another levelling window over the smaller reach (`window`;
/// 0: `LEVEL_WINDOW`), exact seeds levelled too (`exact`). Default: the production path.
#[cfg(test)]
pub(crate) mod s4b_knob {
    use std::cell::Cell;

    #[derive(Copy, Clone, Debug, Default, PartialEq)]
    pub(crate) struct S4b {
        pub(crate) carry_only: bool,
        pub(crate) window: f64,
        pub(crate) exact: bool,
    }

    thread_local! {
        static K: Cell<S4b> = const { Cell::new(S4b { carry_only: false, window: 0.0, exact: false }) };
    }

    pub(crate) fn set(k: S4b) {
        K.with(|c| c.set(k));
    }

    pub(crate) fn get() -> S4b {
        K.with(Cell::get)
    }
}

/// Test builds: per calling thread the smooth surface switched off (`set_proxy_off`: S4c's path, for the comparisons),
/// used also over an exact developable seed (`set_keep_exact_off`), or S4b's levelling window for it (`set_old_window`).
#[cfg(test)]
pub(crate) mod smooth_knob {
    use std::cell::Cell;

    thread_local! {
        static OLD_WINDOW: Cell<bool> = const { Cell::new(false) };
        static PROXY_OFF: Cell<bool> = const { Cell::new(false) };
        static KEEP_EXACT_OFF: Cell<bool> = const { Cell::new(false) };
    }

    /// The smooth surface used also where the front's seed is exact on a developable surface.
    pub(crate) fn set_keep_exact_off(off: bool) {
        KEEP_EXACT_OFF.with(|c| c.set(off));
    }

    pub(crate) fn keep_exact_off() -> bool {
        KEEP_EXACT_OFF.with(Cell::get)
    }

    /// The smooth surface (smooth over facets) switched off on this thread.
    pub(crate) fn set_proxy_off(off: bool) {
        PROXY_OFF.with(|c| c.set(off));
    }

    pub(crate) fn proxy_off() -> bool {
        PROXY_OFF.with(Cell::get)
    }

    /// The view levelling's window as S4b built it (`LEVEL_WINDOW` x the smaller reach, fall-off `(1 - d^2)^2`), for
    /// the comparisons.
    pub(crate) fn set_old_window(old: bool) {
        OLD_WINDOW.with(|c| c.set(old));
    }

    pub(crate) fn old_window() -> bool {
        OLD_WINDOW.with(Cell::get)
    }
}

/// Test builds: per calling thread the triangles the capsule's sphere queries returned (each query's count, summed; the
/// S2 checker compares it with the legacy collect's candidates).
#[cfg(test)]
pub(crate) mod capsule_hits {
    use std::cell::Cell;

    thread_local! {
        static N: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn add(n: usize) {
        N.with(|c| c.set(c.get() + n as u64));
    }

    /// The count so far on this thread, then reset.
    pub(crate) fn take() -> u64 {
        N.with(|c| c.replace(0))
    }
}

/// Test builds (S4), per calling thread: levelling switched off (the turn only: a layout it would level is still turned
/// by hand and captured); a turn by hand before it (degrees, the layout turned as `turn_layout` does before the
/// levelling measures it: `steady_levelling_zeroes_the_mean_angle`); the record of the last levelling (the mean angle
/// before, the turn, the mean angle measured again after it); and, while capturing, the layout (stored triangles and
/// seam-edge ends, f64) before and after the turn (`steady_levelling_is_rigid`).
#[cfg(test)]
pub(crate) mod level_knob {
    use std::cell::{Cell, RefCell};

    use glam::DVec2;

    use super::LevelAngle;

    /// The last levelling on this thread: (mean angle before, turn in radians, mean angle after).
    pub(crate) type Record = (LevelAngle, f64, LevelAngle);
    /// A layout as levelling sees it: stored triangles (local triangle, corners, depths) and seam-edge ends.
    pub(crate) type Captured = (Vec<(u32, [DVec2; 3], [f64; 3])>, Vec<[DVec2; 2]>);

    thread_local! {
        static OFF: Cell<bool> = const { Cell::new(false) };
        static PRE_TURN: Cell<f64> = const { Cell::new(0.0) };
        static LAST: Cell<Option<Record>> = const { Cell::new(None) };
        static CAPTURE: Cell<bool> = const { Cell::new(false) };
        static LAYOUTS: RefCell<Option<(Captured, Captured)>> = const { RefCell::new(None) };
    }

    pub(crate) fn set_capture(on: bool) {
        CAPTURE.with(|c| c.set(on));
    }

    pub(crate) fn capture() -> bool {
        CAPTURE.with(Cell::get)
    }

    pub(crate) fn store(before: Captured, after: Captured) {
        LAYOUTS.with(|c| *c.borrow_mut() = Some((before, after)));
    }

    /// The last captured (before, after) on this thread, then cleared.
    pub(crate) fn take_layouts() -> Option<(Captured, Captured)> {
        LAYOUTS.with(|c| c.borrow_mut().take())
    }

    pub(crate) fn set_off(off: bool) {
        OFF.with(|c| c.set(off));
    }

    pub(crate) fn off() -> bool {
        OFF.with(Cell::get)
    }

    /// Turns every levelled layout of this thread by `deg` degrees before the levelling measures it (0: none).
    pub(crate) fn set_pre_turn(deg: f64) {
        PRE_TURN.with(|c| c.set(deg));
    }

    pub(crate) fn pre_turn() -> f64 {
        PRE_TURN.with(Cell::get)
    }

    pub(crate) fn record(r: Record) {
        LAST.with(|c| c.set(Some(r)));
    }

    /// The last levelling's record on this thread, then cleared.
    pub(crate) fn take() -> Option<Record> {
        LAST.with(|c| c.replace(None))
    }
}

/// Test builds: a switch that keeps the hole offset (plan 3.4 step 4) from being applied on the calling thread
/// (`steady_hole_under_the_centre`'s old-path row).
#[cfg(test)]
pub(crate) mod hole_offset_knob {
    use std::cell::Cell;

    thread_local! {
        static OFF: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) fn set_off(off: bool) {
        OFF.with(|c| c.set(off));
    }

    pub(crate) fn off() -> bool {
        OFF.with(Cell::get)
    }
}

