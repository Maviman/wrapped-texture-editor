// Owner: unmirror (2026-12-03, docs/plans/UNMIRROR_PLAN.md; ARCHITECTURE 5.21 "Unmirror", 6.1b). A model whose
// mirrored halves or repeated parts use the same texture area shows paint on one of them on all of them: the model's
// property (`uv_share`). With `ImportOptions::unmirror` the importer gives every such part its own texture set: one
// part keeps the set, every other part that overlaps it goes to a copy set `<set>_copy<k>` whose texture starts as a
// copy of the set's texture. The UVs are not changed (lossless); the copies are new materials, so the exported model
// (`export`, "Model") carries them.

use std::collections::HashMap;

use crate::ids::{TextureSetId, TriId};
use crate::import::ImportedTexture;
use crate::mesh::{MeshData, RawMaterial, RawMesh, RawObjects, RawTriangle, TriFlags};
use crate::mesh_build::{NormalizeOptions, normalize_with_objects};
use crate::uv_share::{UV_SHARE_RES, UV_SHARE_TILED_MAX, box_area, raster, raster_side};

/// Most texture sets one set may become (the set and its copies). A set whose parts would need more (a tiled texture,
/// many repeats) is left as it is and named in `UnmirrorReport::too_many`.
pub const UNMIRROR_MAX_SETS: usize = 8;
/// Least overlap that counts, as a share of the texture area (1e-4: ten by ten texels of a 1,024 texture); smaller
/// overlaps (slivers along borders, single folded triangles) are left shared.
pub const UNMIRROR_MIN_SHARED: f64 = 1e-4;
/// Least overlap that counts in raster texels, whatever the raster side.
pub const UNMIRROR_MIN_TEXELS: usize = 16;

/// What `apply` changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnmirrorReport {
    /// The sets that were split, in set order.
    pub split: Vec<SplitSet>,
    /// Sets that share texture area but would need more than `UNMIRROR_MAX_SETS` sets: left as they were.
    pub too_many: Vec<String>,
}

/// One split set: its name and the names of its copy sets (copy 1 first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitSet {
    pub name: String,
    pub copies: Vec<String>,
}

impl UnmirrorReport {
    /// Number of texture sets the split added.
    pub fn sets_added(&self) -> usize {
        self.split.iter().map(|s| s.copies.len()).sum()
    }
}

/// The colouring of a mesh: per triangle its colour (0 = stays in its set, `k` = copy `k`), per set the number of
/// colours (1 = unchanged) and whether it was left alone for needing too many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnmirrorPlan {
    pub colour: Vec<u8>,
    pub colours: Vec<u8>,
    pub too_many: Vec<bool>,
}

impl UnmirrorPlan {
    /// True when some set is split.
    pub fn splits(&self) -> bool {
        self.colours.iter().any(|&n| n > 1)
    }
}

/// Union-find with path halving.
fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// Twice the signed UV area of triangle `t` (f64).
fn uv_area2(mesh: &MeshData, t: TriId) -> f64 {
    let uv = mesh.tri_uvs(t);
    let (a, b, c) = (uv[0].as_dvec2(), uv[1].as_dvec2(), uv[2].as_dvec2());
    (b - a).perp_dot(c - a)
}

