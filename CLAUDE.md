# Wrapped Texture Editor — working notes for Claude

Read `HANDOFF.md` first (state, user decisions, process rules, open issues). `ARCHITECTURE.md` (~6,300 lines) is the
binding design contract: read section 1 plus the sections a change touches before editing code
(2 layout, 5 core API, 6 algorithms, 7 file formats, 8 app, 9 tests).

## Build on this machine

Toolchain lives in `G:\Claude_Resources\rust` (not on PATH). Use the shared wrapper from the repo root:

```
G:\Claude_Resources\rust\cargo-gnu.cmd test --workspace
G:\Claude_Resources\rust\cargo-gnu.cmd clippy --workspace --all-targets     # must be 0 warnings
G:\Claude_Resources\rust\cargo-gnu.cmd build --release -p wte_app          # -> target\release\wrapped_texture_editor.exe
```

From Git Bash: `cmd //c "G:\Claude_Resources\rust\cargo-gnu.cmd test --workspace"`.
The repo's own `cargo-gnu.cmd` / `tools\setup-toolchain.ps1` assume rustup on PATH and a shim in `.toolchain\`; they
are not used here. `cargo.cmd` is the old laptop's wrapper (E: paths) — ignore.

- rustc 1.99.1 (58cf8f9c3) `x86_64-pc-windows-gnu`, linker rust-lld (`.cargo/config.toml`), dlltool shim in
  `G:\Claude_Resources\rust\dlltool-shim\1.99.1-x86_64-pc-windows-gnu`.
- `ARCHITECTURE.md`'s `REG\` (crate sources) = `G:\Claude_Resources\rust\cargo\registry\src\index.crates.io-*\`.
- Repo-local `core.autocrlf=false` (global is true): sources and test fixtures must stay LF.
- No new crates without the user's OK (rule since round 4).

**Verified baseline on this machine (2026-11-22, `main` @ 97c3a9d):** test 1,116 passed / 33 ignored / 0 failed;
clippy 0 warnings; release build OK (exe SHA-256 9F4F93CB…, differs from the old laptop's 2787C1B9… — embedded paths
differ). GPU: NVIDIA RTX 5070, Vulkan by default; scenarios smoke, default, paint3d, stamp, text, wrap_surface all `"ok": true`.

## Test data

