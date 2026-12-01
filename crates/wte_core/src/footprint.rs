//! Steady wrap (STEADY_WRAP_PLAN 3.2, ARCHITECTURE.md 5.12): the footprint probe. A steady wrapped stamp's drag,
//! placement and hover take their frame from the surface under the whole picture rather than from the one triangle
//! under the cursor: 19 parallel rays across the picture's footprint, a robust normal and a robust height fit, and the
//! centre dropped onto the fitted surface when it sits on a small raised (or sunken) part.
//!
//! Choices the plan leaves open or that the E0 measurements changed (docs/notes/wraplock/e0.md section 3, build-S1.md):
//! - The height fit takes the rings only (the centre sample is tested against the surface round it, never fitted with
//!   it): with the centre in the fit a rod's tip seen from straight above bends the paraboloid, the inner ring is
//!   thrown out with the centre and the outer ring alone (one radius) makes the fit singular (E0's fallback to the tip).
//! - A singular paraboloid falls back to a plane fit of the same samples.
//! - A dropped centre goes to the nearest point of the fitted surface (the foot of a rod standing on it), and the
//!   normal is the fitted surface's normal there: the samples' mean normal is the normal where the rays land, which for
//!   an oblique view of a rod's tip is beside the rod, not at its foot (E0: 8.4 degrees off at 45 degrees).
//! - A kept centre: the normal is the samples' mean normal (plan step 6), with the dead band to the hit's normal.
//!
//! Everything runs in f64, serially, in the fixed sample order (centre, inner ring, outer ring, ascending angle).

use glam::{DVec3, Vec3};

use crate::bvh::Hit;
use crate::document::Document;
use crate::math::Ray;

/// The probe's result: the frame's normal and origin, the samples kept and whether the centre sample was dropped.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FootprintProbe {
    pub normal: Vec3,
    pub origin: Vec3,
    pub kept: u32,
    pub centre_dropped: bool,
}

/// The two rings of samples: radius over `m`, count, angle of the first sample (degrees, from the camera's right).
pub const PROBE_RINGS: [(f32, u32, f32); 2] = [(0.45, 6, 0.0), (0.85, 12, 15.0)];
/// Fewer kept samples than this: the probe gives the centre hit itself.
pub const PROBE_MIN_KEPT: u32 = 7;
/// Normal filter: a sample whose normal is more than `max(2 x median, PROBE_NORMAL_DEG)` from the mean is dropped.
pub const PROBE_NORMAL_DEG: f32 = 15.0;
/// Depth filter: a sample whose height is more than `max(3 x 1.4826 x median |r|, PROBE_DEPTH_FLOOR x m)` off the
/// fitted surface is dropped.
pub const PROBE_DEPTH_FLOOR: f32 = 0.1;
/// A kept centre whose hit normal lies within this angle of the probe's normal keeps the hit normal (a smooth surface
/// behaves bit for bit as before).
pub const PROBE_DEAD_BAND_DEG: f32 = 0.5;
/// Steps of the nearest-point search of a dropped centre on the fitted surface.
const FOOT_STEPS: usize = 64;

impl Document {
    /// Steady wrap (STEADY_WRAP_PLAN 3.2): the footprint probe. `centre` = the cursor ray; `right`, `up` = two unit
    /// directions across it (the camera's); `m` = the smaller half size of the picture as baked. Every ray goes through
    /// `Document::raycast` (hidden objects passed through, `Cull::None`). `None` when the centre ray hits nothing (no
    /// move, no placement, as without the probe).
    pub fn footprint_probe(&self, centre: &Ray, right: Vec3, up: Vec3, m: f32) -> Option<FootprintProbe> {
        footprint_probe_by(&|r: &Ray| self.raycast(r), centre, right, up, m)
    }
}

/// `Document::footprint_probe` with any ray caster (the tests' models).
pub(crate) fn footprint_probe_by(
    cast: &dyn Fn(&Ray) -> Option<Hit>,
    centre: &Ray,
    right: Vec3,
    up: Vec3,
    m: f32,
) -> Option<FootprintProbe> {
    probe_detail(cast, centre, right, up, m).map(|d| d.probe)
}

/// The probe and what the tests look at: whether it fell back to the hit and every sample's residual against the
/// final fit (over `m`, NaN for a miss or a fallback).
#[derive(Clone, Debug)]
pub(crate) struct ProbeDetail {
    pub(crate) probe: FootprintProbe,
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the tests"))]
    pub(crate) fallback: bool,
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the tests"))]
    pub(crate) residual: Vec<f64>,
}

/// One round of the probe (plan 3.2 steps 3-4): the normal filter, the fit, the depth filter.
struct Round {
    /// The normal-filtered set and what the depth filter kept of it (sample indices, ascending).
    s1: Vec<usize>,
    s2: Vec<usize>,
    /// The fit's frame (x, y, z = the mean normal of `s1`) and origin.
    frame: [DVec3; 3],
    o: DVec3,
    /// `h = k0 + k1 x + k2 y + k3 (x^2 + y^2)` (`k3 = 0` for the plane fallback).
    k: [f64; 4],
    /// Every sample's residual (NaN for a miss).
    res: Vec<f64>,
}