/// The parts of one set's triangles `tris`: triangles joined by an edge with the same two positions and the same two
/// UVs (bit patterns, -0.0 = +0.0) and the same UV winding are one part, so a mirrored island splits at its seam into
/// its two halves. Returns per triangle (index into `tris`) its part, and the part count; parts are numbered by their
/// first triangle.
fn parts(mesh: &MeshData, tris: &[TriId], negative: &[bool]) -> (Vec<u32>, usize) {
    let n = tris.len();
    let mut parent: Vec<u32> = (0..n as u32).collect();
    let key = |v: u32| -> [u32; 5] {
        let (p, uv) = (mesh.positions[v as usize] + glam::Vec3::ZERO, mesh.uvs[v as usize] + glam::Vec2::ZERO);
        [p.x.to_bits(), p.y.to_bits(), p.z.to_bits(), uv.x.to_bits(), uv.y.to_bits()]
    };
    let mut edges: HashMap<([u32; 5], [u32; 5], bool), u32> = HashMap::with_capacity(n * 2);
    for (i, &t) in tris.iter().enumerate() {
        let v = mesh.tri(t).map(key);
        for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
            if a == b {
                continue;
            }
            let k = if a < b { (a, b, negative[i]) } else { (b, a, negative[i]) };
            match edges.get(&k) {
                Some(&j) => {
                    let (ri, rj) = (find(&mut parent, i as u32), find(&mut parent, j));
                    if ri != rj {
                        // The lower root wins: part numbers follow the first triangle.
                        let (lo, hi) = if ri < rj { (ri, rj) } else { (rj, ri) };
                        parent[hi as usize] = lo;
                    }
                }
                None => {
                    edges.insert(k, i as u32);
                }
            }
        }
    }
    let mut number: HashMap<u32, u32> = HashMap::new();
    let mut part = Vec::with_capacity(n);
    for i in 0..n as u32 {
        let root = find(&mut parent, i);
        let next = number.len() as u32;
        part.push(*number.entry(root).or_insert(next));
    }
    (part, number.len())
}

/// Colours the parts of every texture set of `mesh` (UNMIRROR_PLAN 2): parts of the set's majority UV winding first,
/// then larger UV area first, then the lower first triangle; each part takes the lowest colour whose parts it overlaps
/// by less than `UNMIRROR_MIN_SHARED` of the texture (and `UNMIRROR_MIN_TEXELS`), on `uv_share`'s raster. A part with
/// a footprint over more than `UV_SHARE_TILED_MAX` textures (tiling) stays in colour 0 and blocks nothing. Depends on
/// the mesh only (UVs, positions, sets), never on texture sizes, so every import path gets the same plan.
pub fn plan(mesh: &MeshData) -> UnmirrorPlan {
    let ntri = mesh.tri_count() as usize;
    let mut colour = vec![0u8; ntri];
    let mut colours = vec![1u8; mesh.sets.len()];
    let mut too_many = vec![false; mesh.sets.len()];
    let mut by_set: Vec<Vec<TriId>> = vec![Vec::new(); mesh.sets.len()];
    for t in 0..ntri as TriId {
        if let Some(s) = mesh.tri_set(t)
            && let Some(list) = by_set.get_mut(s.index())
        {
            list.push(t);
        }
    }
    let mut mask: Vec<u16> = Vec::new();
    for (s, tris) in by_set.iter().enumerate() {
        if tris.len() < 2 {
            continue;
        }
        let area2: Vec<f64> = tris.iter().map(|&t| uv_area2(mesh, t)).collect();
        let negative: Vec<bool> = area2.iter().map(|&a| a < 0.0).collect();
        // The majority winding by UV area, as `mesh_build` decides UV_MIRRORED (a tie counts as negative).
        let (neg, pos) = area2.iter().filter(|a| a.is_finite()).fold((0.0, 0.0), |(n, p), &a| if a < 0.0 { (n - a, p) } else { (n, p + a) });
        let majority_negative = neg >= pos;
        let (part, count) = parts(mesh, tris, &negative);
        if count < 2 {
            continue;
        }
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (i, &p) in part.iter().enumerate() {
            members[p as usize].push(i);
        }
        let tiling: Vec<bool> =
            members.iter().map(|m| m.iter().any(|&i| box_area(mesh, tris[i]) > UV_SHARE_TILED_MAX)).collect();
        let area: Vec<f64> = members.iter().map(|m| m.iter().map(|&i| area2[i].abs()).filter(|a| a.is_finite()).sum()).collect();
        let mut order: Vec<usize> = (0..count).collect();
        // Parts are numbered by their first triangle, so the part number is the last key.
        order.sort_by(|&a, &b| {
            let minority = |p: usize| negative[members[p][0]] != majority_negative;
            minority(a).cmp(&minority(b)).then(area[b].total_cmp(&area[a])).then(a.cmp(&b))
        });
        let r = raster_side(mesh, tris, UV_SHARE_RES);
        let min_shared = ((UNMIRROR_MIN_SHARED * r as f64 * r as f64) as usize).max(UNMIRROR_MIN_TEXELS);
        mask.clear();
        mask.resize(r as usize * r as usize, 0);
        let mut part_colour = vec![0u8; count];
        let mut used = 1usize;
        let mut overflow = false;
        for &p in &order {
            if tiling[p] {
                continue;
            }
            let mut counts = [0usize; 16];
            for &i in &members[p] {
                raster(mesh.tri_uvs(tris[i]), r, UV_SHARE_TILED_MAX, &mut |x| {
                    let mut m = mask[x];
                    while m != 0 {
                        counts[m.trailing_zeros() as usize] += 1;
                        m &= m - 1;
                    }
                });
            }
            let Some(c) = (0..UNMIRROR_MAX_SETS).find(|&c| counts[c] < min_shared) else {
                overflow = true;
                break;
            };
            part_colour[p] = c as u8;
            used = used.max(c + 1);
            for &i in &members[p] {
                raster(mesh.tri_uvs(tris[i]), r, UV_SHARE_TILED_MAX, &mut |x| mask[x] |= 1 << c);
            }
        }
        if overflow {
            too_many[s] = true;
            continue;
        }
        colours[s] = used as u8;
        for (i, &t) in tris.iter().enumerate() {
            colour[t as usize] = part_colour[part[i] as usize];
        }
    }
    UnmirrorPlan { colour, colours, too_many }
}