- `samples\` = junction to `G:\Claude_Resources\samples\khronos-gltf` (ABeautifulGame, DamagedHelmet, Avocado,
  WaterBottle, Lantern, BoxTextured).
- `test-assets\shapes\high_poly_sphere.obj` regenerated locally (git-ignored, 55 MB).
- Python 3.11 with Pillow + numpy (user site-packages) is available for `tools\`: run with `python -E -P` (`-I` hides them).
- Old-machine paths in `test-assets\run_scenario.ps1` and `tools\**` (`E:\claude_programs\...`) need adjusting before use.

## Headless runner (the only way to drive the app)

`target\release\wrapped_texture_editor.exe [MODEL] --screenshot out.png --scenario <name> [--size 1280x800]`
→ `out.png`, `out.json` (`"ok"`), `out.log`. Scenario list in `crates\wte_app\src\selftest\scenarios.rs` (`NAMES`).
Never use OS mouse/keyboard injection; never kill an app copy the user may have open.
**Never take the user's focus** (user, 2026-11-23: it pulls them out of fullscreen games). Builds from `stable` @ f889d69
on open `--screenshot` runs off-screen without focus or a taskbar button. Older exes (`main`, `wte_r9.exe`,
`wte_stable.exe`, r8/r67 reference copies) still steal the focus: don't run them; compare against stored outputs instead.

## Branches

`main` = landed build (rounds 1-7). `origin/round8-wip` = round 8 (wrap quality/speed), failed its gate — base for round 9.

## Current work (2026-11-23): "stable" — no more rounds

User's definition of done: import a model → layer designs (paint, stamps, text, wrapped stamps) → export one layer, a
selection of layers (multi-select in the layer panel), or everything as one .zip; build stable. Wrap flaws caused by a
model's UVs/topology are not bugs. Branches: `stable-wrap` (wrap fixes, worktree `_r9`), `export-select` (worktree
`_exp`, plan `docs/plans/EXPORT_SELECT_PLAN.md`), integrated into `stable`; report `docs/reports/STABLE_GATE_REPORT.md`,
notes `docs/notes/stable/`. Workflow run `wf_ed6771db-a3c` (gate: PASS with WA20 red; critic found export traps).
Fix pass 2 = run `wf_74341578-ba4`: branches `stable-fix-export` (worktree `_exp`) and `stable-fix-wrap` (`_r9`), merged
into `stable` by its last agent, results appended to the gate report. Then: verify myself, report, ask before main.
Since then: polish pass (94df2ca), acceptance pass on 15 unseen models (run wf_e59a6f62-48e, outputs `target\accept\`),
acceptance fixes A-F (c4da6fc) + check (1f0be41). Verified by me 2026-11-23 on `stable` @ 1f0be41: test 1,232 passed /
1 failed (WA20) / 43 ignored, clippy 0, exe SHA-256 27B30675…. **Landed:** user OK'd, `main` fast-forwarded to 1f0be41
(68 commits) on 2026-11-23; main-tree release exe rebuilt (smoke ok, opens in the background). Pushed (user: "push
commits as you build").

## Windows installer (2026-11-24)

Branch `packaging`, PR Maviman/wrapped-texture-editor#1 (open). Inno Setup script `installer/WrappedTextureEditor.iss`
(per-user, AppId C73E1B7D-…, never change it), CI `.github/workflows/installer.yml` (build → `installer/smoke-test.ps1`
on a clean runner → release on `v*` tags only; tag must equal Cargo.toml version), app flag `--gpu-check REPORT`.
Released v0.1.0 from e398441: https://github.com/Maviman/wrapped-texture-editor/releases/tag/v0.1.0. Hosted runners
have no GPU: --gpu-check says `limited` (WARP, DX12) and the smoke scenario passes on it. Follow-up: actions still on
Node 20 versions (warnings only).
Also branch `stable-bg` (worktree `_bg`, user request 2026-11-23): self-test windows open in the background (no focus,
bottom of z-order, no taskbar button; `raw.focused = true`). Merge it into `stable` after fix pass 2. Nothing merged to
main or pushed.

## Round 9 — paused 2026-11-22, resumed 2026-11-23 (gate finished; superseded by "stable" above)

- Plan: `docs/plans/ROUND9_PLAN.md` (untracked in this tree). Work is on local branch `round9-wip` @ a8beea6 in worktree
  `G:\software_projects\texture_wrapper_ap_r9` (also worktrees `_r8`, `_r9a`, `_r9b`). Nothing merged to `main`,
  nothing pushed.
- Done: package A + check:A, package B + check:B, gate stage. Gate report `docs/reports/ROUND9_GATE_REPORT.md`
  (verdict: **does not pass** — 5 red tests, 4 sweep models over a limit, speed ~2x round 8 but over absolute limits);
  raw outputs `target\round9\gate\` in the r9 worktree.
- Stopped mid-way: the Verify stage (3 skeptics), the timing skeptic and the completeness critic. Workflow run
  `wf_2bec696f-043`, script `~\.claude\projects\G--software-projects-texture-wrapper-ap\<session>\workflows\scripts\round9-gate-wf_2bec696f-043.js`
  (resume works only in the same session; otherwise rerun those stages from the gate report).
- To resume: finish verify/critic, main session checks the report, then ask the user the open decisions (WA17/WA24
  limit, coverage exemption for parts smaller than the picture, Lantern lost_cut, red WA4/WA20/WA35, faster solver)
  before any landing.

## Objects + tab groups (2026-11-24, landed as v0.2.0)

User request: select/hide objects of a multi-object file in the viewport, an Object menu, Photoshop-style tabs. User
chose: two tab groups (upper Tool | Color | Texture sets | Objects, lower Layers | Brush | Text, draggable split) and
Hide / Isolate / Show all / Frame (selection does not restrict painting). Branch `objects-tabs` (worktree `_ui`, from
main), plan `docs/plans/OBJECTS_TABS_PLAN.md` (Fable), build workflow run `wf_4ae25e49-060` (builders + checkers +
gate + critic, Opus), notes `docs/notes/objtabs/`, report `docs/reports/OBJECTS_TABS_GATE_REPORT.md`. Pushed as it goes.
Color is now a tab: supersedes HANDOFF's "colour picker always visible" decision.
Landed: PR Maviman/wrapped-texture-editor#2 merged (main = 1b589a1, includes the installer PR #1 merge fba3c19),
version 0.2.0, tag v0.2.0 -> release run. Local gate on the merged branch: tests 1,294 / 1 (WA20) / 48 ignored, clippy 0.
Manual checks left to the user: Alt+H beep on Windows, double-click on the split with a real mouse.

## Pen tablet support (2026-11-24, landed in v0.3.0)

User: "make sure this app is drawing pad compatible" (asked before cleaning up worktrees — cleanup still pending, ask
first). Branch `pen-input` (worktree `_ui`, from main 1b589a1), workflow run `wf_6a6701ba-6bb` (Fable plan → Opus
build → check → gate), plan `docs/plans/PEN_INPUT_PLAN.md`, notes `docs/notes/pen/`, report
`docs/reports/PEN_INPUT_GATE_REPORT.md`. Finding: winit turns Windows Ink pen input into Touch events with pressure,
egui emulates a left mouse button; the app ignored pressure (1.0), and winit drops eraser/barrel flags.
Gate PASS (report e9c6567, 1,344 / 1 WA20 / 48, clippy 0); no real tablet tried: hand tests in `dist/HOW_TO_TEST.txt`.

## Android companion app (2026-11-24, desktop side landed in v0.3.0)

User wants an Android tablet app (their device: Galaxy Tab S8 Ultra, S Pen) that mirrors the whole desktop app window
live and sends pen/touch input back (thin client: no tablet update needed when the desktop app changes). User chose all
three links: USB (adb, USB debugging), Wi-Fi (pair with a code), Bluetooth (slow picture, responsive pen). User OK'd
installing the Android env into `G:\Claude_Resources\android` (JDK 17, SDK, platform-tools, build-tools 35, emulator +
android-35 x86_64 image, AVD `wte_tablet`, Gradle 8.10.2); emulator must run with -no-window (never take focus).
Input from the tablet must be fed into the app in-process (egui events), never OS input injection.
Branch `companion` (worktree `_cmp`, from pen-input e9c6567) = desktop server only. User (2026-11-24): the tablet app goes
to https://github.com/Maviman/tablet-companion (private, clone `G:\software_projects\tablet-companion`, branch main;
app "Tablet Companion", package io.github.maviman.tabletcompanion; protocol copy in its `protocol/`); the user will continue
it in a separate session once it works with a tablet. Plan run `wf_18357674-94f` (stopped after D4), continued as
`wf_91c828cc-4f2` (desktop D5-D11 → Android → 2 checkers → fixer → gate), plan `docs/plans/COMPANION_PLAN.md`, protocol
`docs/protocol/COMPANION_PROTOCOL.md`, notes `docs/notes/companion/`, report `docs/reports/COMPANION_GATE_REPORT.md`.
Result (2026-11-24): gate PASS. Editor `companion` @ 90ada7b (1,411 / 1 WA20 / 48, clippy 0, companion off = unchanged);
tablet-companion `main` @ 2f299fe (JVM 35/35, instrumented 18/18, CI green). Emulator end-to-end USB + Wi-Fi pass (stroke
painted from the emulator's stylus). Not run: real Tab S8 Ultra, real S Pen, Bluetooth (never executed), LAN/firewall.
Landed 2026-11-25: PR #3 (pen) and PR #4 (companion + version 0.3.0) merged, main = b2fb8f5, tag v0.3.0 released
(Setup.exe). tablet-companion tagged v1.0.0 (CI release, debug-signed); user sideloads the APK, connects over Wi-Fi.
Open user decisions: tablet repo visibility (editor's Help links to its private releases page), signing keystore.
Tests bind 127.0.0.1 only (a LAN listen pops the Windows Firewall dialog). GRADLE_USER_HOME = `G:\Claude_Resources\android\gradle-home`.

## Stickers + PhotoCraft link (2026-11-25, in progress)

User: sticker editing "just like" PhotoCraft (third-party open-source editor, storytold/photocraft, MIT/Apache; user has
portable v0.2.0 in G:\Self-made_products\, latest 0.23.x), plus drag and drop / linked layers between the two apps.
Research run wf_c47cf61b-cb1 -> docs/notes/sticker/ (OPTIONS.md + Critic section). PhotoCraft source read-only at
G:\Claude_Resources\ref\photocraft (use GIT_NO_LAZY_FETCH=1 -c gc.auto=0), v0.2.0 tree in ref\scratch\pc020.
PhotoCraft cannot drag out; we cannot change it (no fork). User chose: own in-app sticker editor + "Edit in PhotoCraft"
link; LAYERED stickers (mini document per sticker); support PhotoCraft v0.2.0 and latest; land pen+companion first (done).
Branch `stickers` (worktree `_stk`, from main b2fb8f5). Plan run wf_9fc100b1-f38 -> docs/plans/STICKER_PLAN.md.
Never start photocraft.exe (GUI takes focus); photocraft-cli.exe headless only.
Plan revision 2 committed (7969fcb); all section 11 defaults taken (user can override). Build run wf_4b76f1ce-285:
P0-P13 builder+checker each, S1/S2 if green, gate -> docs/reports/STICKER_GATE_REPORT.md. Version 0.4.0, no tag/merge
until the user tries hand tests 1, 3, 4, 7, 8, 12, 15 (or says "land, tests owed").
2026-11-26: build run stopped after P3b (session ended); restarted P4 only as run wf_030710c3-ce8 (script
workflows/scripts/sticker-build2.js takes args packages/prior/extra/stopAfterBuild). User: "Yes, add Photoshop" (has
Photoshop CC 2019, App Paths registered): plan rev 3 run wf_c79781c8-096 adds section 13 (Edit in... Photoshop/PhotoCraft,
Photoshop PSD reading, fixtures in G:\Claude_Resources\ref\psd-samples). Then launch P5-P13 + gate with sticker-build2.js.
P4 done (d69dc13; 1,529 / 1 WA20 / 56, clippy 0, identity sweep = P0). Plan rev 3 committed 9cd4e0f (P5a/b/c, P9a/b).
Remaining run wf_41d63432-f2d: P5a..P13, S1/S2 if green, gate + critic.

2026-11-27: run wf_41d63432-f2d finished (resumed after a stop in check:P9a): P5a-P13, S1, S2 all built and checked;
gate PASS (22d83bc), critic PASS after fixes (ef3fab4, adds a Photoshop placement test + hand test 19 c). Gate: 1,964 / 1
WA20 / 71, clippy 0, 80/82 scenarios (reds import_save BoxTextured + companion_host are pre-existing). Report
docs/reports/STICKER_GATE_REPORT.md. Open user decisions: 24-pt hit targets, clipping rule vs Photoshop, layer link block
height at 1280x800 (G2). No merge/tag until hand tests or 'land, tests owed'.

## Wrap: locked angle + centre-independent wrap (2026-11-30, design)

User (testing 0.4.0 installer from stickers, CI run 46326593915): dragging a wrapped sticker over jagged / low-poly
geometry makes it rotate by itself; wants the angle locked while moving, and the wrap not to depend on what lies under
the picture's centre (circular design around an antenna on a dome). Design run wf_ebd35cde-6b7 (3 readers, 3 Fable
designs, 2 judges, synth; read-only on _stk). Next: show the user the decisions, plan, build on a branch from stickers.
User decisions (2026-11-30): locked to the SCREEN; the antenna gets the picture pressed on; old stamps keep their look,
get the steady drag, per-stamp 'Steady wrap' checkbox (on for new wrapped stamps); build on `stickers`, land with v0.4.0.
Defaults 2a 4a 6a 7a 8a 9a 10a 12a (B4/S5 free solve only with numbers + user OK). Design docs/notes/wraplock/DESIGN.md.
Plan agent (Fable) writes docs/plans/STEADY_WRAP_PLAN.md on stickers; then E0, S1-S4, S6 builder+checker (Opus), gate.
E0 done (f7f3df8; spike no-go as planned). User chose (2026-11-30) FULL SMOOTHING for steady stickers (relaxation to
convergence, ~2x wrap time on curved surfaces accepted). S3 decision text: scratchpad steady_s3_decision.txt (pass to the S3 run).
Run wf_23b5213f-9f8: check:E0, S1, S2 (builder+checker). Then S3 (with the decision), S4, S6, gate, critic.
2026-12-01: run wf_23b5213f-9f8 stopped at session end during check:S2. Done: E0 check 5d19a39, S1 48d47cc + check 50754a0,
S2 partial d4076f4 (hole case left; decided in steady_s3_decision.txt: hole fill for S5 in case D + converged relax, limits
centre <= 0.04 hw, roundness <= converged dome-alone + 0.05). Remaining run wf_e8ac7009-2e4 (script steady-wrap-build-2):
check:S2 (resumes the interrupted checker's uncommitted tests), S3, S4 (S5 stop rule), S6, gate -> docs/reports/STEADY_WRAP_GATE_REPORT.md, critic.
2026-12-01: run wf_e8ac7009-2e4 stopped at S4 (blocked by design). S2 check ef2d378, S3 eb5bbdd + check a227ca7 (rings round,
converged relax, steady 0.975x legacy overall, ABeautifulGame pawn ~2x), S4 5551e34: levelling works but drag limits missed
(steady centre 15.6 deg on faceted ball vs old 10.8: averaged normal + C8 shortest arc shows as a screen turn). Main session
added S4b (agent): store the lock's view direction v in the steady projector, carry up onto the anchor plane along v, level
in the screen plane with a sample window; far points / coarse vertex = recorded geometric numbers. S5 not built. Then
check:S4/S4b, S6, gate, critic.
S4b spike (09202be, test-only) failed the plan limits (floors: a flat picture on facets cannot meet them). Main session
decided: adopt S4b (carry along v + view-plane levelling of the mean up), limits = measured x1.15 where old >= 1.5x, far
points / coarse vertex / corner recorded; S5 not built. Same agent implementing it for real. Possible follow-up to offer
the user after they try it: a 'smooth over facets' wrap (lay on the smooth base fit, project onto facets).
S4b implemented c761b18 (lock_view / wrap_view key; 2,054 / 1 WA20 / 102, clippy 0). Run wf_30da4562-fb5
(script steady-wrap-build-3): check S4+S4b, S6 build+check, gate -> docs/reports/STEADY_WRAP_GATE_REPORT.md, critic.
Then: verify myself, CI installer (gh workflow run installer.yml --ref stickers), send to the user.
2026-12-02: run wf_30da4562-fb5 done: check S4/S4b 152fc41 + fixer 30b9acb (a press keeps the laid picture after an orbit;
confirmed), S6 5361e08 (scenario wrap_steady, hand tests 26-29, docs) + check 925613c FAIL + fixer bdfd20e: on noisy400 the
S4b carry onto a steep facet leaves the picture turned 6-34 deg (levelling clamps), coverage 0.78; high_poly_sphere seams
(converged relax). Main-session decision (scratchpad steady_s4c_decision.txt): S4c = carry along the view only on exact
seeds, else shortest-arc seed + levelling along the view; fallback (e) pre-decided; cone tip jumps = known limit.
Run wf_28fae1f5-69a (script steady-wrap-build-4): build S4c, check, gate, critic. Then verify, CI installer, send, then
the user asked to put the PC to sleep when done.
Run wf_28fae1f5-69a: S4c built as fallback (e) 224f055 ((b) broke two bold S4b limits; noisy field 7.16 -> 0.14 deg),
check fixer 9594a3f (fail: small open items). Main-session decision steady_s4c2_decision.txt: coverage guard on (e) (arc
build kept only if it covers >= the carry), first-frame-after-45-deg-orbit rows + high_poly_sphere seams + small band misses
= known limits, quarantine removed. Run wf_28946ebb-96f (steady-wrap-build-5): build S4c2, check, gate, critic.
2026-12-03: user stopped the workflow approach ("build the rest of the parts" yourself, test, fix; stop at "the direct
output of a better wrap function"). S4c2 = 71a6711. Main session built "smooth over facets" on `stickers`: steady single
open turns laid on a smooth quadric fitted round the picture (crates/wte_core/src/wrap_proxy.rs), S4c's path kept for
sharp features / far wraps / multi-turn / exact developable seeds. Note docs/notes/wraplock/build-smooth.md, exe
target\wraplock\bin\wte_smooth.exe, outputs target\wraplock\smooth\. Known limits: first frame after a large orbit
(app FIX_S4_APP_LIMITS whole 8.0 recorded), ~0.2 deg facet steps on the coarsest ball. Hand test 30 added. Committed
ca27ac0, pushed (workspace 2,078 / 1 WA20 / 124, clippy 0, exe 1E5064C3...). No tag / merge; hand tests 26-30 owed.
Hand-test files (models, stickers, old project, README) in the _stk worktree's target\wraplockin\ (exe wte_smooth.exe).
User's hand test 27 (joined antenna torn at Size 15 %): base fit RMS gate counted the pressed rod's top; fixed
8e055bd, pushed (2,080 / 1 WA20 / 125, clippy 0, exe C35D75D0...; sweep17 + wrap_steady shots equal). Limit left:
rod taller than ~ the picture's width with the cursor on its top. User retried test 27: works (2026-12-03). Hand tests 26, 28-30 owed.

## Unmirror (2026-12-03, on `stickers`)

User (two rings, one a mirrored copy): place a design once on a model whose texture is mirrored. Told: impossible on the
model as it is (shared texels), possible by changing it; user: "Yes, build it" + export the changed model. Built by the
main session (no workflow): import option Unmirror (copy sets `<set>_copy<k>`, UVs unchanged, max 8 per set), export
option Model (.obj + .mtl), plan docs/plans/UNMIRROR_PLAN.md, ARCHITECTURE 6.1b / 7.4 "Model". Commit 8bd3628, pushed
(2,091 / 1 WA20 / 125, clippy 0; scenarios unmirror, smoke, import, import_nouv, export_run, export_zip, export_selected ok).
Hand test 31: models t31_* + exe wte_unmirror.exe (SHA-256 416B0203...) in the _stk worktree's target\wraplockin\.
Hand tests 26, 28-31 owed; no tag / merge.