impl Round {
    fn height(&self, u: f64, v: f64) -> f64 {
        self.k[0] + self.k[1] * u + self.k[2] * v + self.k[3] * (u * u + v * v)
    }

    fn slope(&self, u: f64, v: f64) -> (f64, f64) {
        (self.k[1] + 2.0 * self.k[3] * u, self.k[2] + 2.0 * self.k[3] * v)
    }

    fn local(&self, p: DVec3) -> (f64, f64, f64) {
        let q = p - self.o;
        (q.dot(self.frame[0]), q.dot(self.frame[1]), q.dot(self.frame[2]))
    }

    fn world(&self, u: f64, v: f64) -> DVec3 {
        self.o + self.frame[0] * u + self.frame[1] * v + self.frame[2] * self.height(u, v)
    }

    fn normal_at(&self, u: f64, v: f64) -> Option<DVec3> {
        let (fu, fv) = self.slope(u, v);
        (self.frame[2] - self.frame[0] * fu - self.frame[1] * fv).try_normalize()
    }

    /// The point of the fitted surface nearest `p` (Gauss-Newton from the point straight below `p`), as local
    /// `(u, v)`. Falls back to the point straight below when the search does not settle or moves farther than `reach`.
    fn foot(&self, p: DVec3, reach: f64) -> (f64, f64) {
        let (pu, pv, ph) = self.local(p);
        let (mut u, mut v) = (pu, pv);
        let tol = 1e-12 * (reach + (p - self.o).length()).max(1e-30);
        for _ in 0..FOOT_STEPS {
            let (fu, fv) = self.slope(u, v);
            let r = self.height(u, v) - ph;
            let (gu, gv) = (u - pu + fu * r, v - pv + fv * r);
            let (a, b, c) = (1.0 + fu * fu, fu * fv, 1.0 + fv * fv);
            let det = a * c - b * b;
            if !det.is_finite() || det <= 0.0 {
                return (pu, pv);
            }
            let (du, dv) = ((c * gu - b * gv) / det, (a * gv - b * gu) / det);
            u -= du;
            v -= dv;
            if !(u.is_finite() && v.is_finite()) || (u - pu).hypot(v - pv) > reach {
                return (pu, pv);
            }
            if du.hypot(dv) <= tol {
                return (u, v);
            }
        }
        (pu, pv)
    }
}

/// The median of `v` (sorted in place); 0 for an empty slice.
fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { 0.5 * (v[m - 1] + v[m]) }
}

