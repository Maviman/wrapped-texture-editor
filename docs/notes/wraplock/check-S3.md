# Check note: package S3 (STEADY_WRAP_PLAN 5 S3: islands pressed onto the base, full smoothing)

Checker of eb5bbdd (builder's note `build-S3.md`, status done), branch `stickers`, worktree `_stk`. Binding inputs: the
plan's S3 section, `e0.md` section 5 (frozen limits) and the main session's decisions of 2026-11-30 / 2026-12-01 (full
smoothing; the anchor off the island; the owner-test exemption; the S3 ring / layout limits; the hole case; the
same-mesh dome alone, relaxed the same way). Builds and tests used `CARGO_TARGET_DIR` on C: (`<scratchpad>\cargo-target\s1`,
the builder's cache; disk G: is loaded by the user's own jobs); the release exe was copied to
`target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s3check.exe`. Raw outputs:
`target\wraplock\check-s3\`.

## Verdict: **pass after fixes**

S3 matches the plan's S3 section item by item, as amended by the main session's decisions, and every limit of the
decisions file and of the plan's S3 table holds with the builder's numbers (re-measured below). The legacy path is
untouched: the layouts of four legacy dome builds are bit-equal before S3 (ef2d378) and after it, and both identity
sweeps equal the builder's 305 / 305. One behaviour fault is fixed with a test (finding 1: a case C build that pressed
nothing always fell back to the legacy layout, even where case D applies). Two decisions had no test that went red when
they were broken (the anchor off the island; the patch refresh after the pressing): both have one now, and the legacy
layouts are frozen by a test. No blocker or major remains. For the main session: the ABeautifulGame pawn placement
with Steady wrap on sits at the 1.0 s line (finding 4), and the builder's open issues 1 and 2 (the base fit refuses a
tall part or a thin text line) stand.

## Plan S3 item by item

| Plan item / decision | Where | Result |
|---|---|---|
| 3.5 item 4: an accepted welded island (one rim loop, disc, inside the capsule, area <= 0.2 of the footprint, flagged) | `wrap_base.rs::features`, `island_ok` (S2) | ok; S3 keeps the refused components (`refused_comps`) so a refused component that is a projected part is not counted |
| 3.5 item 5: re-embedding through `Patch.pos`, rim kept, harmonic interior, `z = fit(x, y)`, fold test, refused -> B | `wrap_base.rs::press`, `embed`, `Patch::refresh_around` | ok with Deviation 2 (uniform weights instead of mean-value ones: accepted, E0's collapse is the reason). Read line by line: only `pos` (interior vertices), `geo` and `min_edge` / `max_edge` are written after the collect; `tris`, `tv`, the CSR, edge groups, parts, `part_box`, `on_boundary`, `rank` are not. New test `check_s3_a_pressed_patch_keeps_its_invariants` (finding 2). "Refused -> B" now reads "decided again without islands" (finding 1) |
| 3.5 item 6: spine, front, seams, relaxation, owner grid unchanged on the moved positions | `wrap_param.rs` | ok |
| 3.5 item 7: `WrapLayer::pressed` (empty without islands), bake exemption (one branch), stretch NaN, never `flipped` | `wrap_param.rs`, `wrap_bake.rs` | ok. The exemption is needed: without it the projected rod inks 0.11 / 0.07 of its texels and the welded h / r 25 rod 0.949 (mutation M4); build-S3.md open issue 3 ("drops none either way") is wrong, the test was right |
| 3.5 item 8: a separate small part with Jump on, projected after the relaxation, never a jump target, `pressed`; Jump off: bare (D7) | `wrap_base.rs::projected_parts`, `project_part`; `Jumper::blocking`, `Layout::enter` | ok (main session's reading: the part's triangles in the capsule's feature set). A part the seeded patch does not reach: finding 1 |
| 3.5 item 9: the eight direct mesh readers keep the real positions | `wrap_param.rs`, `wrap_bake.rs` | ok: none of them is touched by the diff |
| 3.4 case C: seeded collect, the anchor = the base triangle nearest O*, never a pressed one, with the hole-style offset (decision) | `wrap_param.rs::wrap_param_from`, `base::nearest_anchor(.., skip)` | ok; the offset keeps the key's reach (Deviation 4): checked at its extreme (finding 3). The anchor rule had no red test (finding 2) |
| Full smoothing (decision): steady builds relax to convergence with a relative stop and caps; legacy 12 iterations bit for bit; exact seeds early-out | `wrap_relax.rs::arap_steady`, `relax_component_from(.., converge)` | ok with Deviation 1 (Anderson acceleration): the map, the least-squares fit (Cholesky with a 1e-10 trace ridge), the energy-checked acceptance with restart, the two-step stop and the caps read correctly; pins stay fixed (`dG` is 0 there); dot products in fixed chunks. Legacy: `converge` is `p.steady` (test builds: or the knob), the legacy loop and its knobs are the old text |
| The hole case (decision 2026-12-01): the hole the axis runs through filled for S5 in a steady build with a steady anchor | `wrap_relax.rs` (`fill_axis`, `round_axis`) | ok (Deviation 5: cases C and D). The winding sum per boundary loop is right; legacy (`None`) takes no loop |
| Files: `wrap_relax.rs` "only a read-only accessor" | - | the decisions moved the relaxation and the S5 rule into S3: accepted |
| `panels/tool_options.rs` "Pressed over ..." line | S1's `pressed_text` | ok, shown when `islands > 0`; no app change in S3 |
| Tests of the S3 table and the decisions | `wrap_steady_tests.rs` | all present and green; `steady_hole_under_the_centre` un-ignored |
| Hard rules 0.3 | - | 1: no Project path touched. 2/3: legacy bit for bit (frozen prints equal on ef2d378 and now; sweeps); `git diff ef2d378 -- wrap_tests.rs wrap_stable_tests.rs` empty; WA20 the one red, same value. 4: format 4, no new key. 6: no app change. 7: sizes from the bucketed reach (`r_f`, the capsule; `grow` and the offset are geometry of the key). 8: the capsule and the part walks skip hidden triangles; Preview -> hide -> Final tested (below). 9: f64, serial, ascending ids, `BTreeSet`; serial = parallel tested. 10: no `Cargo.toml` / `Cargo.lock` change; every touched file keeps its line endings (`samples.rs` CRLF). 12: clippy 0 |
| UI-thread cost | `wte_app/src/stamp_bakes.rs` | the parameterization runs in the param-only job; `ensure_wrap_param` on the UI thread only in synchronous mode (asserted by the app tests) |

## The S3 limits, re-measured (my runs, test profile)

The builder's numbers came out the same: rings over the rods, 88 rows, worst +0.0066 over the converged same-mesh dome
alone, no sample off the dome, seams 0, old placements 1.04-1.86 (limits 0.086-0.093) or off the dome; the plain dome's
pole 0.0215-0.0267 (legacy 48 segments 0.307 / 0.325, 0.313 / 0.330); dome layout against the dome alone worst p95 0.0276,
max 0.0809 hw (old path p95 1.744 / 1.680); centre moves 0.0037 hw, angle spread 0.556 degrees; the antenna inked 1.0000
in all four (old 0.596; 0.965 and lost_cut 0.0019); the hole: tip centre 0.0166 / 0.0241 hw, roundness +0.027 / +0.018,
`anchor_shift` 0.0499, offset off 0.118 hw; riveted plate ink 1.016, rows 0.000 degrees; size limit 19 % pressed at 48 of
48, 21 % at 0 of 48; star rods pressed without a fold (704 / 0, 624 / 0); well within +0.003 of the plain dome; text
baseline spread 1.08 degrees (legacy 48.4); sticker 0.0276 against 0.0235; closed spines 0.909 (0.928) and 1.000 (0.977).

ABeautifulGame like for like (`measure_s3_rebuild`, the legacy run's step-10 pawn placement), **release profile**, this
loaded machine, two runs: Jump off legacy 655.7 / 645.7 ms, steady 1,281.4 / 1,244.6 ms (1.95 x / 1.93 x, CG 1,800 ->
2,700, case A, relaxed); Jump on 3,941.7 / 3,919.5 against 4,419.3 / 4,372.6 ms (1.12 x). See finding 4.

## Findings

### 1. Minor, fixed: a case C build that pressed nothing always took the legacy layout

`wrap_param_from` turned every case C build whose pressing pressed nothing into case B (the legacy collect and anchor).
That is the plan's rule for a welded island refused while pressing (the legacy anchor then lies on the base's own welded
part), but not for a separate part the seeded patch does not reach. Fixture: the separate rod lifted off the dome so
that its foot is 1.1 x the jump gap above the dome's top, Jump small gaps on, the centre on the rod's tip. The analysis
accepts the rod as a projected part (case C), the seeded collect from the dome cannot jump to it, nothing is pressed, and
the build fell back to case B: the legacy layout from the rod's tip, the picture wrapped round the thin rod (39 seams)
and the dome bare, while the same stamp with Jump off is case D (the picture on the dome, D7). Measured before the fix:
case B, `steady_anchor` false, `refused` 0, seams 39.

Fix (`wrap_param.rs`, `wrap_base.rs`): a case C build that presses nothing is decided again without islands
(`steady_case_without_islands`, the tail of `steady_case_of`): B as before when the legacy anchor lies on the base's
welded part (the plan's rule), D when it lies on another welded part inside the capsule, and then D's seeded try without
pressing; a projected part the seeded patch does not reach counts as refused (as `Pressing::refused` already said for a
welded island "not whole in the patch"). Test `check_s3_a_rod_near_the_jump_gap`: at 0.9 x the gap case C, one island,
dome coverage 0.988 (Jump off 1.000); at 1.1 x the gap case D, `steady_anchor`, `refused` 1, dome coverage 1.000 (Jump off
1.000). No scenario build is case C, so the sweeps are unchanged (below). ARCHITECTURE 6.5a and the `SteadyCase::C` doc
say so.

### 2. Minor, fixed: two binding rules had no test that went red when broken

Mutation runs (below): allowing the anchor on a pressed triangle (M3, the main session's "anchor off the island") and
leaving `geo` / `min_edge` / `max_edge` stale after the pressing (M12, plan 3.5 item 5) kept all 56 steady tests green.
With uniform weights and the converged relaxation the rings still pass with the anchor on the island, so the ring tests
cannot see the rule. New tests:
- `check_s3_the_anchor_is_off_the_island`: the welded rod (r 0.04 and 0.012) with the centre on the tip: the hole-style
  offset is the rod's radius within 10 % (0.0399 / 0.0120); beside the rod no offset. Also asserted in
  `check_s3_two_islands_under_one_picture` and `check_s3_a_big_island_keeps_the_picture_whole`. M3 now turns 3 red.
- `check_s3_a_pressed_patch_keeps_its_invariants`: a test hook after the collect and the pressing checks every
  triangle's `geo` against its corners (`tri_geo`, bit for bit) and every vertex's `min_edge` / `max_edge`, on the welded
  rod's placements (1,156 vertices moved, 0 stale). M12 now turns it red.
- `check_s3_legacy_layouts_are_frozen` (hard rule 2): the `layout_print` of four legacy builds (the plain dome's pole,
  the welded tip, the separate tip with Jump on, the rod in a hole) pinned; the same four values were computed on
  ef2d378 (a temporary worktree), so S3 left them bit for bit. Before, a legacy build relaxed to convergence (M11)
  turned only `steady_dome_alone_ring_is_round` red, through its old-path check; now this test too.

### 3. Checked: the hole offset without a grown reach (Deviation 4) keeps the picture whole

The largest island D6 lets in (a plateau whose rim encloses 19 % of the bucketed footprint, picture half 0.5) with the
centre on it at 0, 0.25 and 0.5 of its radius: `anchor_shift` 0.299 / 0.224 / 0.149 (= the distance to the rim), and all
302-304 picture points of a 21 x 21 grid inside 0.9 of the half size that are not on the plateau land on the plane at
the identity map within 1.3e-7, none off the surface (`check_s3_a_big_island_keeps_the_picture_whole`). The front's stop
covers the shifted picture as the builder says.

### 4. For the main session / the gate: ABeautifulGame's pawn placement with Steady wrap on is at the 1.0 s line

Build-S3.md open issue 5, measured in release: the legacy step-10 placement over a pawn (a spine that passes itself, case
A, relaxed) takes 1,245-1,281 ms with Steady wrap on against 646-656 ms legacy on this loaded machine (1.93-1.95 x,
inside the decision's 2.5 x cap). The stable gate measured that placement at 512 ms on an idle machine, so with Steady
wrap on it would take about 1.0 s idle. The scenario's own steady placement (the probe lands on the board: an exact seed)
is far inside the line (160-194 ms param). Plan 4.2's line is judged on the scenario; the gate should record both, and
the main session may want the cap tightened for case A (full smoothing applies there by the decision).

### 5. Observation (cosmetic, not fixed): the welded rod's picture spirals a little

Looked at the bakes of the rod with the cells picture centred on the tip (`check_s3_rod_pictures`, 1024 and 4096 texels a
side, crops in `target\wraplock\check-s3\crops\`): no speckle, no hole, no seam on either rod at either size; the colours
are soft at their borders (the picture's middle, a few source pixels, magnified over the rod; D5's "slightly
stretched"). The projected (separate) rod shows the four middle cells as straight vertical bands. On the welded rod the
band borders turn by about 20 degrees round the rod from its foot to its top: the uniform (Tutte) map of a tube whose
quads are split along one diagonal rotates successive rings a little. Legacy at the same placement: torn, a bare hole in
the rod's picture. The spiral is a property of Deviation 2; the main session may judge it.

### 6. Confirmed for the main session (builder's open issues 1 and 2, S2's rules)

A mushroom-shaped rod (cap r 0.1 at height 0.25 under a 0.35 picture) is refused by the base fit's RMS rule (case A)
before the island test is reached; a low one (cap r 0.05 at 0.08) is a refused island (its underside leaves the feature
set), case B, the legacy collect and anchor. Both are correct by the plan's rules; together with the capsule length
(a rod taller than about 2.4 x the half size) and the RMS rule over the whole fit set (a thin text line over a tall rod)
they bound what D6's "small raised part" means in practice.

### 7. Minor, not fixed (pre-existing S2 pattern)

When the seeded try of case C or D finds no anchor (`attempt` returns `None`), the build lays the legacy layout but keeps
reporting case C / D (`steady_case`, the log line). Diagnostics only.

## Attempts to break it (the plan's checker list)

| Attempt | Test | Result |
|---|---|---|
| Two antennas under one picture | `check_s3_two_islands_under_one_picture` (two welded plateaus on a plane; centre between them and on one) | both pressed (case C, `islands` 2), 112 pressed triangles all one way; the plane laid as the plane within 4e-7 (legacy 0.62 / 0.34); serial = parallel; on a plateau `anchor_shift` 0.0503 = its rim |
| An antenna on the picture's border (half outside the capsule) | `check_s3_refused_islands_keep_the_legacy_layout` | refused (1), case B, the legacy collect and anchor bit for bit, no `pressed` flag |
| An antenna at a UV seam | the dome fixtures | the lathe's `u` seam runs through every rod: all rod texels under the picture inked (1.0000) |
| An antenna whose rim lies on a mesh boundary | same test (a plateau cut by the plate's edge) | refused, case B, legacy |
| A non-manifold fin | same test (8 quads standing on shared plate edges) | refused, case B, legacy |
| A mushroom (undercut) | same test (low mushroom; a tall one is case A, finding 6) | refused (2 components), case B, legacy |
| 100 rivets under one picture (time) | `check_s3_a_hundred_rivets` | 100 pressed, the plate laid as the plane within 1.9e-6, steady 241-257 ms against legacy 371-385 ms (0.63-0.69 x: the pressed plate is an exact seed) |
| The island on a reach-bucket change while scaling | `check_s3_islands_change_only_with_the_reach_bucket` (121 sizes, half 0.2-0.6, 7 buckets) | the island's acceptance and the case change only between buckets, never inside one |
| Hiding the antenna object between a Preview and its Final | `check_s3_hiding_the_rod_between_a_preview_and_its_final` (document with dome and rod objects, Jump on) | the Final has no island and bakes as a fresh document with the rod hidden; shown again, the rod is an island again |
| Jump on with the antenna 0.9 x and 1.1 x the jump gap away | `check_s3_a_rod_near_the_jump_gap` | finding 1 (fixed) |
| Baked pictures of the welded tip at 1024 and 4096 | `check_s3_rod_pictures` (ignored; pictures) | finding 5 |
| A layer without islands is the same as the flag off (case B) and `pressed` is empty | `steady_equals_legacy_without_a_feature`, `steady_never_sees_a_hidden_island`, `check_s3_refused_islands_keep_the_legacy_layout` | bit-equal to the legacy collect and anchor relaxed the same way, `pressed` empty |

## Mutations (each applied alone, the steady tests run, the source restored)

| # | Mutation | Red |
|---|---|---|
| M1 | steady builds not relaxed to convergence | 16 (the dome ring, the layout, the hole, the rings, ...) |
| M2 | the embedding writes no position | 11 |
| M3 | the anchor may be a pressed triangle | 0 -> 3 after finding 2 |
| M4 | no owner-test exemption for pressed triangles | 1 (`steady_the_antenna_shows_the_middle_of_the_picture`: ink 0.11 / 0.07 / 0.949) |
| M5 | no hole fill round the axis | 1 (`steady_hole_under_the_centre`) |
| M6 | the base fit's Tukey rounds start from the least-squares fit (S2) | 3 (size limit, ledge / wall / cone, the independent fit) |
| M7 | projected parts not blocked as jump targets nor entered | 3 |
| M8 | projected parts' triangles not stored | 1 |
| M9 | the hole offset's sign flipped | 9 |
| M10 | a one-step stop in the converged relaxation | 2 |
| M11 | legacy builds relaxed to convergence | 1 (+ WA20, red anyway) -> + `check_s3_legacy_layouts_are_frozen` |
| M12 | no `refresh_around` after the pressing | 0 -> 1 after finding 2 |
| M13 | the Anderson step taken without the energy check | 6 |

## Results

- **Workspace tests** (`cargo-gnu test --workspace --no-fail-fast`, final code): **2,037 passed / 1 failed (WA20) / 96
  ignored**: wte_app 788 / 0 / 28, wte_core lib 1,190 / 1 / 68, brush_tips 15, end_to_end 9, objects 8,
  project_roundtrip 27. WA20 fails with the same value (`cells 0.689751281166193..1.9861376786437033`). Against the
  builder's 2,027 / 1 / 95: 10 new passing tests (`check_s3_*`) and 1 new ignored (`check_s3_rod_pictures`). The
  builder's final code gave 2,027 / 1 / 95 on my first run too. The brief's link test passed in both runs.
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK; SHA-256 `23ef0a12c0875d434b3a50fb248d121097eb8a357b4d891a484dc1a3d3b85b52`.
- **Identity sweeps** (`tools/wraplock/jobs_identity.txt`, the release exe, off-screen): legacy run
  (`WTE_WRAP_LAYOUT=centre`) 25 / 25 ok, **305 / 305 files the same as the builder's S3 legacy run**
  (`compare_legacy_vs_s3.txt`); steady run 25 / 25 ok, **305 / 305 the same as the builder's S3 steady run**
  (`compare_steady_vs_s3.txt`). So the legacy path equals S2's (the builder's 305 / 305) and finding 1 changes no
  scenario. Looked at `identity_steady/stamp_wrap/shot.png` (the logo round and clean on the sphere, "Steady wrap"
  ticked) and `identity_steady/wrap_surface/shot_text.png` ("WRAP AROUND" arched and smooth): they show what they claim.
- **Audits**: `git diff ef2d378 -- wrap_tests.rs wrap_stable_tests.rs` empty; no `Cargo.toml` / `Cargo.lock` / app
  change in S3 or this check; line endings unchanged (`git ls-files --eol`); this note LF.

## Unresolved (none blocking)

- Finding 4 (ABeautifulGame's pawn placement with Steady wrap on at about 1.0 s idle): the gate's timing table and the
  main session.
- Findings 5 and 6 and the builder's open issues 1 and 2: the main session.
- The 17-model steady sweep is S6's and the gate's.
