// Owner: unmirror (2026-12-03, docs/plans/UNMIRROR_PLAN.md 1; ARCHITECTURE 7.4 "Model"). The model as the app shows
// it, written as Wavefront OBJ + MTL next to the exported textures, so a model changed by Unmirror (its copy sets are
// new materials) can be used elsewhere with the painted textures. Static: positions after the importer's transforms
// (glTF nodes and skin pose, FBX units), no rig, no animation, base colour textures only.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::mesh::{MeshData, TriFlags};

/// The two files of a model export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFiles {
    pub obj: String,
    pub mtl: String,
}

/// A name for an OBJ / MTL statement (`o`, `newmtl`, `usemtl`): white space and control characters become `_`
/// (readers split on white space), empty = `fallback`.
fn statement_name(name: &str, fallback: &str) -> String {
    let cleaned: String = name.trim().chars().map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect();
    if cleaned.is_empty() { fallback.to_owned() } else { cleaned }
}

/// The material names of the MTL, one per material of `mesh` (unique, `_2`, `_3` for repeats).
pub fn material_names(mesh: &MeshData) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    mesh.materials
        .iter()
        .map(|m| {
            let base = statement_name(&m.name, "material");
            let mut name = base.clone();
            let mut suffix = 2;
            while !seen.insert(name.clone()) {
                name = format!("{base}_{suffix}");
                suffix += 1;
            }
            name
        })
        .collect()
}

/// The OBJ and MTL text of `mesh`. `textures[s]` is the file name of texture set `s` (the flattened texture of the
/// export, in the same folder); `mtl_file` the name of the MTL file; `title` goes into the header comment.
///
/// OBJ: one `v` / `vt` / `vn` per vertex of the mesh (`vt` with v flipped to OBJ's v-up, as the importer reads it),
/// faces grouped per object (`o <name>`, object order) and inside it per material (`usemtl`, material order),
/// `f a/a/a b/b/b c/c/c` (`a//a` for a triangle without usable UVs). MTL: one `newmtl` per material that has
/// triangles; a material with a texture set: `Kd 1 1 1` and `map_Kd <texture file>`, else `Kd` = its base colour;
/// `d` when the base colour's alpha is below 1. The importer reads the files back to the same triangles, sets and UVs.
pub fn model_files(mesh: &MeshData, textures: &[String], mtl_file: &str, title: &str) -> ModelFiles {
    let names = material_names(mesh);
    let title = statement_name(title, "model");
    let mut obj = String::with_capacity(mesh.positions.len() * 96 + mesh.tri_count() as usize * 40);
    let _ = writeln!(obj, "# Wrapped Texture Editor: {title}");
    let _ = writeln!(obj, "mtllib {mtl_file}");
    for p in &mesh.positions {
        let _ = writeln!(obj, "v {} {} {}", p.x, p.y, p.z);
    }
    for uv in &mesh.uvs {
        let _ = writeln!(obj, "vt {} {}", uv.x, 1.0 - uv.y);
    }
    for n in &mesh.normals {
        let _ = writeln!(obj, "vn {} {} {}", n.x, n.y, n.z);
    }
    let mut order: Vec<u32> = (0..mesh.tri_count()).collect();
    order.sort_by_key(|&t| (mesh.tri_object_of(t), mesh.tri_material[t as usize]));
    let (mut object, mut material) = (None, None);
    for t in order {
        let o = mesh.tri_object_of(t);
        if object != Some(o) {
            object = Some(o);
            material = None;
            let name = mesh.objects.get(o as usize).map_or("", |info| info.name.as_str());
            let _ = writeln!(obj, "o {}", statement_name(name, "object"));
        }
        let m = mesh.tri_material[t as usize];
        if material != Some(m) {
            material = Some(m);
            let _ = writeln!(obj, "usemtl {}", names.get(m as usize).map_or("material", String::as_str));
        }
        let [a, b, c] = mesh.tri(t).map(|v| v + 1);
        if mesh.tri_flags[t as usize].contains(TriFlags::NO_UV) {
            let _ = writeln!(obj, "f {a}//{a} {b}//{b} {c}//{c}");
        } else {
            let _ = writeln!(obj, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    }
    let mut mtl = String::new();
    let _ = writeln!(mtl, "# Wrapped Texture Editor: {title}");
    for (m, material) in mesh.materials.iter().enumerate() {
        if mesh.material_ranges.get(m).is_none_or(|r| r.is_empty()) {
            continue;
        }
        let _ = writeln!(mtl, "\nnewmtl {}", names[m]);
        let [r, g, b, a] = material.base_color;
        let texture = material.texture_set.and_then(|s| textures.get(s.index()));
        match texture {
            Some(file) => {
                let _ = writeln!(mtl, "Kd 1 1 1");
                let _ = writeln!(mtl, "map_Kd {file}");
            }
            None => {
                let _ = writeln!(mtl, "Kd {r} {g} {b}");
            }
        }
        if a < 1.0 {
            let _ = writeln!(mtl, "d {a}");
        }
    }
    ModelFiles { obj, mtl }
}