/// Solves the symmetric positive definite system `a x = b` (`n x n`, row-major) by Cholesky; `None` when a pivot is
/// not positive (relative to the largest diagonal element) or the solution is not finite.
pub(crate) fn solve_spd(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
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

/// Least squares of `h = k0 + k1 x + k2 y [+ k3 (x^2 + y^2)]` over `pts` (`(x, y, h)`); the paraboloid when its normal
/// equations are regular, else the plane; `None` when neither is. The system is built in units of `unit` (the
/// probe's `m`) and the coefficients scaled back, so the regularity test (relative to the largest diagonal element)
/// and the result do not depend on the model's units: in world units the columns `1, x, y, x^2 + y^2` differ by
/// `m^4`, and a picture of half size under about 2.5e-3 units (or over about 3,500) took the plane (check-S1.md).
fn fit_heights(pts: &[(f64, f64, f64)], unit: f64) -> Option<[f64; 4]> {
    for n in [4usize, 3] {
        let mut a = vec![0.0f64; n * n];
        let mut b = vec![0.0f64; n];
        for &(x, y, h) in pts {
            let (x, y, h) = (x / unit, y / unit, h / unit);
            let f = [1.0, x, y, x * x + y * y];
            for i in 0..n {
                b[i] += f[i] * h;
                for j in 0..n {
                    a[i * n + j] += f[i] * f[j];
                }
            }
        }
        if let Some(k) = solve_spd(&a, &b, n) {
            // `h / unit = k0 + k1 x / unit + k2 y / unit + k3 (x^2 + y^2) / unit^2`.
            return Some([k[0] * unit, k[1], k[2], if n == 4 { k[3] / unit } else { 0.0 }]);
        }
    }
    None
}

/// The angle between two unit vectors, degrees.
fn angle_deg(a: DVec3, b: DVec3) -> f64 {
    a.dot(b).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Plan 3.2 steps 1-7 (with the changes named in the module comment).
pub(crate) fn probe_detail(
    cast: &dyn Fn(&Ray) -> Option<Hit>,
    centre: &Ray,
    right: Vec3,
    up: Vec3,
    m: f32,
) -> Option<ProbeDetail> {
    let c = cast(centre)?;
    // Step 1: the centre, then per ring its rays with the centre's direction and the origin moved across it.
    let mut samples: Vec<Option<(DVec3, DVec3)>> = vec![Some((c.position.as_dvec3(), c.normal.as_dvec3()))];
    for (rho, count, first) in PROBE_RINGS {
        for k in 0..count {
            let a = (first + 360.0 * k as f32 / count as f32).to_radians();
            let ray = Ray { origin: centre.origin + (right * a.cos() + up * a.sin()) * (rho * m), dir: centre.dir };
            samples.push(cast(&ray).map(|h| (h.position.as_dvec3(), h.normal.as_dvec3())));
        }
    }
    let n = samples.len();
    let fallback = |kept: usize| ProbeDetail {
        probe: FootprintProbe { normal: c.normal, origin: c.position, kept: kept as u32, centre_dropped: false },
        fallback: true,
        residual: vec![f64::NAN; n],
    };
    let m64 = f64::from(m);
    let usable = m64.is_finite() && m64 > 0.0 && right.is_finite() && up.is_finite();
    let hits: Vec<usize> = (0..n).filter(|&i| samples[i].is_some()).collect();
    // Step 2.
    if !usable || hits.len() < PROBE_MIN_KEPT as usize {
        return Some(fallback(hits.len()));
    }
    let get = |i: usize| samples[i].unwrap_or((DVec3::ZERO, DVec3::ZERO));
    let round = |set: &[usize]| -> Option<Round> {
        // Step 3: the normal filter.
        let nbar = set.iter().map(|&i| get(i).1).sum::<DVec3>().try_normalize()?;
        let d: Vec<f64> = set.iter().map(|&i| angle_deg(get(i).1, nbar)).collect();
        let thr = (2.0 * median(&mut d.clone())).max(f64::from(PROBE_NORMAL_DEG));
        let s1: Vec<usize> = set.iter().zip(&d).filter(|(_, d)| **d <= thr).map(|(i, _)| *i).collect();
        if s1.len() < PROBE_MIN_KEPT as usize {
            return None;
        }
        // Step 4: the height fit in the frame of the mean normal, the rings only.
        let z = s1.iter().map(|&i| get(i).1).sum::<DVec3>().try_normalize()?;
        let (r, u) = (right.as_dvec3(), up.as_dvec3());
        let x = (r - z * r.dot(z)).try_normalize().or_else(|| (u - z * u.dot(z)).try_normalize())?;
        let y = z.cross(x);
        let o = s1.iter().map(|&i| get(i).0).sum::<DVec3>() / s1.len() as f64;
        let mut round = Round { s1, s2: Vec::new(), frame: [x, y, z], o, k: [0.0; 4], res: Vec::new() };
        let pts: Vec<(f64, f64, f64)> = round.s1.iter().filter(|&&i| i != 0).map(|&i| round.local(get(i).0)).collect();
        round.k = fit_heights(&pts, m64)?;
        round.res = (0..n)
            .map(|i| match samples[i] {
                Some((p, _)) => {
                    let (a, b, h) = round.local(p);
                    h - round.height(a, b)
                }
                None => f64::NAN,
            })
            .collect();
        let mad = 3.0 * 1.4826 * median(&mut round.s1.iter().map(|&i| round.res[i].abs()).collect::<Vec<f64>>());
        let lim = mad.max(f64::from(PROBE_DEPTH_FLOOR) * m64);
        round.s2 = round.s1.iter().copied().filter(|&i| round.res[i].abs() <= lim).collect();
        Some(round)
    };
    let Some(mut r) = round(&hits) else { return Some(fallback(hits.len())) };
    // The depth filter dropped a sample: steps 3-4 once more on the survivors (two rounds, fixed).
    if r.s2.len() < r.s1.len() {
        match round(&r.s2.clone()) {
            Some(again) => r = again,
            None => return Some(fallback(r.s2.len())),
        }
    }
    // Step 5.
    if r.s2.len() < PROBE_MIN_KEPT as usize {
        return Some(fallback(r.s2.len()));
    }
    let centre_kept = r.s2.contains(&0);
    let z = r.frame[2];
    let (normal, origin) = if centre_kept {
        // Steps 6-7: the samples' mean normal, the hit's own within the dead band; the hit's position.
        let hn = c.normal.as_dvec3();
        let normal = if angle_deg(z, hn) <= f64::from(PROBE_DEAD_BAND_DEG) { c.normal } else { z.as_vec3() };
        (normal, c.position)
    } else {
        // Step 7: the centre onto the fitted surface (its nearest point there), with that point's normal.
        let (u, v) = r.foot(c.position.as_dvec3(), f64::from(PROBE_RINGS[1].0) * m64);
        let normal = r.normal_at(u, v).unwrap_or(z);
        (normal.as_vec3(), r.world(u, v).as_vec3())
    };
    if !(normal.is_finite() && origin.is_finite()) {
        return Some(fallback(r.s2.len()));
    }
    Some(ProbeDetail {
        probe: FootprintProbe { normal, origin, kept: r.s2.len() as u32, centre_dropped: !centre_kept },
        fallback: false,
        residual: r.res.iter().map(|v| v / m64).collect(),
    })
}
