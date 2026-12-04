// Tests of `unmirror` (UNMIRROR_PLAN 4).

use glam::{Vec2, Vec3};

use super::*;
use crate::doc_build::TextureChoice;
use crate::document::Document;
use crate::export::{ExportOptions, ExportPackage, PlannedKind};
use crate::image_io::{FlatFormat, PngLevel, decode_image, encode_png};
use crate::import::{ImportOptions, ImportedModel, ModelFormat, SourceBundle, SourceFile, import_from_bundle, normalize_ref};
use crate::pixel::PixelBuf;
use crate::progress::NoProgress;
use crate::samples;
use crate::texel_map::TexelMap;
use crate::testutil::{imported_from_raw, imported_from_raw_objects, temp_dir};

fn checker() -> PixelBuf {
    samples::checker_texture(64, 64, 8)
}

/// The plain import of `raw` (texture 0 = a checker) and the unmirrored mesh, textures and report.
fn unmirrored(raw: RawMesh) -> (ImportedModel, MeshData, Vec<ImportedTexture>, UnmirrorReport) {
    let plain = imported_from_raw(raw, vec![Some(checker())]);
    let mut textures = plain.textures.clone();
    let (mesh, report) = apply(plain.mesh.clone(), &mut textures, "dummy", false);
    (plain, mesh, textures, report)
}

fn overlapped(mesh: &MeshData, set: u32) -> u64 {
    TexelMap::build(mesh, TextureSetId(set), 256, 256, 0).stats.overlapped_texels
}

fn centroid(mesh: &MeshData, t: TriId) -> Vec3 {
    let [a, b, c] = mesh.tri_positions(t);
    (a + b + c) / 3.0
}

fn tris_of(mesh: &MeshData, set: u32) -> Vec<TriId> {
    (0..mesh.tri_count()).filter(|&t| mesh.tri_set(t) == Some(TextureSetId(set))).collect()
}

/// Positions and UVs of a triangle (bit patterns).
fn key(mesh: &MeshData, t: TriId) -> [u32; 15] {
    let (p, uv) = (mesh.tri_positions(t), mesh.tri_uvs(t));
    let mut k = [0u32; 15];
    for i in 0..3 {
        k[i * 5] = p[i].x.to_bits();
        k[i * 5 + 1] = p[i].y.to_bits();
        k[i * 5 + 2] = p[i].z.to_bits();
        k[i * 5 + 3] = uv[i].x.to_bits();
        k[i * 5 + 4] = uv[i].y.to_bits();
    }
    k
}

fn sorted_keys(mesh: &MeshData) -> Vec<[u32; 15]> {
    let mut keys: Vec<[u32; 15]> = (0..mesh.tri_count()).map(|t| key(mesh, t)).collect();
    keys.sort_unstable();
    keys
}

/// The quad `x` x `y` at z = 0 facing +Z with the UV rectangle `u` x `v` (u along x, v down along y).
fn quad(out: &mut Vec<RawTriangle>, x: [f32; 2], y: [f32; 2], u: [f32; 2], v: [f32; 2]) {
    let p = [Vec3::new(x[0], y[0], 0.0), Vec3::new(x[1], y[0], 0.0), Vec3::new(x[1], y[1], 0.0), Vec3::new(x[0], y[1], 0.0)];
    let t = [Vec2::new(u[0], v[1]), Vec2::new(u[1], v[1]), Vec2::new(u[1], v[0]), Vec2::new(u[0], v[0])];
    for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
        out.push(RawTriangle { positions: [p[a], p[b], p[c]], normals: None, uvs: Some([t[a], t[b], t[c]]), material: 0 });
    }
}

fn textured(triangles: Vec<RawTriangle>) -> RawMesh {
    RawMesh {
        triangles,
        materials: vec![RawMaterial { name: "Skin".to_owned(), base_color: [0.8, 0.8, 0.8, 1.0], double_sided: false, texture: Some(0) }],
    }
}