/// Splits the sets of `mesh` by `plan(mesh)` (UNMIRROR_PLAN 2 "Apply"): the copies become new materials
/// `<material>_copy<k>` (appended, so every original set keeps its id and the copy sets follow them) with new
/// texture entries `<set>_copy<k>` cloned from the set's texture (appended to `textures`), and the mesh is normalized
/// again from its own triangles (`normalize_with_objects`, same model name and texture names), objects in their
/// original order. A mesh with nothing to split, or with the generated layout (`fallback`), is returned unchanged.
pub fn apply(mesh: MeshData, textures: &mut Vec<ImportedTexture>, model_name: &str, fallback: bool) -> (MeshData, UnmirrorReport) {
    if fallback {
        return (mesh, UnmirrorReport::default());
    }
    let plan = plan(&mesh);
    let too_many: Vec<String> =
        plan.too_many.iter().enumerate().filter(|&(_, &t)| t).map(|(s, _)| mesh.sets[s].name.clone()).collect();
    if !plan.splits() {
        return (mesh, UnmirrorReport { split: Vec::new(), too_many });
    }
    let mut materials: Vec<RawMaterial> = mesh
        .materials
        .iter()
        .map(|m| RawMaterial {
            name: m.name.clone(),
            base_color: m.base_color,
            double_sided: m.double_sided,
            texture: m.texture_set.and_then(|s| mesh.sets.get(s.index())).and_then(|set| set.texture),
        })
        .collect();
    // (original material, colour) -> copy material; per split set and copy its copy materials (to name the new sets).
    let mut copy_of: HashMap<(u32, u8), u32> = HashMap::new();
    let mut set_copies: Vec<(usize, Vec<Vec<u32>>)> = Vec::new();
    for (s, set) in mesh.sets.iter().enumerate() {
        let n = plan.colours[s];
        if n < 2 {
            continue;
        }
        let mut copies = Vec::new();
        for k in 1..n {
            let copy_name = format!("{}_copy{k}", set.name);
            let texture = set.texture.map(|t| {
                let (reference, image) =
                    textures.get(t as usize).map_or((String::new(), None), |o| (o.reference.clone(), o.image.clone()));
                textures.push(ImportedTexture { name: copy_name.clone(), reference, image });
                textures.len() as u32 - 1
            });
            let mut these = Vec::new();
            for &m in &set.materials {
                let original = &mesh.materials[m as usize];
                let name = if original.name.is_empty() { copy_name.clone() } else { format!("{}_copy{k}", original.name) };
                materials.push(RawMaterial {
                    name,
                    base_color: original.base_color,
                    double_sided: original.double_sided,
                    texture,
                });
                let index = materials.len() as u32 - 1;
                copy_of.insert((m, k), index);
                these.push(index);
            }
            copies.push(these);
        }
        set_copies.push((s, copies));
    }
    let triangles: Vec<RawTriangle> = (0..mesh.tri_count())
        .map(|t| {
            let material = mesh.tri_material[t as usize];
            let c = plan.colour[t as usize];
            let no_uv = mesh.tri_flags[t as usize].contains(TriFlags::NO_UV);
            RawTriangle {
                positions: mesh.tri_positions(t),
                normals: Some(mesh.tri_normals(t)),
                uvs: if no_uv { None } else { Some(mesh.tri_uvs(t)) },
                material: if c > 0 { copy_of.get(&(material, c)).copied().unwrap_or(material) } else { material },
            }
        })
        .collect();
    let objects = RawObjects { tri_object: mesh.tri_object.clone(), names: mesh.objects.iter().map(|o| o.name.clone()).collect() };
    let opts = NormalizeOptions {
        generate_fallback_uvs: false,
        model_name: model_name.to_owned(),
        texture_names: textures.iter().map(|t| t.name.clone()).collect(),
    };
    let (mut out, _) = normalize_with_objects(RawMesh { triangles, materials }, &objects, &opts);
    // Names: every original set keeps its name (it comes first, in the same order); copy `k` of a set is
    // `<set>_copy<k>`, made unique like `normalize` does (`_2`, `_3`).
    for (s, set) in mesh.sets.iter().enumerate() {
        if let Some(out_set) = out.sets.get_mut(s) {
            out_set.name = set.name.clone();
        }
    }
    let mut copy_sets: Vec<(usize, Vec<TextureSetId>)> = Vec::new();
    for (s, copies) in &set_copies {
        let mut ids = Vec::new();
        for (k, these) in copies.iter().enumerate() {
            // A copy's set: that of its first material with triangles of that colour.
            let Some(id) = these.iter().find_map(|&m| out.materials.get(m as usize).and_then(|m| m.texture_set)) else { continue };
            let base = format!("{}_copy{}", mesh.sets[*s].name, k + 1);
            let mut name = base.clone();
            let mut suffix = 2;
            while out.sets.iter().enumerate().any(|(i, other)| i != id.index() && other.name == name) {
                name = format!("{base}_{suffix}");
                suffix += 1;
            }
            out.sets[id.index()].name = name;
            ids.push(id);
        }
        copy_sets.push((*s, ids));
    }
    // Objects in their first-pass order (the names are unique and survive the second pass).
    if out.objects.len() == mesh.objects.len() {
        let old_index: HashMap<&str, u32> = mesh.objects.iter().enumerate().map(|(i, o)| (o.name.as_str(), i as u32)).collect();
        let map: Option<Vec<u32>> = out.objects.iter().map(|o| old_index.get(o.name.as_str()).copied()).collect();
        if let Some(map) = map {
            let mut objects = out.objects.clone();
            for (new, &old) in map.iter().enumerate() {
                objects[old as usize] = out.objects[new].clone();
            }
            out.objects = objects;
            for o in &mut out.tri_object {
                *o = map[*o as usize];
            }
        }
    }
    let split = copy_sets
        .into_iter()
        .map(|(s, ids)| SplitSet {
            name: mesh.sets[s].name.clone(),
            copies: ids.iter().map(|id| out.sets[id.index()].name.clone()).collect(),
        })
        .collect();
    (out, UnmirrorReport { split, too_many })
}

#[cfg(test)]
#[path = "unmirror_tests.rs"]
mod tests;
