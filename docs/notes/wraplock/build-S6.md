# Build note: package S6 (STEADY_WRAP_PLAN 5 S6: scenario, sweeps, documents)

Branch `stickers` (worktree `_stk`), on 30b9acb (the fixer of S4). Binding inputs: the plan's S6 section, section 1
and 0.3, `steady_common.txt`, the S3 decisions file, DESIGN.md section 8 (S4b adopted, S5 not built, limits from
build-S4b.md's final table), the fixer of S4 (check-S4.md "Fixer"). Builds used `CARGO_TARGET_DIR` on C:
(`<scratchpad>\cargo-target\s1`). Raw outputs: `target\wraplock\s6\` (scenario runs `run*`, `rep1..rep3`; sweeps
`identity_legacy`, `identity_steady`, `sweep17_legacy`, `sweep17_steady`; comparisons `compare_*.txt`; contact sheets
`target\wraplock\sheets\`; the steady reference `target\wraplock\steady\`).

## Status

**Partial.** (a) the scenario, (b) the identity sweep procedure and (d) the documents are done and pass: the
scenario `wrap_steady` is ok in three identical runs, every assert of plan S6 (a) holds (with the readings below); the
legacy identity run is the E0 baseline but for the 14 wrapped-drag and toast files every package listed, and both
identity runs equal the fixer of S4's 305 / 305; tests, clippy and the release build as in "Results". **(c) the
17-model sweep does not meet "no metric worse beyond noise" with Steady wrap on** (no model reports an island, so the
plan's exception does not apply): exit codes are the E0 baseline's (the same three reds), the legacy run equals the
baseline in every metric and hash (34 / 34), but the steady run is worse than the baseline in some rule metrics on
seven models (high_poly_sphere seams 0 -> 54, torus_knot seams 48 -> 70 and dup / scatter 0 -> 0.7 / 1.1 %, noisy400
lost_cut 2.5 -> 20.9 % (another assert red now), klein_bottle dup 0 -> 0.41 %, Lantern shown 0.73 -> 0.69,
DamagedHelmet seams +7 %, ABeautifulGame Jump on lost_cut 0.12 -> 0.62 %) and better in others (ABeautifulGame Jump
off ink 0.06 -> 1.00 and seams 353 -> 0, noisy400 dup 5.1 -> 1.3 %, Avocado and Lantern dup / scatter). Most of it is
the placement: the steady stamp is placed through the footprint probe, so it lies elsewhere (another normal, sometimes
another origin); rebuilt on the steady run's own placements with the flag off and on
(`measure_s6_sweep17_like_for_like`, new, ignored) the layout itself changes less, but still worsens Lantern (covered
0.97 -> 0.87, lost_cut 15.8 -> 18.4 %, shown 0.73 -> 0.70), torus_knot (seams 57 -> 61, +7 %), DamagedHelmet Jump on
(seams 69 -> 72, lost_cut 2.2 -> 2.7 %) and high_poly_sphere (seams 4 -> 6, flipped 0 -> 2); that is the converged
relaxation and the levelling of S3 / S4 / S4b (decided by the user and the main session), which this package does not
change. Section (c) has the table; the main session decides.

## What was built

| File | What |
|---|---|
| `wte_app/src/selftest/scenarios/wrap_steady.rs` (new, LF) | the scenario `wrap_steady` (plan S6 (a)) |
| `wte_app/src/selftest/scenarios.rs` | `mod wrap_steady`, `NAMES` + dispatch + the long timeouts (300 s a step); the count test 75 -> 76 and the "every shot says what it shows" rule extended to `wrap_steady`; the two test literals of `Scratch` -> `Scratch::new` |
| `wte_app/src/selftest/mod.rs` | `Step::Watch(Option<fn(&AppState, &mut Scratch)>)` (called once per frame before the frame's step work, until `Watch(None)`); `Scratch::data` (JSON, written into `OUT.json` as `"data"` only when not empty), `Scratch::frames: Vec<DragFrame { ray, placement }>`, `Scratch::new`; `report_json` takes the data; its test checks `"data"` |
| `wte_app/src/state.rs` | `ToolProbe::body_drag_ray` (the cursor ray of the Transform tool's last body-drag move in a 3D view), `ToolProbe::pressed_line` (the selected stamp's "Pressed over ..." line as last drawn), `PanelHit::StampSteadyWrap` |
| `wte_app/src/tools/transform.rs` | `TransformTool::drag` writes `body_drag_ray` (4 lines; `dragged`, `moved_to` and the Project branch untouched) |
| `wte_app/src/panels/tool_options.rs` | `steady_checkbox` (the checkbox and its rect; `steady_control` calls it, unchanged for the tools); `placement_fields` takes a `PlacementProbe { wrap_controls, steady_rect, pressed_line }` and the caller records the rect and the line |
| `wte_app/src/toasts.rs` | `Toasts::dismiss_timed` (Info and Warning toasts dropped at once; the scenario calls it before every named shot: toasts fade by the runner's frame clock, which depends on how many frames the steps waited) |
| `tools/sticker/jobs_gate.txt` | `wrap_steady|-|` (83 jobs) |
| `ARCHITECTURE.md` | 1.6e (S6), 2 (the file table), the `AppState` paragraph (`tool_probe`), 8.6 (the self-test probes), 8.11 (the row of `wrap_steady`, the runner's additions, the count), 9.2 |
| `HANDOFF.md` | 5.5 (S6), section 8 item 8 (state, what is owed and open) |
| `dist/HOW_TO_TEST.txt` | chapter "Steady wrap: wrapped stickers keep their angle" with hand tests 26-29 |
| `installer/RELEASE_NOTES.md`, `README.md` | the 0.4.0 line (the plan's sentence plus the facets sentence), one README paragraph |
| `wte_core/src/wrap_steady_tests.rs` | the ignored measurement `measure_s6_sweep17_like_for_like` (section (c)) |

No production code of the core changed in S6; no `Cargo.toml` / `Cargo.lock` change; every edited file keeps LF.

## (a) The scenario `wrap_steady`

Off-screen 1280 x 800, about 10 s. The models are written with `samples::to_obj` into `<out>_assets` and imported
(`ConfirmPending(NewFromModel)`, the dialog accepted); the Cube sample is opened as a sample. Every drag is a
`Step::Pointer` with one point per frame (the app's own pointer path), recorded frame by frame by a `Step::Watch`
function. The measurements are in `OUT.json` "data".

| Step (plan) | What it does | Asserts and measured values (rep1 = rep2 = rep3) |
|---|---|---|
| ball import | `faceted(uv_sphere(8, 6, 1))` as OBJ | 80 triangles, every shading normal within 0.0198 degree of its face normal (the OBJ's `vn` text) |
| 1 | New Sticker from `arrow.png` (a layered sticker) as the Stamp tool's source, Wrap, Steady wrap on, half 0.25, camera yaw 0.2 / pitch 0.15; placed at disc (-0.6, -0.2); a zigzag `(1.35 t, 0.4 t + 0.4 sin 5 pi t)` x the ball's screen radius as two drags of 12 frames (shots `steady_ball_start`, `steady_ball_mid`, `steady_ball_end`); Save As | `StampSource::Sticker`, steady, the click's view; one entry per drag; 24 placements over **6 facets**; the frame's up on the screen along each frame's ray: **0.0000 degrees** from the start's in all 24 (the old rule on the same rays: up to 18.71); the laid picture (a fresh `wrap_param` of each recorded placement, S4b's metrics): **mean up step 6.19 / drift 4.01** (limits 6.4 / 8.8; old path 14.94 / 14.63), **centre 4.81 / 4.81** (no regression: old path 19.06 / 18.71); the measured last layout equals the document's; longest UI frame of the drags 12.7 ms (limit 50); saved with `wrap_steady` and `wrap_view`, reader 4; the panel's Rotation logged (0.6 degrees, D9) |
| 7 | the steady arrow's layer hidden; the sticker placed in Project at the same point, the same zigzag in one drag (shot `project_ball_end`) | one entry; **25 placements** (the press frame and 24 moves: a Project drag has no "press position = start" rule, S1 gave it to wrapped drags only), each **equal to `start.moved_to(hit)` on its ray bit for bit** (origin, rotation, every field but the re-fitted depth) |
| 2 | the Cube sample, yaw pi/4 / pitch 0.55; the arrow image in Wrap at Rotation 50, half 0.2, on the +Z face; a drag across the vertical edge (the picture over it, 0.04 from the edge) (shot `steady_cube_edge`), a drag up round the top corner (the picture over it) (shot `steady_cube_corner`); Save As | faces +Z, steady; per drag one entry, 12 frames, **0.0000 degrees**; the edge layout exact (`relaxed == false`); the laid picture's centre / mean up on the screen: 25.18 / 25.19 at the start, 25.18 / 30.99 over the edge, 25.18 / 24.74 over the corner (the centre exact through both drags; the mean over the edge shows the other face's tilt, geometric); over the corner: relaxed, 2 cut triangles, 1 S4 seam, `lost_cut` 0.041 (the panel's "Cut where it cannot lie flat" and "4 % of the picture is lost where the surface had to be cut"); saved with `wrap_steady` |
| 3 | `dome_antenna(Welded)`, yaw 0.3 / pitch 1.0; the ring image, Wrap, half 0.35, clicked on the rod's tip (shot `steady_ring_tip`); dragged to the rod's side (shot `steady_ring_side`), then beside it, 0.25 hw from the axis (shot `steady_ring_beside`) | one entry each; `islands == 1` (624 pressed triangles), steady anchor, seams 0; the panel line "Pressed over 1 small raised part" drawn; ring roundness at 0.8 hw (about the ring's own centre on the unit dome) **0.0261 / 0.0265 / 0.0253** (limit 0.03), at 0.5 hw 0.0249 / 0.0250 / 0.0255; no sample off the surface or on the rod; the ring's centre 0.0014 / 0.097 / 0.251 hw from the axis and within 0.004 hw of the origin; the origin 0.02 r / 0.85 r from the axis on the tip / side (limit 1.5 r) |
| 4 | two undos; a click on the real "Steady wrap" checkbox (revealed in the Tool tab) (shot `legacy_ring_tip`); Save As `_legacy.wtep`; a second click; the two clicks undone | the undos give the tip's composite; unticked: one entry, not steady, no view, the legacy ring **1.82** at 0.8 hw (>= 0.5 x E0's 1.673; 8 samples off the surface, 2 on the rod); saved without `wrap_steady` / `wrap_view`, reader 3; ticked again: one entry, steady **without** a view, round (0.0279), one island; the clicks undone: step 3's composite |
| 5 | the ring image's layer hidden; New Sticker from `ring.png` placed on the tip, a 12-px black stroke (`SetStampStyles`, one entry) (shot `steady_sticker_ring`); its layer hidden; the Text tool, "STEADY" at 20 %, clicked on the tip (shot `steady_text`) | the sticker: `StampSource::Sticker`, bake placement grown 1.109 x, one island, ring 0.0261 (the same layout as the image ring: the grown half stays in the same reach bucket); the text: half 0.91 x 0.29, steady, one island, baseline chords at -+0.2 .. 0.8 hw within **1.15 degrees** (limit 2) |
| 6 | the ring image shown, the text hidden; Save As `_dome.wtep`, `OpenProject` (shot `steady_reopened`) | the same composite; reader 4; `wrap_steady` and `wrap_view` on all three stamps |

Three runs (`rep1..rep3`, `tools`: `<scratchpad>\s6_cmp_runs.py`): every shot pixel for pixel the same, every JSON
number the same (the frame times aside).

### The shots (looked at, rep1)

- `steady_ball_start`: the faceted ball; the red arrow sticker on a facet left of the centre, pointing up; Steady wrap
  ticked. As expected.
- `steady_ball_mid`: the arrow on the front facet below the middle, pointing up on the screen. As expected.
- `steady_ball_end`: the arrow on the ball's right side, seen at a slant (narrower) and slightly bent where it
  crosses the facet edge, still pointing up. As expected.
- `project_ball_end`: the projected arrow at the same end with the projection's depth box; the steady one hidden.
- `steady_cube_edge`: the arrow turned about 25 degrees on the screen, folded over the vertical edge (head and shaft
  on both faces), unbroken.
- `steady_cube_corner`: the arrow on the top face next to the corner, still turned about 25 degrees; the outline's
  notch where the corner is cut; the panel's cut line and "4 % of the picture is lost". No smear.
- `steady_ring_tip`, `steady_ring_side`: an even round blue ring on the dome round the rod's foot, the tick at the
  top, the rod standing in the ring's clear middle (the picture's middle is transparent); "Pressed over 1 small
  raised part".
- `steady_ring_beside`: the ring moved to the side, still round; the rod inside it off its centre.
- `legacy_ring_tip`: the old look: the ring torn over the rod, pieces of it below, the outline broken; the panel warns
  that 23 % of the laid picture fell where the surface overlaps and only 88 % lies on the surface.
- `steady_sticker_ring`: the ring with a black stroke round both edges, round and centred on the rod.
- `steady_text`: "STEADY" in one line over the dome, the rod in the A.
- `steady_reopened`: the reopened project: the ring image round the rod.

### Plan readings and deviations

1. **Step 1 as two drags of 12 frames**, the mid shot between them (a pointer step cannot be shot mid-drag): one entry
   per drag (two), the angles over all 24 frames. The second press is under the same camera, so the fixer of S4's
   lock keeps the frame's up (`LOOK_SNAP`): the 24 frames show one screen angle.
2. **The arrow of step 1 is a real layered sticker** (the brief's "one drag of a real STICKER stamp over a low-poly
   model"; the plan's "Stamp tool, place `arrow_picture`" through a tray sticker made from that picture).
3. **"On-surface angle step <= the S4 limit"** is read as S4b's final limits of the faceted 8 x 6 ball (the mean up
   6.4 / 8.8; the centre's row is no-regression against the old path, measured on the same rays). These limits were
   frozen on E0's diagonal line; the scenario's zigzag is another path, so they are an independent check, not a
   re-measurement (the mean up step 6.19 is close to its 6.4).
4. **Step 2's 30 degrees**: the tool's Rotation turns the frame from the camera's up projected onto the face; on this
   view the +Z face's projected up is itself turned against the screen's up, so Rotation 30 showed 1.8 degrees on the
   screen. The scenario uses Rotation 50 (25.2 degrees on the screen), so the shots show a turned arrow.
5. **Step 4's "ticked again: step 3's bytes" does not hold by design** (S4b, check-S4 test
   `the_steady_checkbox_drops_the_lock_view`: unticking drops the lock's view, so a stamp ticked again lays without a
   view until its next drag). The scenario asserts the ticked-again layout's limits and that undoing the two clicks
   gives step 3's composite (logged: ticked again != step 3).
6. **Step 6 / the manifest**: the plan's "`wrap_steady` present on steps 1-5's stamps and absent after step 4's
   untick" is checked in four saves: the ball (step 1), the cube (step 2), the unticked dome (step 4: absent, reader
   3) and the dome with its three stamps (step 6).
7. **Step 7 runs after step 1** in the same ball document (no second import), with the steady arrow's layer hidden so
   the shot shows the projected one. 25 placements, not 24 (the press frame, see the table).
8. **Roundness** is the angular radius about the ring's own centre (the mean direction of its 64 samples), not about
   the dome's axis: a round ring centred off the axis (beside) passes, the centre's offset is reported separately and
   asserted for tip and side (the origin within 1.5 r of the axis, S1's probe accuracy).
9. **No UI frame over 50 ms** is `AppState::frame_work` (logic + ui work per frame) over the drag steps, including
   the frame that applies the Final.
10. Runner additions (`Step::Watch`, `Scratch::data` / `frames`, the probes, `Toasts::dismiss_timed`) were needed to
    record per-frame placements and to make the shots repeatable; none changes behaviour outside the self-test.

## (b) Identity sweep

`sh tools/objtabs/sweep.sh target/wraplock/s6/bin/wte_s6.exe <out> tools/wraplock/jobs_identity.txt` (the exe of this
package, = the release build), then `tools/sticker/compare_baseline.py` against the E0 baseline
(`target\wraplock\baseline\identity`) and against the fixer of S4's runs (`target\wraplock\fix-s4\identity_*`).

**Step 2, the legacy run** (`WTE_WRAP_LAYOUT=centre`, `target\wraplock\s6\identity_legacy`): **25 / 25 ok**; against
the fixer's legacy run **305 / 305 files the same** (`compare_legacy_vs_fix.txt`); against the E0 baseline 291 the same
and **the same 14 files** that S1, S3, S4 and the fixer listed (`compare_legacy_vs_e0.txt`), each for its reason:

| File | Why |
|---|---|
| `wrap_surface/shot.png`, `shot_before_save.png`, `shot_text.png`, `shot_wrap.wtep` | written after step (6), the body drag of the wrapped S (the lock is not gated): 2 levels at most on the screen; the composites before the drag (`ws_h0`, `ws_h1`, `ws_h2`, `ws_hov`, `ws_front`) are the baseline's hashes, `ws_h8` / `ws_saved` (after it) differ |
| `stamp_wrap/shot.png` | the `stamp` scenario with `WTE_STAMP_MODE=wrap` drags the wrapped stamp's body (the screen lock against `moved_to`) |
| `workflow_path_wrap/shot.png`, `shot.wtep`, `shot_export/ABeautifulGame_Chessboard.{ora,png,psd}`, `..._L02_text_WTE.png` | the workflow drags wrapped stamps; the Pawn set's files are the baseline's |
| `export_checks/shot.png`, `export_checks/shot_hidden.png`, `export_flow/shot.png` | the info toasts in the view's lower right corner (how many are still shown when the shot is taken); the exports of both scenarios are the baseline's byte for byte (plan step 4: `export_flow`'s export bytes equal) |

Every other file, `text_wrap` and `fuzz_path_wrap` included, is the baseline's; screenshots are compared inside the
central view (the side panel, with the new checkbox row, is outside the box).

**Step 3, the steady run** (no variable, `target\wraplock\s6\identity_steady`): **25 / 25 ok**; against the fixer's
steady run **305 / 305 the same** (`compare_steady_vs_fix.txt`: S6 changes no layout); against the E0 baseline 266 the
same, 39 differ (`compare_steady_vs_e0.txt`), all in the jobs that place or drag a wrapped stamp (the legacy run's 14,
plus `export_flow`'s exports of the glTF / GLB / FBX flows with the wrapped "Logo" (the OBJ flow's are the baseline's),
`fuzz_path_wrap`'s project (reader 4) and zip, `text_wrap`, `workflow_path_wrap`'s Pawn set and its reader 4,
`wrap_surface`'s reader 4 and the steady text); the Project-only scenarios equal the baseline as in step 2. Plan step 4:
`wrap_surface`'s composites before the drag are the baseline's in both runs, `export_flow`'s OBJ exports too.

**Contact sheets** (`target\wraplock\sheets\`, `<scratchpad>\s6_sheets.py`: base left, new right, the differing pixels
below; `sheets_list.txt`), each looked at:

| Sheet | Review |
|---|---|
| `stamp_wrap__shot` | the round logo on the sphere, the arrow and the dot in the same place, the outline a little turned (the steady frame from the probe, the converged relaxation and the levelling); the panel's new "Steady wrap" row shifts the rows below it. Same picture |
| `text_wrap__shot` | "WTE 2026" wrapped on the sphere, letters in the same place within a pixel or two; the checkbox row |
| `export_flow__shot` | the last flow's (FBX) cube with its wrapped Logo stamps (the probe's frame; on the glTF cube the Logo's centre lies 0.023 from an edge, build-S1.md): the same picture moved by under a texel's width at its border; toasts |
| `workflow_path_wrap__shot` | a few pawns' wrapped stamps and the UV view's matching islands: sub-texel edge differences |
| `wrap_surface__shot`, `shot_before_save`, `shot_text` | "WRAP AROUND" and the cells band as before, the text a pixel lower in places; the checkbox row |
| `wrap_surface__shot_band`, `shot_overlap`, `shot_wrapped`, `stamp__shot`, `text__shot`, `text_warp__shot_warp3d` | only the side panel (the checkbox row; the view equal) |
| `export_checks__shot`, `shot_hidden`, `export__shot`, `companion__shot_companion_dialog` | toasts, the export dialog's folder field and the companion dialog's random port / code (volatile areas, masked by `compare_baseline.py`) |

The steady run's outputs are the new reference: `target\wraplock\steady\identity\`.

## (c) 17-model wrap sweep

`sh tools/objtabs/sweep.sh target/wraplock/s6/bin/wte_s6.exe <out> tools/wraplock/jobs_sweep17.txt` (`wrap_surface` step 10,
Jump off and on, `WTE_FRAME_LOG=1`), compared with the E0 baseline (`target\wraplock\baseline\sweep17`) by
`<scratchpad>\s6_sweep17.py` (the step's metric lines: ink / picture, dup, scatter, seams, flipped, shown, lost_cut,
covered, relaxed, jumps, the composite hash; the placement bits; times not compared): `compare_sweep17_legacy.txt`,
`compare_sweep17_steady.txt`, `sweep17_table.md`.

- **Legacy run** (`WTE_WRAP_LAYOUT=centre`, `sweep17_legacy`): every exit code the baseline's (red: nonmanifold,
  noisy400, tiles300, the same asserts) and **every metric field and composite hash equal in all 34 settings**.
- **Steady run** (`sweep17_steady`): exit codes the baseline's (noisy400 now red on another assert: covered 0.778 <
  0.85, lost_cut 20.85 % > 10 %, instead of dup 5.1 %). Every step-10 build logs case A or B, `islands 0`
  (high_poly_sphere `refused 2`); no model reports an island, so none is exempt. The placements differ from the legacy
  run's on 11 of the 17 models (the footprint probe: another normal on facets and noise, the probe's origin), so the
  metrics compare two placements as well as two layouts. To separate them, the ignored core measurement
  `measure_s6_sweep17_like_for_like` (env `WTE_S6_SWEEP` = `target\wraplock\s6\sweep17_steady_placements.txt`, the
  34 logged placements) rebuilds each steady placement with the flag off and on and prints the size-dependent
  statistics (`like_for_like.txt`; without the stored lock's view, which the log does not hold: S4's levelling about
  `out`, as a stamp ticked again has; lost_cut there is a fraction, not %).

| Model | Jump | steady run against E0 (the rule's metrics that differ; "other placement" = the placement bits differ) | the same placement, flag off / on (case; seams, flipped, lost_cut, shown, covered) |
|---|---|---|---|
| ABeautifulGame | off | ink 0.0639 -> 1.0006; seams 353 -> 0; flipped 26 -> 0; shown 0.0714 -> 1.0 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| ABeautifulGame | on | ink 0.9055 -> 0.9318; dup 1.886 -> 0.979; scatter 1.151 -> 0.792; seams 2147 -> 378; flipped 70583 -> 73133; shown 0.9127 -> 0.9276; lost_cut 0.12 -> 0.62 (other placement) | Some(A), islands 0: seams 378 / 378, flipped 79818 / 73182, lost_cut 0.0062 / 0.0062, shown 0.9276 / 0.9276, covered 1.0000 / 1.0000 |
| Avocado | off | ink 0.5393 -> 0.5309; shown 0.5436 -> 0.5384 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.5290 / 0.5326, covered 0.5310 / 0.5343 |
| Avocado | on | ink 0.9963 -> 0.9587; dup 0.671 -> 0.474; scatter 0.622 -> 0.446 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| DamagedHelmet | off | ink 0.508 -> 0.5056; seams 11 -> 12; shown 0.6573 -> 0.6553; lost_cut 0.71 -> 0.56 (other placement) | Some(A), islands 0: seams 11 / 10, flipped 0 / 0, lost_cut 0.0076 / 0.0148, shown 0.6574 / 0.6523, covered 0.6624 / 0.6537 |
| DamagedHelmet | on | ink 0.8286 -> 0.8176; dup 0.125 -> 0.0; seams 70 -> 75; flipped 9 -> 2; shown 0.9737 -> 0.9736; lost_cut 1.96 -> 2.02 (other placement) | Some(A), islands 0: seams 69 / 72, flipped 9 / 2, lost_cut 0.0216 / 0.0272, shown 0.9720 / 0.9676, covered 1.0000 / 1.0000 |
| Lantern | off | ink 0.7502 -> 0.7482; dup 1.572 -> 1.44; scatter 1.796 -> 1.355; seams 30 -> 27; flipped 1 -> 5; shown 0.7311 -> 0.6868; lost_cut 12.11 -> 9.67 (other placement) | Some(A), islands 0: seams 27 / 27, flipped 1 / 0, lost_cut 0.1575 / 0.1843, shown 0.7279 / 0.7038, covered 0.9667 / 0.8693 |
| Lantern | on | ink 0.7502 -> 0.7482; dup 1.572 -> 1.44; scatter 1.796 -> 1.355; seams 30 -> 27; flipped 1 -> 5; shown 0.7311 -> 0.6868; lost_cut 12.11 -> 9.67 (other placement) | Some(A), islands 0: seams 27 / 27, flipped 1 / 0, lost_cut 0.1575 / 0.1843, shown 0.7279 / 0.7038, covered 0.9667 / 0.8693 |
| WaterBottle | off | ink 1.002 -> 1.0015 | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| WaterBottle | on | ink 1.002 -> 1.0015 | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| flat_annulus | off | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.5983 / 0.5983, covered 0.5995 / 0.5995 |
| flat_annulus | on | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.5983 / 0.5983, covered 0.5995 / 0.5995 |
| high_poly_sphere | off | ink 1.0643 -> 1.0763; scatter 0.0 -> 0.052; seams 0 -> 54; flipped 0 -> 3; shown 1.0 -> 0.9891; lost_cut 0.0 -> 0.22 (other placement) | Some(B), islands 0: seams 4 / 6, flipped 0 / 2, lost_cut 0.0062 / 0.0014, shown 0.9923 / 0.9867, covered 0.9928 / 0.9884 |
| high_poly_sphere | on | ink 1.0643 -> 1.0763; scatter 0.0 -> 0.052; seams 0 -> 54; flipped 0 -> 3; shown 1.0 -> 0.9891; lost_cut 0.0 -> 0.22 (other placement) | Some(B), islands 0: seams 4 / 6, flipped 0 / 2, lost_cut 0.0062 / 0.0014, shown 0.9923 / 0.9867, covered 0.9928 / 0.9884 |
| klein_bottle | off | ink 0.9824 -> 1.0264; dup 0.0 -> 0.413; scatter 0.0 -> 0.107; flipped 0 -> 3 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| klein_bottle | on | ink 0.9824 -> 1.0264; dup 0.0 -> 0.413; scatter 0.0 -> 0.107; flipped 0 -> 3 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 1.0000 / 1.0000, covered 1.0000 / 1.0000 |
| many_islands | off | ink 0.0123 -> 0.0148; seams 8 -> 0; flipped 1 -> 0; shown 0.0125 -> 0.015 (other placement) | Some(A), islands 0: seams 8 / 8, flipped 2 / 2, lost_cut 0.0000 / 0.0000, shown 0.0100 / 0.0101, covered 0.0159 / 0.0160 |
| many_islands | on | ink 0.0317 -> 0.0312; flipped 7 -> 4; shown 0.031 -> 0.0341; lost_cut 0.5 -> 0.53 (other placement) | Some(A), islands 0: seams 14 / 14, flipped 4 / 4, lost_cut 0.0067 / 0.0068, shown 0.0328 / 0.0329, covered 0.0357 / 0.0358 |
| mobius | off | ink 0.57 -> 0.5719; shown 0.5682 -> 0.5707 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.5683 / 0.5683, covered 0.5704 / 0.5703 |
| mobius | on | ink 0.57 -> 0.5719; shown 0.5682 -> 0.5707 (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.5683 / 0.5683, covered 0.5704 / 0.5703 |
| ngons_tiling | off | equal (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.0728 / 0.0728, covered 0.0736 / 0.0736 |
| ngons_tiling | on | equal (other placement) | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.0728 / 0.0728, covered 0.0736 / 0.0736 |
| noisy400 | off | ink 0.472 -> 0.5468; dup 5.124 -> 1.296; scatter 2.847 -> 0.41; seams 2623 -> 2127; flipped 21 -> 3; shown 0.473 -> 0.5495; lost_cut 2.54 -> 20.85 (other placement) | Some(B), islands 0: seams 3166 / 3241, flipped 2 / 2, lost_cut 0.2428 / 0.2411, shown 0.7572 / 0.7589, covered 1.0000 / 1.0000 |
| noisy400 | on | ink 0.472 -> 0.5468; dup 5.124 -> 1.296; scatter 2.847 -> 0.41; seams 2623 -> 2127; flipped 21 -> 3; shown 0.473 -> 0.5495; lost_cut 2.54 -> 20.85 (other placement) | Some(B), islands 0: seams 3166 / 3241, flipped 2 / 2, lost_cut 0.2428 / 0.2411, shown 0.7572 / 0.7589, covered 1.0000 / 1.0000 |
| nonmanifold | off | equal | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.1781 / 0.1781, covered 0.6303 / 0.6303 |
| nonmanifold | on | equal | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.1781 / 0.1781, covered 0.6303 / 0.6303 |
| parts200 | off | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.0001 / 0.0001, covered 0.0001 / 0.0001 |
| parts200 | on | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.7231 / 0.7231, covered 0.7312 / 0.7312 |
| tiles300 | off | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.0001 / 0.0001, covered 0.0001 / 0.0001 |
| tiles300 | on | equal | Some(B), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.8315 / 0.8315, covered 0.9372 / 0.9372 |
| torus_knot | off | ink 0.4492 -> 0.5057; dup 0.0 -> 0.702; scatter 0.0 -> 1.091; seams 48 -> 70; shown 0.4422 -> 0.5012 (other placement) | Some(A), islands 0: seams 57 / 61, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.4792 / 0.4843, covered 0.4940 / 0.5012 |
| torus_knot | on | ink 0.4492 -> 0.5057; dup 0.0 -> 0.702; scatter 0.0 -> 1.091; seams 48 -> 70; shown 0.4422 -> 0.5012 (other placement) | Some(A), islands 0: seams 57 / 61, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.4792 / 0.4843, covered 0.4940 / 0.5012 |
| trim_strip | off | equal | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.3162 / 0.3162, covered 0.3188 / 0.3188 |
| trim_strip | on | equal | Some(A), islands 0: seams 0 / 0, flipped 0 / 0, lost_cut 0.0000 / 0.0000, shown 0.3162 / 0.3162, covered 0.3188 / 0.3188 |

Reading: the "no metric worse beyond noise" rule (`docs/notes/stable/fix_wrap_2.md`: +5.7 % seams was a regression)
fails for the steady run on high_poly_sphere, torus_knot, noisy400, klein_bottle, Lantern, DamagedHelmet and
ABeautifulGame Jump on. Like for like the layout alone accounts for Lantern (covered -10 %, lost_cut +17 % relative),
torus_knot (+7 % seams), DamagedHelmet Jump on (+4 % seams, lost_cut +26 % relative) and high_poly_sphere (seams 4 ->
6, flipped 0 -> 2); the rest (high_poly_sphere's 54 seams and its cut line, noisy400's lost_cut, torus_knot's dup /
scatter, klein_bottle's) comes with the probe's placement (or with the stored view's levelling, which the rebuild
does not have). Looked at (`target\wraplock\sheets\sweep17\`): high_poly_sphere shows the same cells picture with a
"Cut where it cannot lie flat" line (a cut on the bumps) and the frame turned by the screen lock and the levelling;
Lantern's picture sits on the lantern's base box with another frame (the probe's normal), the same warnings as before
(lost where cut open, laid picture overlaps, narrower part).

**Correction by the checker (check-S6.md, finding 1):** the like-for-like rebuild above has no lock view, and the view
is not a rigid turn of the same relaxed shape (it sets the anchor axes, `anchor_axes` -> `base::oblique_axes`, so the
spine and the relaxation). Rebuilt with the click's view (`measure_check_s6_sweep17_with_view`, equal to the app's log
on 10 of 17 models), the largest regressions come from the view (S4b), not from the placement: high_poly_sphere seams
6 -> 54, noisy400 covered 1.00 -> 0.78 and shown 0.76 -> 0.55, klein_bottle flipped 0 -> 3. check-S6.md has the
table and the noise band (`measure_check_s6_sweep17_turn_band`).

## Results

- **Workspace tests** (`cargo-gnu.cmd test --workspace --no-fail-fast`, `test_workspace2.txt`): **2,066 passed / 1 failed
  (WA20, `cells 0.689751281166193..1.9861376786437033`, the known red, the same value) / 109 ignored**: wte_app 791 / 0
  / 28, wte_core lib 1,216 / 1 / 81, brush_tips 15, end_to_end 9, objects 8, project_roundtrip 27. Against the fixer's
  2,066 / 1 / 108: + 1 ignored (`measure_s6_sweep17_like_for_like`); S6 adds no passing test function (the scenario
  count test and the report test were extended). No timing-sensitive test failed (the machine was loaded at 45-100 %).
- **Clippy** `--workspace --all-targets`: **0 warnings**.
- **Release build** OK (`build_release.txt`; the same bytes as the exe the scenario runs and the sweeps used); SHA-256
  `3047c61f046d75f719e15cbda73440ad7f7ab2315c18ac4f39850ff1fce9fecb`; copied to
  `target\release\wrapped_texture_editor.exe` and `target\wraplock\bin\wte_s6.exe`.
- **Scenarios the plan names**: `wrap_steady` ok (three runs, identical); the identity list 25 / 25 ok in both runs; the
  17-model sweep's exit codes the baseline's in both runs.
- **Audits**: no `Cargo.toml` / `Cargo.lock` change; format 4 unchanged; `moved_to` and the Project branch of
  `transform.rs::dragged` unchanged (the diff of `transform.rs` adds four lines to `drag`); `git diff 30b9acb --
  wrap_tests.rs wrap_stable_tests.rs` empty; the new file and every edited file LF (`git ls-files --eol`).

## Open issues

1. **The 17-model sweep with Steady wrap on** (section (c)): regressions beyond noise on seven models, mostly from the
   probe's placement, partly from the converged relaxation and the levelling (Lantern, torus_knot, DamagedHelmet,
   high_poly_sphere like for like). For the main session (and the gate's line 7).
2. The main session tells the user that on low-poly models a flat picture must look a little different on each facet
   (`dist/HOW_TO_TEST.txt` says so in the chapter "Steady wrap"); hand tests 26-29 are owed.
3. The fixer of S4's lock (the press keeps the laid picture) is a deviation from plan 3.1 for the main session to
   confirm; check-S4 finding 2 (a cone tip's levelling jumps) stays open.
4. The mean up step of the ball's zigzag (6.19) is close to S4b's 6.4; on another path or camera it could exceed it.