#[test]
fn a_mirrored_ball_gets_one_set_per_half() {
    let (plain, mesh, textures, report) = unmirrored(samples::mirrored_ball(32, 16, 1.0));
    assert_eq!(plain.mesh.sets.len(), 1);
    assert!(overlapped(&plain.mesh, 0) > 0, "the halves share texels before");
    assert_eq!(mesh.sets.len(), 2);
    assert_eq!((mesh.sets[0].name.as_str(), mesh.sets[1].name.as_str()), ("Ball", "Ball_copy1"));
    assert_eq!(report, UnmirrorReport { split: vec![SplitSet { name: "Ball".into(), copies: vec!["Ball_copy1".into()] }], too_many: vec![] });
    assert_eq!(report.sets_added(), 1);
    // The copy's texture starts as the set's texture.
    assert_eq!(textures.len(), 2);
    assert_eq!(textures[mesh.sets[1].texture.unwrap() as usize].image, Some(checker()));
    assert_eq!(textures[1].reference, textures[0].reference);
    for set in 0..2 {
        assert_eq!(overlapped(&mesh, set), 0, "set {set} reuses no texel");
        let tris = tris_of(&mesh, set);
        assert_eq!(tris.len() as u32 * 2, plain.mesh.tri_count(), "half the ball each");
        // One half each: x <= 0 (columns 0..seg/2) or x >= 0.
        let sides: Vec<bool> = tris.iter().map(|&t| centroid(&mesh, t).x < 0.0).collect();
        assert!(sides.iter().all(|&s| s == sides[0]), "set {set} is one half");
        assert!(tris.iter().all(|&t| !mesh.tri_flags[t as usize].contains(TriFlags::UV_MIRRORED)));
    }
    assert_eq!(mesh.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Ball", "Ball_copy1"]);
    // UVs and positions are those of the plain mesh (same triangles, other sets).
    assert_eq!(sorted_keys(&mesh), sorted_keys(&plain.mesh));
    assert_ne!(mesh.uv_hash, plain.mesh.uv_hash);
}

#[test]
fn repeated_parts_get_one_set_each() {
    let (plain, mesh, _, report) = unmirrored(samples::repeated_cubes(3));
    assert!(overlapped(&plain.mesh, 0) > 0);
    assert_eq!(mesh.sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Cubes", "Cubes_copy1", "Cubes_copy2"]);
    assert_eq!(report.sets_added(), 2);
    for set in 0..3u32 {
        assert_eq!(overlapped(&mesh, set), 0);
        // One cube per set, in file order (cube k at x = 2k).
        for t in tris_of(&mesh, set) {
            assert!((centroid(&mesh, t).x - 2.0 * set as f32).abs() < 0.6, "set {set}");
        }
    }
}

#[test]
fn a_model_without_shared_texels_is_unchanged() {
    for raw in [samples::seam_cube(1.0), samples::uv_sphere(24, 12, 1.0), samples::two_material_model()] {
        let n = raw.materials.iter().filter_map(|m| m.texture).max().map_or(1, |t| t as usize + 1);
        let plain = imported_from_raw(raw, vec![Some(checker()); n]);
        let mut textures = plain.textures.clone();
        let (mesh, report) = apply(plain.mesh.clone(), &mut textures, "dummy", false);
        assert_eq!(report, UnmirrorReport::default());
        assert_eq!(textures.len(), plain.textures.len());
        assert_eq!((mesh.uv_hash, &mesh.indices, &mesh.positions), (plain.mesh.uv_hash, &plain.mesh.indices, &plain.mesh.positions));
    }
}

#[test]
fn mirrored_parts_side_by_side_in_the_texture_are_unchanged() {
    // A mirrored pair whose halves lie side by side in the texture (no shared texel): nothing to split.
    let mut tris = Vec::new();
    quad(&mut tris, [-1.0, 0.0], [0.0, 1.0], [0.0, 0.5], [0.0, 1.0]);
    quad(&mut tris, [0.0, 1.0], [0.0, 1.0], [1.0, 0.5], [0.0, 1.0]);
    let (plain, mesh, _, report) = unmirrored(textured(tris));
    assert!(plain.mesh.tri_flags.iter().any(|f| f.contains(TriFlags::UV_MIRRORED)));
    assert_eq!((report, mesh.sets.len(), mesh.uv_hash), (UnmirrorReport::default(), 1, plain.mesh.uv_hash));
}

#[test]
fn an_untextured_mirrored_pair_gets_a_copy_material() {
    let (_, mesh, textures, report) = unmirrored(samples::mirrored_quads());
    assert_eq!(textures.len(), 1, "no texture to copy");
    assert_eq!(mesh.sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Mirrored", "Mirrored_copy1"]);
    assert_eq!(mesh.sets[1].texture, None);
    assert_eq!(report.sets_added(), 1);
    assert_eq!(mesh.materials[1].base_color, mesh.materials[0].base_color);
}

#[test]
fn too_many_repeats_are_left_alone() {
    let (plain, mesh, textures, report) = unmirrored(samples::repeated_cubes(UNMIRROR_MAX_SETS as u32 + 1));
    assert_eq!(report, UnmirrorReport { split: vec![], too_many: vec!["Cubes".into()] });
    assert_eq!((mesh.sets.len(), mesh.uv_hash, textures.len()), (1, plain.mesh.uv_hash, 1));
    // Eight repeats still fit.
    let (_, mesh, _, report) = unmirrored(samples::repeated_cubes(UNMIRROR_MAX_SETS as u32));
    assert_eq!((mesh.sets.len(), report.sets_added()), (UNMIRROR_MAX_SETS, UNMIRROR_MAX_SETS - 1));
}

#[test]
fn a_tiled_part_and_small_overlaps_stay() {
    let mut tris = Vec::new();
    // A floor tiled 10 x 10 times over the texture: left in the set, blocks nothing.
    quad(&mut tris, [0.0, 10.0], [0.0, 10.0], [0.0, 10.0], [0.0, 10.0]);
    // Two separate quads sharing a sliver (5e-5 of the texture): below `UNMIRROR_MIN_SHARED`.
    quad(&mut tris, [20.0, 21.0], [0.0, 1.0], [0.1, 0.5], [0.1, 0.2]);
    quad(&mut tris, [22.0, 23.0], [0.0, 1.0], [0.4995, 0.9], [0.1, 0.2]);
    let (plain, mesh, _, report) = unmirrored(textured(tris.clone()));
    assert_eq!((report, mesh.uv_hash), (UnmirrorReport::default(), plain.mesh.uv_hash));
    // A real overlap of the two quads is split; the floor stays in the set.
    quad(&mut tris, [24.0, 25.0], [0.0, 1.0], [0.1, 0.5], [0.1, 0.2]);
    let (_, mesh, _, report) = unmirrored(textured(tris));
    assert_eq!(report.sets_added(), 1);
    let floor = (0..mesh.tri_count()).find(|&t| centroid(&mesh, t).x < 10.0).unwrap();
    assert_eq!(mesh.tri_set(floor), Some(TextureSetId(0)));
}

#[test]
fn objects_keep_their_order_and_names() {
    // The ball's halves as two objects, named either way round: the objects keep the plain import's order.
    let raw = samples::mirrored_ball(16, 8, 1.0);
    let tri_object: Vec<u32> =
        raw.triangles.iter().map(|t| u32::from((t.positions[0] + t.positions[1] + t.positions[2]).x > 0.0)).collect();
    for names in [["Left", "Right"], ["Right", "Left"]] {
        let objects = RawObjects { tri_object: tri_object.clone(), names: names.map(String::from).to_vec() };
        let plain = imported_from_raw_objects(raw.clone(), &objects, vec![Some(checker())]);
        let mut textures = plain.textures.clone();
        let (mesh, _) = apply(plain.mesh.clone(), &mut textures, "dummy", false);
        assert_eq!(mesh.sets.len(), 2);
        assert_eq!(mesh.objects, plain.mesh.objects);
        for t in 0..mesh.tri_count() {
            let right = centroid(&mesh, t).x > 0.0;
            assert_eq!(mesh.objects[mesh.tri_object_of(t) as usize].name == names[1], right);
        }
    }
}

fn file(name: &str, bytes: Vec<u8>) -> SourceFile {
    SourceFile { key: normalize_ref(name), original_name: name.to_owned(), bytes: bytes.into() }
}

/// `raw` as an OBJ + MTL + PNG texture (`skin.png`, a checker) in a bundle.
fn obj_bundle(raw: &RawMesh) -> SourceBundle {
    let (obj, mtl) = samples::to_obj(raw, "ball.mtl", &["skin.png".to_owned()]);
    let tex = checker();
    let png = encode_png(tex.width, tex.height, &tex.data, PngLevel::Fast).unwrap();
    SourceBundle {
        format: ModelFormat::Obj,
        main: file("ball.obj", obj.into_bytes()),
        sidecars: vec![file("ball.mtl", mtl.into_bytes()), file("skin.png", png)],
        extras: Vec::new(),
        original_path: None,
    }
}

fn unmirror_on() -> ImportOptions {
    ImportOptions { unmirror: true, ..ImportOptions::default() }
}

#[test]
fn every_import_path_unmirrors_the_same_way() {
    let bundle = obj_bundle(&samples::mirrored_ball(32, 16, 1.0));
    let plain = import_from_bundle(&bundle, &ImportOptions::default(), true, &NoProgress).unwrap();
    assert_eq!((plain.mesh.sets.len(), &plain.unmirror), (1, &None));
    let decoded = import_from_bundle(&bundle, &unmirror_on(), true, &NoProgress).unwrap();
    let lean = import_from_bundle(&bundle, &unmirror_on(), false, &NoProgress).unwrap();
    let again = import_from_bundle(&bundle, &unmirror_on(), true, &NoProgress).unwrap();
    assert_eq!(decoded.mesh.sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["skin", "skin_copy1"]);
    assert_eq!(decoded.unmirror.as_ref().map(UnmirrorReport::sets_added), Some(1));
    assert!(decoded.options.unmirror);
    for other in [&lean, &again] {
        assert_eq!(other.mesh.uv_hash, decoded.mesh.uv_hash);
        assert_eq!(other.mesh.indices, decoded.mesh.indices);
        assert_eq!(other.mesh.sets, decoded.mesh.sets);
        assert_eq!(other.unmirror, decoded.unmirror);
    }
    assert_eq!(decoded.textures[1].image.as_ref(), decoded.textures[0].image.as_ref());
    assert!(decoded.textures[0].image.is_some() && lean.textures[1].image.is_none());
    // The warnings are those of the plain import (nothing new to report).
    assert_eq!(decoded.warnings, plain.warnings);
}

fn save_options() -> crate::project::SaveOptions {
    crate::project::SaveOptions { png: PngLevel::Fast, write_flattened: true, keep_backup: false, now_unix: 7, app_version: "test".to_owned() }
}

#[test]
fn an_unmirrored_project_saves_and_opens_the_same() {
    let bundle = obj_bundle(&samples::mirrored_ball(32, 16, 1.0));
    let model = import_from_bundle(&bundle, &unmirror_on(), true, &NoProgress).unwrap();
    let doc = Document::from_import(model, vec![TextureChoice::Detected; 2], &NoProgress).unwrap();
    assert!(doc.import_options.unmirror);
    let path = temp_dir("unmirror_project").join("ball.wtep");
    crate::project::save(&doc.snapshot(), &path, &save_options(), &NoProgress).unwrap();
    let manifest = crate::project::read_manifest(&path).unwrap();
    assert!(manifest.import.unmirror);
    assert_eq!(manifest.min_reader_version, 4, "an older build would lose the copy set");
    let report = crate::project::load(&path, &NoProgress).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let loaded = report.document;
    assert!(loaded.import_options.unmirror);
    assert_eq!((loaded.mesh.uv_hash, loaded.mesh.sets.len()), (doc.mesh.uv_hash, 2));
    // Without the option the key is not written and the reader stays as before.
    let plain = import_from_bundle(&bundle, &ImportOptions::default(), true, &NoProgress).unwrap();
    let doc = Document::from_import(plain, vec![TextureChoice::Detected], &NoProgress).unwrap();
    let path = temp_dir("unmirror_project_off").join("ball.wtep");
    crate::project::save(&doc.snapshot(), &path, &save_options(), &NoProgress).unwrap();
    let manifest = crate::project::read_manifest(&path).unwrap();
    assert!(!manifest.import.unmirror);
    assert_eq!(manifest.min_reader_version, 1);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let text = std::io::read_to_string(zip.by_name("manifest.json").unwrap()).unwrap();
    assert!(!text.contains("unmirror"));
}

#[test]
fn the_exported_model_imports_back_with_its_textures() {
    let bundle = obj_bundle(&samples::mirrored_ball(32, 16, 1.0));
    let model = import_from_bundle(&bundle, &unmirror_on(), true, &NoProgress).unwrap();
    let doc = Document::from_import(model, vec![TextureChoice::Detected; 2], &NoProgress).unwrap();
    let dir = temp_dir("unmirror_export");
    let opts = ExportOptions {
        dir: dir.clone(),
        base_name: "ball".to_owned(),
        sets: None,
        flat: Some(FlatFormat::Png(PngLevel::Fast)),
        per_layer_png: false,
        ora: false,
        psd: false,
        include_hidden: false,
        dilate_px: 0,
        layers: None,
        package: ExportPackage::Files,
        model: true,
    };
    let snapshot = doc.snapshot();
    let contents = crate::export::plan_contents(&snapshot, &opts);
    let names: Vec<(&str, PlannedKind)> = contents.iter().map(|f| (f.name.as_str(), f.kind)).collect();
    assert_eq!(
        names,
        [
            ("ball_skin.png", PlannedKind::Flat),
            ("ball_skin_copy1.png", PlannedKind::Flat),
            ("ball.obj", PlannedKind::Model),
            ("ball.mtl", PlannedKind::ModelMaterials)
        ]
    );
    let report = crate::export::run(&snapshot, &opts, &NoProgress).unwrap();
    assert_eq!(report.files.len(), 4);
    let mtl = std::fs::read_to_string(dir.join("ball.mtl")).unwrap();
    assert!(mtl.contains("newmtl Ball\n") && mtl.contains("map_Kd ball_skin.png\n"), "{mtl}");
    assert!(mtl.contains("newmtl Ball_copy1\n") && mtl.contains("map_Kd ball_skin_copy1.png\n"), "{mtl}");
    // Read back with the importer: the same triangles in two sets, each set's texture the exported one.
    let back = crate::import::import_from_path(&dir.join("ball.obj"), &ImportOptions::default(), &NoProgress).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!((back.mesh.tri_count(), back.mesh.sets.len()), (doc.mesh.tri_count(), 2));
    assert_eq!(sorted_keys(&back.mesh), sorted_keys(&doc.mesh), "positions and UVs read back bit for bit");
    for (set, planned) in contents.iter().take(2).enumerate() {
        let file = std::fs::read(dir.join(&planned.name)).unwrap();
        let exported = decode_image(&file, None, 8192).unwrap().pixels;
        let texture = back.mesh.sets[set].texture.and_then(|t| back.textures[t as usize].image.clone());
        assert_eq!(texture.as_ref(), Some(&exported), "set {set}");
        assert_eq!(overlapped(&back.mesh, set as u32), 0);
    }
}
