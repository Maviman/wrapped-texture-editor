# Unmirror — plan (2026-12-03, branch `stickers`)

User (after hand test 27): "i want there to be a solver for maps that have it so for situations where a model's texture
is just mirrored like this can be solveable for just placing one". Answer given: on the model as it is, impossible
(both halves read the same texels); possible by changing the model. User: "Yes, build it" (an Unmirror option that
changes the model and exports the changed model too). Built by the main session directly (no workflow).

## 1. What it does

- Import option `ImportOptions::unmirror` (default off). With it, every texture set whose triangles share texture area
  between separate parts (mirrored halves, repeated parts) is split: one part keeps the set, every other part that
  overlaps it goes to a copy set `<set>_copy<k>` whose base texture starts as a copy of the set's texture. UVs are not
  changed (lossless, full resolution); the copy sets have their own materials `<material>_copy<k>`.
- Afterwards painting, stamps and text on one part never show on its mirror or repeat (they paint a different set).
- The project stores the flag (`import.unmirror` in the manifest) and re-applies it on load (deterministic); a project
  with it needs reader 4.
- Export: new option "Model" writes `<base>.obj` + `<base>.mtl` (static mesh as the app shows it, one material per
  material slot, `map_Kd` = the flattened texture file of its set), so the changed model can be used elsewhere.

## 2. Algorithm (`wte_core::unmirror`, on the normalized plain mesh)

Per texture set (UV-mapped triangles only):
1. **Parts**: union-find over triangles joined by an edge with the same two positions and the same two UVs (bit
   patterns) **and** the same UV winding sign. A mirrored island (left and right half meet at the seam with equal UVs)
   splits into its two halves; separate islands are separate parts.
2. **Raster**: `uv_share`'s raster and resolution rule (1,024 to 4,096 per side, work bounded). A part holding a
   triangle whose UV box spans more than `UV_SHARE_TILED_MAX` textures (tiling) is left out (stays in the set).
3. **Order**: parts of the set's majority winding first, then larger UV area first, then lower first triangle.
4. **Colouring** (greedy): a per-texel bit mask of the colours placed so far; a part is blocked from colour `c` when it
   covers at least `MIN_SHARED` (1e-4 of the texture area, at least 16 raster texels) texels of colour `c`; it takes the
   lowest free colour. Colour 0 = the set itself, colour `k` = copy `k`.
5. A set that would need more than `UNMIRROR_MAX_SETS` (8) colours is left unchanged (tiling, many repeats) and
   reported.

Apply: rebuild a `RawMesh` from the plain `MeshData` (positions, normals, UVs, NO_UV as `None`), the copies as new
materials (appended, so original sets keep their ids; copy sets come after), new texture entries cloned from the
set's texture, then `normalize_with_objects` again; objects are put back in their first-pass order (by name).
Report and warnings of the first pass are kept. Import, the import dialog and project load all go through
`import_core` -> `unmirror::apply`, so the mesh and `uv_hash` are identical on every path.

## 3. App

- Import dialog: when a set reports overlapping UVs (or the option is on), a section explains it
  and offers the checkbox "Unmirror: give mirrored and repeated parts their own texture" (reload, like the generated
  layout's checkbox). After the reload a line says what was split (`ImportedModel::unmirror`).
- Export dialog: checkbox "Model (.obj + .mtl)" (on by default for an unmirrored document); a note when the
  flattened textures it points at are not written.

## 4. Tests

Core: parts of a mirrored sample split in two, repeated parts in N, a clean model unchanged (no copy), tiling left
alone, determinism (import twice, bundle re-import with decode off), project round trip (sets, layers, uv_hash, no
warning), required reader 4, OBJ/MTL export re-imports to the same sets and textures. App (scenario `unmirror`):
dialog reload, a stroke on one half paints one set only, the export writes and re-imports the model, save and reopen.
Hand test 31 with `target\wraplockin` models (`t31_*`).

## 5. Not in v1

Unmirroring an open document (re-import the model instead); keeping rigs/animation or other material maps in the
exported model (static OBJ); glTF output.
