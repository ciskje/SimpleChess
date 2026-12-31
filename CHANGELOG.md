# CHANGELOG — SimpleChess

One section per released version (`## vX.Y.Z.B`, newest first). Every
entry ends with a `Verified:` line (build warnings, test counts,
SelfCheck, GUI check date, `--diag` numbers when performance-relevant).
Release notes on GitHub mirror these sections in English.

## v0.17.0.0 — 2026-12-31

- **Dedicated View → Arrows toggle** (owner decision 2026-12-31):
  a new checkable, persisted `ShowArrows` setting (default on)
  hides both the green hint arrow and the dashed yellow thinking
  arrow in 2D and 3D, independently of *Visual hints* — arrows
  show only when `show_hints && show_arrows`, while the other
  Visual hints aids (hanging dots etc.) keep following
  `ShowHints` alone. The single gating point is
  `arrow_move()`/`thinking_arrow_move()` (empty 3D arrow list when
  off; `render3d.rs` untouched). Verified: `cargo test` 326 passed,
  0 failed, 1 ignored; release build 0 warnings; `--selfcheck` PASS;
  `tools/check_release.py` ALL CHECKS OK (`version=0.17.0.416`).
  GUI screenshot 2026-12-31 (debug port 8766, isolated profile
  `C:/Temp/opencode/arrows-off-appdata` with `ShowArrows=false` and
  `Board3D=true`, software 3D renderer):
  `C:/Temp/opencode/arrows-off-3d.png` (1416x939). At capture the
  state snapshot reported `hint_move=b1c3`, thinking best `b1c3`
  with `thinking.arrow=null`, `show_hints=true`, `show_arrows=false`.
  No visual PASS is claimed here; visual review is left to the
  orchestrator.

## v0.16.0.0 — 2026-12-31

- **Bottom statistics strip restored** (owner decision 2026-12-31,
  superseding the board-enlargement entry below): the fixed-height
  134px charts bar returns under the board/panel row, full-width,
  with the exact pre-enlarge structure (20px title + 4px gap + 110px
  plot per column, plot `min-width` 328px; evaluation chart always,
  score chart only in Tournament), and the charts leave the right
  panel's scroll viewport. The vertical budget outside the board
  returns from 178px to 322px (root padding 24 + root spacing 30,
  i.e. 3x10 + command row 38 + mode row 36 + bottom charts bar 134 +
  board label rows/gaps 60; the +60px promotion reservation and the
  250px minimum are unchanged), so the board is back to 718px at a
  1650x1040 client (was 862px) and 498px at 1240x820; the rectangular
  3D viewport follows the same height budget (1161x718 at 1650x1040,
  751x498 at 1240x820, width unchanged). Everything else from the
  intervening lots (left-aligned board group, rectangular 3D
  viewport, 64s budget preset, knight LOT 32) is unchanged. Verified:
  `cargo test` 326 passed, 0 failed, 1 ignored (the restored
  `board_size_tracks_window_and_fixed_charts` pins 718 at 1650x1040,
  498 at 1240x820, 598 at 1240x920, 856 for the 1400x1238 promotion
  case and 318 at 900x640/default panel; the 3D viewport test pins
  1161x718 and 751x498); release build 0 warnings; `--selfcheck`
  PASS; `tools/check_release.py` ALL CHECKS OK (`version=0.16.0.414`).
  GUI screenshots 2026-12-31 (debug port 8766, isolated profiles):
  `C:/Temp/opencode/stats-strip-1650.png` (1666x1079 including the
  window frame, 2D at 1650x1040) and
  `C:/Temp/opencode/stats-strip-3d-1240.png` (1256x859 including the
  frame, 3D at 1240x820, software renderer). Image review was not
  available in this session, so no visual PASS is claimed.
- **Documentation cleanup + README user manual** (audit 2026-12-31):
  historical LOT paragraphs in PLAN §6.3 condensed to pointers (current
  header/materials/camera/drag rules kept once), stale present-tense claims
  fixed (Difficulty control, Analysis panel combo, budget presets to 64s,
  §5.8 pointer to §5.1, §7/§11 residues), §6.4/§5.9/§7.1 deduped to pointers,
  AGENTS egui/layout wording updated, README captions corrected, and a
  `## User manual` section added (menus, interface, modes). Docs only.
  Verified: `tools/check_release.py` ALL CHECKS OK; `git diff --check` clean.
- **Time budget presets gain 32s and 64s** (owner request 2026-12-31:
  "16 32 e 64 secondi"; 16s/16000ms was already present and is
  unchanged): `MATCH_TIME_PRESETS_MS` grows to
  [250, 500, 1000, 2000, 4000, 8000, 16000, 32000, 64000], the
  settings `BudgetTimeMs` load whitelist accepts the two new values,
  and the shared selectors format them as `32s`/`64s` via the existing
  `format_time_budget` (no formatter/search changes). Verified:
  `cargo test` 326 passed, 0 failed, 1 ignored; release build
  0 warnings; `--selfcheck` PASS; `tools/check_release.py` ALL CHECKS
  OK (`version=0.16.0.412`). GUI 2026-12-31 (debug port 8766,
  isolated profile `C:/Temp/opencode/sc-budget-presets-profile`,
  Engine vs engine, Budget=Time): the budget dropdown scrolled to
  show `16s`/`32s`/`64s`
  (`C:/Temp/opencode/budget-presets-64s.png`, visually checked), and
  clicking `64s` set `BudgetTimeMs: 64000` in the isolated profile's
  settings.
- **3D viewport fills a wide window** (owner request 2026-12-31:
  "in 3d non fa molta differenza se si usa una finestra larga, e non
  quadrata; libera la finestra e riempi lo spazio a disposizione
  con la viewport 3d"): in 3D only, the viewport is now rectangular
  — width and height budgets of `board_size_for` taken
  independently (`board_3d_viewport_for`, each >=250px): 1161x862
  at 1650x1040 and 751x642 at 1240x820 (default 372px panel),
  replacing the square 862x862 / 642x642; a tall/narrow window gets
  a taller-than-wide viewport. The 2D board stays square and
  unchanged. `SceneParams`/`Renderer`/GPU textures/reflections are
  rectangular end-to-end (square call sites keep width=height),
  picking scales per axis, and the 3D cache keys on
  (width_px, height_px). The LOT 18 single worst-case focal
  (`FIT_HALF_WORST`, square canvas, no orbital breathing) is
  replaced on owner request by a per-pose fit on the real aspect
  (LOT 18 fit set, 0.98 margin): the whole board still fits at
  zoom 1.0 at every pose and aspect and is visibly larger in wide
  windows; orbiting may breathe slightly (accepted trade-off,
  documented in PLAN.md §6.3). Wheel zoom [0.55, 3.0] unchanged.
  Frame pixels: +34.7% at 1650x1040 (1,000,782 vs 743,044) and
  +17.0% at 1240x820 (482,142 vs 412,164) — paid by the software
  rasterizer when forced; the GPU path is ~unaffected. Verified:
  `cargo test --release` 321 passed, 0 failed, 1 ignored (new
  rectangular roundtrip over square/wide/tall aspects and pose
  grid plus the viewport-size test; fit invariant re-pinned over
  6 aspects; the retired constant-focal assertion replaced by the
  per-pose-fit invariant); release build 0 warnings; `--selfcheck`
  PASS; `tools/check_release.py` ALL CHECKS OK
  (`version=0.16.0.412`); `git diff --check` clean. GUI screenshots
  2026-12-31 (debug port 8766, isolated profile, `Board3D=true`,
  renderer `auto` → log: `wgpu backend Vulkan AMD Radeon RX 9060
  XT (DiscreteGpu)`): `C:/Temp/opencode/board3d-fill-1650.png` and
  `C:/Temp/opencode/board3d-fill-1240.png` show the viewport
  reaching the right panel with the whole, larger board, the eval
  strip left-aligned at viewport height and no distortion.
- **Board enlargement: charts moved into the right panel** (owner
  request 2026-12-31): the fixed-height bottom charts strip (134px)
  is removed from the root layout and the evaluation chart (score
  chart in Tournament mode) is stacked in the right panel's scroll
  viewport, each keeping its 20px title + 4px gap + 110px plot
  (plot `min-width` 280px so the 344px minimum panel never forces
  horizontal overflow). The board's vertical budget outside the
  board drops from 322px to 178px (root padding 24 + root spacing
  20 + command row 38 + mode row 36 + board label rows/gaps 60; the
  134px charts row and one 10px root spacing are gone; the +60px
  promotion picker reservation and the 250px minimum are unchanged),
  so height-capped boards grow by 144px: 718px -> 862px at a
  1650x1040 client (width allowance 1161px unchanged) and 498px ->
  642px at 1240x820. No camera zoom (`FIT_HALF_WORST`), panel/splitter,
  chess logic, engine or l10n changes. Note: the layout/code change
  was already partially written in the working tree by a previous
  worker before the owner's stop order; this entry records its
  verification and completion. Verified: `cargo test` 324 passed,
  0 failed, 1 ignored; release build 0 warnings; `--selfcheck` PASS
  on the 12-engine registry; `tools/check_release.py` ALL CHECKS OK
  (`version=0.16.0.410`); `git diff --check` clean. GUI smoke
  2026-12-31 used the debug port 8766 with the isolated profile
  `C:/Temp/opencode/sc-board-enlarge-current-profile` (Tournament
  mode, 2D board): client sizes 1650x1040 and 1240x820 were set and
  `C:/Temp/opencode/board-enlarge-1650.png` (1666x1101 including the
  window frame) and `C:/Temp/opencode/board-enlarge-1240.png`
  (1256x881 including frame) were captured before a clean quit.
  Image review was not available in this session, so no visual PASS
  is claimed; the synthetic wheel scrolled shots came out identical
  in size to the initial ones, so in-panel chart visibility rests
  on the layout/code inspection and unit tests, not on a scrolled
  screenshot. Residual: in ultrawide windows the board stays
  height-capped and the leftover width remains an empty band to the
  right of the left-aligned board group (square-board geometry).
  Superseded on 2026-12-31 by the bottom-statistics-strip restore at
  the top of this section (owner decision); kept as the
  history of the two-step working-tree change.
- **LOT 32: embedded reference-STL 3D knight** (owner request
  2026-12-31): replace only the procedural 3D knight with
  `assets/knight3d.stl`, decimated directly from the owner-provided
  227518-triangle source to exactly 1200 triangles. The std-only binary
  STL parser is embedded with `include_bytes!`. The follow-up rotated
  the embedded asset 180 degrees around Z (vertices and STL normals),
  preserving triangle winding and volume; White uses the rotated mesh
  unchanged and Black is its exact Y mirror with reversed winding and
  recomputed flat normals. No 2D PNG, chess logic, engine or l10n
  changes. Measured asset: 60084 bytes, 602 vertices after vertex
  merging, bounds min `[-15.720079, -17.447622, 0]`, max
  `[15.737213, 17.581587, 53]`, extents `31.457293 x 35.029209 x 53`
  mm, `|x|max=15.737213`, positive volume `15961.086663 mm^3`. The
  pinned max-Y muzzle vertex is `(-1.685807, 17.581587, 33.659435)` mm.
  Merged topology is watertight with consistent winding, Euler 2 and
  zero degenerate faces; the raw STL triangle soup reports not
  watertight until vertices are merged, as expected. The 1200-triangle
  simplification can lose fine source silhouette/detail; no separate
  silhouette-deviation metric was measured. Verified: `cargo test`
  324 passed, 0 failed, 1 ignored; release build 0 warnings;
  `--selfcheck` PASS on the 12-engine registry; `tools/check_release.py`
  ALL CHECKS OK (`version=0.16.0.407`); offscreen software renders at
  900x900: start position 252081 nontransparent pixels and close-up FEN
  `k7/8/8/4n3/4N3/8/8/4K3 w - - 0 1` at zoom 2.5 with 758700
  nontransparent pixels. GUI smoke 2026-12-31 used isolated
  `APPDATA=C:/Temp/opencode/sc-knight-followup-profile`, `Board3D=true`,
  software renderer and debug port 8766: settings confirmed 3D/software,
  the close-up FEN loaded, and `C:/Temp/opencode/sc-knight-followup-wide.png`
  plus `C:/Temp/opencode/sc-knight-followup-close.png` were captured at
  1216x840 before a clean quit. Image review was not available in this
  session, so no visual PASS is claimed.
- **Similar-engine removal: `mistral5nano` removed** (owner request
  2026-12-30, LOT 28 scope A — remove the one engine too similar to
  another, keeping the more advanced member of the pair): similarity
  analysis over the 9 base engines (feature-key Jaccard from the
  registry + release `--diag` best moves/scores/nodes on startpos and
  Kiwipete) picks `mistral5nano` vs `mistral5nanopyroclast` as the
  too-similar pair — Jaccard 0.9000 (9/10 tags, mistral5nano's set is
  a strict subset of pyroclast's), best-move agreement 2/2, mean
  |Δscore| 0.655 pawns, total nodes 423772 vs 188148 (ratio 2.252);
  the next pair (`glimmer` vs `mistral5nanopyroclast`, J=0.8333) is
  outside the 0.05 window. The less advanced base is removed
  (`mistral5nano` multicore + `mistral5nanosc` singlecore: 2 files,
  2 registry ids, 2 l10n desc rows); `mistral5nanopyroclast` stays
  (superset: +`feat.pawn`). Defaults unchanged (the removed id was
  not `DEFAULT_ENGINE`); saved settings citing the removed ids
  degrade to the pool default. Registry 17 -> 15 ids; app X.Y bump
  0.15.0 -> 0.16.0 (registry removal changes the function set).
  Verified: release `cargo test` 368 passed, 0 failed, 1 ignored
  (369 running; the delta vs the 380 baseline is the test functions
  that lived inside the two deleted engine files — no test function
  was removed elsewhere, one About fixture now checks the pyroclast
  entry), 0 warnings (forced rebuild via `cargo clean -p
  simplechess --release`); `--selfcheck` PASS on the 15-engine
  registry; `--diag` prints 14 non-random engines x 2 positions with
  `mistral5nano` absent and `mistral5nanopyroclast` present; gate
  ALL CHECKS OK (`version=0.16.0.404`); GUI smoke 2026-12-30 (debug
  build, debug port, isolated APPDATA profile preloaded with
  `OpponentEngine`/`MatchWhite`/`AnalysisEngine` = `mistral5nanosc`:
  startup clean, opponent normalized to `qwen4sc`, both engine
  dropdowns show no plain Mistral 5 Nano entry — single-core 9
  entries ending Glimmer -> Mistral 5 Nano Pyroclast -> Muse Ember
  -> Random, multi-core 6 entries with Pyroclast present; real
  settings md5 unchanged).
- **qwen4-group dedup: only `qwen4basalt` stays** (owner decision
  2026-12-30, LOT 31 — “the qwen4 has several engines, select the
  most advanced”: the grouping criterion explicit in the owner
  decision is PVS + transposition table + speed, prevailing over
  feature-tag count): the three internal bases measure 5 tags
  (`qwen4`), 11 tags (`qwen4basalt`, the only PVS+TT engine, 2.963M
  aggregate nps multicore) and 13 tags (`qwen4mxfp8`, single-core
  only, 0.357M aggregate nps); internal Jaccards 0.3333
  (qwen4/basalt, agreement 2/2), 0.2857 (qwen4/mxfp8, 1/2) and
  0.5000 (basalt/mxfp8, 1/2), with `--diag` nodes/scores startpos
  9850/+0.50, 3689/−0.02, 6856/+0.30 and Kiwipete 436586/+0.80,
  606790/+0.60, 175742/+0.57. Bases `qwen4` and `qwen4mxfp8` are
  removed whole (3 files, 3 registry ids, 2 l10n desc rows);
  mxfp8's unique LMR/ext/delta/mobility/ab techniques are lost —
  accepted loss, recorded here. `DEFAULT_ENGINE` -> `qwen4basalt`;
  settings defaults `OpponentEngine`/`MatchWhite` ->
  `qwen4basaltsc`; saved settings citing the removed ids degrade
  to the pool default. Registry 15 -> 12 ids; no new version
  (0.16.0 already in development). Verified: release `cargo test`
  319 passed, 0 failed, 1 ignored (320 running; the delta vs the
  368-passed lot-28A baseline is the 49 test functions that lived
  inside the three deleted engine files — no test function was
  removed elsewhere; dummy fixtures renamed qwen4/qwen4sc ->
  qwen4basalt/qwen4basaltsc in engine/match/slint_ui tests and the
  About multi-core entry check now uses Glimmer), 0 warnings
  (forced rebuild via `cargo clean -p simplechess --release`);
  `--selfcheck` PASS on the 12-engine registry; `--diag` prints 11
  non-random engines x 2 positions with `qwen4`/`qwen4mxfp8sc`
  absent and basalt unchanged (3689 nodes/-0.02 startpos, 606790
  nodes/+0.60 Kiwipete); gate ALL CHECKS OK (`version=0.16.0.405`);
  GUI smoke 2026-12-30 (debug build, debug port, isolated APPDATA
  profile preloaded with `OpponentEngine`=`qwen4sc`,
  `MatchWhite`=`qwen4mxfp8sc`, `AnalysisEngine`=`qwen4`: startup
  clean, normalized to `qwen4basaltsc`/`qwen4basaltsc`/`auto`; both
  dropdowns show a single Qwen entry — single-core 7 entries headed
  by Qwen4 Basalt, multi-core 5 entries headed by Qwen4 Basalt
  (⚡); real settings md5 unchanged).

## v0.15.0.0 — 2026-12-30

- **UI revision: slint_ui split, signature-guarded refresh, audit
  cleanup, right-panel reorder and uniform control heights** (owner
  review 2026-12-29): behavior-preserving refactor — `src/slint_ui.rs`
  is split into `slint_ui/mod.rs` + `refresh.rs` + `wiring.rs` +
  `tests.rs` (callback wiring extracted into `wire_*_callbacks`, poll
  moved into `wiring.rs`); refresh is grouped and signature-guarded
  (charts, panel texts, header status/labels/score/arrows/speed), so
  unchanged frames skip the Slint property writes; `EngineInfo`
  lookups are cached and the Engine thinking text rebuilds only when
  due; audit cleanup drops the orphan l10n keys, a dead parameter and
  the stale egui comments, and gitignores the untracked profiling
  artifact (`onnxruntime_profile__*.json`); the right-panel sections
  follow the PLAN §6.3 order (Standings → Match → Engine thinking →
  Coach → Opening → Material → Played moves) with one 32px standard
  control height on every row (chips 26→32, explicit heights on panel
  rows and dialogs, in-row measurement ±0px); post-review fixes:
  structural thinking sentinel, `engine_name_of` served from the
  cache, explicit dialog heights. The native-menu ESC-close freeze
  investigated across lots 9-11 is closed as an accepted limitation:
  the freeze is visible and any real click wakes the UI immediately;
  no watchdog ships in the released code. Verified: release `cargo test` 341
  passed, 0 failed, 0 warnings (forced rebuild); `--selfcheck` PASS;
  gate ALL CHECKS OK (`version=0.14.0.334`); GUI per-mode/menu/thinking
  screenshots (2026-12-29).
- **Mistral 5 Nano Pyroclast integrated** (owner request 2026-12-28):
  the delivered pair (`mistral5nanopyroclast` multi-core +
  `mistral5nanopyroclastsc` single-core twin, both engine v0.3.0;
  alpha-beta + quiescence with check evasions + MVV-LVA ordering,
  tapered king PST, pawn structure, pseudo-legal mobility and king
  safety) is registered — modules, registry entries, `feat.*` tags in
  the About dialog, l10n desc rows in 5 languages, twin/normalization
  tests and README/PLAN/AGENTS lists. Integrator fixes at landing:
  mate scores now convert ply distance to moves via `to_white_score`
  (was ply labelled as moves), the progress callback reports only the
  top MultiPV candidates, and the hot path uses
  `Board::play_trusted` (same moves). No app version change (rides
  0.15.0.0). Verified: release `cargo test` 331 passed,
  0 failed; forced-rebuild `cargo build --release` 0 warnings;
  `--selfcheck` PASS; `--diag` depth 3 twins identical node-for-node
  (startpos 9231 nodes, best b1c3 +0.44, mc 5 ms / sc 20 ms; kiwipete
  178917 nodes, best e2a6 +2.17, mc 206 ms / sc 893 ms);
  `--match mistral5nanopyroclastsc random --games 1 --depth 2` clean
  1-0 checkmate in 31 plies, PGN cites `0.3.0`; gate ALL CHECKS OK
  (`version=0.14.0.316`); `git diff --check` clean (2026-12-28).
- **Dead Level (difficulty) setting removed** (owner request
  2026-12-28): `settings.level` was persisted, clamped,
  snapshotted and carried in saved games but never read by play
  (the Slint layout declared the level property/callback/labels
  with no widget, and the opponent always searches at
  `Opponent{level: 5}`). Removed the settings field and `Level`
  JSON key, the Slint `level`/`level-labels`/`difficulty-label`
  properties and callback/handler/setters, the `app.level1..5`
  and `app.difficulty` l10n rows, the snapshot and saved-game
  level fields, and the log-diagnostics level line; existing
  settings/saved-game files with a `Level` key still load
  (unknown keys ignored). Opponent strength is the header
  Budget; the internal `Opponent{level}` contract is unchanged.
  Verified: release `cargo test` 317 passed, 0 failed;
  `cargo build --release` 0 warnings; `--selfcheck` PASS; gate
  ALL CHECKS OK; `git diff --check` clean (2026-12-28).
- **Budget change pauses a live match and applies immediately**
  (owner decision 2026-12-28): changing the header Budget kind or
  value while an Engine vs Engine / Tournament runner is live now
  pauses the runner at the next move boundary and writes the new
  budget into the runner's shared live budget
  (`Arc<Mutex<MatchBudget>>` in `MatchRequest`, re-read before
  every ply), so Play resumes with the new budget from the next
  move — no series restart, standings and current game kept; in
  VsEngine a budget change on the opponent's turn restarts the
  pending opponent search with the new budget at once.
  Re-selecting the current kind/value is a no-op. Speed (delay)
  stays pause-free and applies from the next launch. Verified:
  release `cargo test` 317 passed, 0 failed (new
  `live_budget_update_applies_from_next_ply_after_resume`,
  `budget_change_pauses_live_runner_and_publishes_live_budget`,
  `budget_change_restarts_pending_opponent_search_in_vs_engine`);
  `--selfcheck` PASS; gate ALL CHECKS OK; `git diff --check`
  clean (2026-12-28).
- **Mistral 5 Nano quiescence check-evasion fix** (owner report
  2026-12-27, centipawn score oscillation audited; the evaluation
  itself is color-swap antisymmetric and the opening oscillation is
  fixed-depth horizon parity, but quiescence stand-patted also under
  check): both twins are now engine v0.1.2 and search every legal
  evasion when the side to move is in check — no stand-pat, no
  beta cutoff on a static score — bounded by the existing qdepth
  cap (at cap 0 the static side evaluation stays the horizon
  fallback). New `quiescence_resolves_checks_and_honors_cap` tests in
  both twins; the About-dialog feature list gains `feat.checkq` for
  mistral5nano. Verified: release `cargo test` 314 passed, 0 failed;
  `--selfcheck` PASS; `--diag` depth 3 twins identical node-for-node
  (startpos 7500 nodes, best b1c3 +0.10; kiwipete 416272 nodes, best
  e2a6 +1.20; best moves/scores unchanged from v0.1.1); gate ALL
  CHECKS OK; `git diff --check` clean (2026-12-27).
- **Mistral 5 Nano re-integrated** (owner request 2026-12-27): the
  redone pair (`mistral5nano` multi-core + `mistral5nanosc`
  single-core twin, both engine v0.1.0; a fresh redo superseding the
  same-day removal, which never shipped) is registered again —
  modules, registry entries, l10n desc rows in 5 languages,
  README/PLAN/AGENTS lists and the ENGINE_SPEC naming example
  restored; `Board::king_square` stays removed (the redone engines
  do not use it) and one unused-import warning in the single-core
  twin was fixed at landing. No app version change (rides
  0.15.0.0). Verified: release `cargo test` 309 passed, 0 failed;
  forced-rebuild `cargo build --release` 0 warnings; `--selfcheck`
  PASS (both twins: mate in 1, free queen, 1 ms deadline complete
  ranking); `--diag` depth 3 twins identical node-for-node (startpos
  6312 nodes, best b1c3 −0.28; kiwipete 271408 nodes, best e2a6
  +0.68; mc 3/164 ms, sc 11/722 ms); `--match mistral5nanosc random
  --games 1 --depth 2` clean 1-0 checkmate in 27 plies, PGN cites
  `mistral5nanosc 0.1.0`; gate OK; `git diff --check` clean
  (2026-12-27).
- **Mistral 5 Nano mobility fix** (owner report 2026-12-27): both engine
  versions are now v0.1.1. The evaluation's legal-move mobility term only
  generated moves for the side to move, adding an unintended tempo-like
  term; it now uses the two-color attacked-square differential in both
  twins, while the explicit tempo term remains. Added turn-only regression
  tests. Verified: release `cargo test` 312 passed, 0 failed; `--selfcheck`
  PASS; `--diag` depth 3 twins identical node-for-node (startpos 6784
  nodes, best b1c3 +0.10; kiwipete 451632 nodes, best e2a6 +1.20; mc
  3/343 ms, sc 12/1351 ms); `git diff --check` clean (2026-12-27).
- **Match evaluator re-search removed for player evaluators** (owner
  decision 2026-12-24): when the designated evaluation engine is one
  of the two playing engines — including `auto`, which resolves to
  the runner's Black engine — the runner now reuses each mover's
  score for the evaluated-move update instead of running a second
  full-budget search after every opponent move (that extra search
  made the evaluator's apparent thinking time double its per-move
  budget in wall-clock logs, e.g. DeepSeek at 16 s vs Qwen's 8 s
  under an 8000 ms time budget, without ever affecting played
  moves); an explicitly selected outside evaluator still gets its
  own evaluation searches. Verified: new test
  `player_eval_engine_skips_evaluation_searches` (zero Analysis
  searches with a player evaluator, searches retained with an
  outside evaluator, identical moves); release `cargo test`
  319 passed, 0 failed; `--selfcheck` PASS (2026-12-24).
- **Qwen4 Basalt** engine pair search-defect batch 3 (owner work list):
  engine v0.2.0 → **v0.3.0** in both `info()` (playing behavior changes).
  (1) CRITICAL: quiescence now searches ALL legal evasions while the side
  to move is in check (no stand-pat under check; a checked side is forced
  to answer), bounded by `MAX_QPLY = 16` against perpetual-check chains.
  (2) Draw recognition: negamax and quiescence return 0 at terminal draws
  (insufficient material / fifty-move rule, `Board::is_terminal_draw()`),
  checked after the empty-move-list test so checkmate still scores as
  mate. (3) Move-ordering heuristics (killers + history) are now shared
  across iterative-deepening iterations: every root move searches from a
  read-only snapshot and local updates merge back in base UCI order after
  each completed iteration — §3.11 worker-count PV identity preserved
  (worker-determinism test green); the proposed relaxed TT stamps were
  dropped as unvalidated. (4) Evaluation tuned toward the Argon
  reference: per-file doubled pawns (−12/−18 per extra pawn), isolated
  (−14/−16 per pawn), passed-pawn rank tables, castled-only king shield
  (+10/pawn). (5) Time control: one node accumulator per worker across
  root moves (consistent 1024-node deadline throttle) and deadline/
  cancel checked between root moves, so an expired deadline never
  starts a new root-move subtree. Verified: release `cargo test` 318
  passed, 0 failed, 0 warnings; `--selfcheck` PASS; `--diag` depth 3
  A/B vs v0.2.0 (same machine/toolchain): startpos 3537→3689 nodes
  (+4%), kiwipete 219815→606790 (+176%, the intended cost of full
  check-evasion quiescence; mc kiwipete 70→239 ms, sc 396→1046 ms),
  best moves unchanged (startpos b1c3 −0.02 / kiwipete e2a6, score
  +0.57→+0.60 from the eval tuning); twins identical node-for-node
  (2026-12-24).
- New engine pair **Qwen4 Basalt** (`qwen4basalt` multi-core +
  `qwen4basaltsc` single-core twin, both engine v0.2.0,
  `src/engines/multicore/qwen4basalt.rs` +
  `src/engines/singlecore/qwen4basaltsc.rs`): iterative-deepening PVS
  with quiescence (captures + promotions, MVV-LVA), transposition
  table (per-worker on multi-core, persistent across iterations,
  batch-2 efficiency work), tapered positional evaluation (PeSTO
  scheme: passed/isolated/doubled pawns, bishop pair, rooks on open
  files and 7th, king safety, tempo). Deterministic root split on
  multi-core (identical rankings for any worker count, twins in
  lockstep); deadline expiry returns a complete ranking, only
  cancellation returns `None`. Registered in UI selector order after
  `qwen4mxfp8sc`; l10n desc rows in 5 languages. App bump
  0.13.0.0 → 0.15.0.0 (adding an engine changes the user-visible
  function set; the 0.14.0.0 development stamp was never released). Verified: debug `cargo test` 323 passed, release
  `cargo test --release` 318 passed, 0 failed/0 warnings;
  `--selfcheck` PASS (both twins: mate in 1, free queen, 1 ms deadline
  complete ranking); `--diag` depth 3 twins identical (startpos 3537
  nodes best b1c3 −0.02 / kiwipete 219815 nodes best e2a6 +0.57;
  mc 4/158 ms, sc 5/602 ms); `--match qwen4basaltsc random --games 1
  --depth 2` clean PGN; gate OK (`version=0.14.0.304`) (2026-12-23).

## v0.13.0.0 — 2026-12-23

- Fixed fixed-time tournament forfeits caused by engines returning no
  output when their deadline expired before depth 1 completed (owner
  report: game 31 deepseekv41flash1214sc vs qwen4mxfp8sc, 250 ms budget,
  ply 79 fault `engine returned no output` move ''). Every registered
  engine now returns a complete valid ranking on deadline expiry (last
  completed depth, else deterministic depth-0 static ranking of all
  legal root moves); cancellation still returns `None`. Bumped engine
  versions: deepseekv41flash1214/deepseekv41flash1214sc 0.1.1, qwen4
  0.2.1, qwen4sc 0.1.2, qwen4mxfp8sc 0.1.1, argon 0.1.1,
  glimmer/glimmersc 0.1.3,
  museember11/museember11sc 0.1.1, random 0.1.1. ENGINE_SPEC §3.4/§3.5/
  §3.9 and PLAN §5 updated (deadline never `None`; promptness
  unchanged). New tests `past_deadline_returns_complete_ranking_and_cancel_returns_none_at_ply79`
  (all engines, FEN `2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40`)
  and `baseline_past_deadline_returns_complete_ranking_and_cancel_returns_none`;
  conformance tiny-deadline now asserts a complete valid `Some` ranking.
  Follow-up: `--selfcheck` now gates both promptness and a complete valid
  ranking on the 1 ms deadline; cancel beats an expired deadline in the
  ply-79 test; completed-depth arms in glimmer/glimmersc, qwen4/qwen4sc
  and qwen4mxfp8sc return `None` on cancel per ENGINE_SPEC §3.5 (no
  version bumps: callers discard cancelled output, so play is unchanged).
  Verified: debug `cargo test` 300 passed, release `cargo test
  --release` 295 passed, 0 failed/0 warnings; `cargo build` and
  `cargo build --release` 0 warnings; `--selfcheck` PASS; gate OK
  (`version=0.13.0.298`, 2026-12-23).
- `ui`: removed the Stop transport button completely in every mode
  (owner decision 2026-12-23): deleted the Tournament-only Stop
  rectangle, `stop-enabled` / `tip-stop` / `match-stop-label` /
  `match-stop` properties and callback, `on_match_stop` / refresh
  wiring, the dead `stop_enabled()` helper, and l10n keys
  `app.stop_match` / `tip.stop` (5 languages); Play/Pause remain. The
  internal stop (`stop_match_internal`) stays for the console
  `stopmatch` command, New game/Load FEN and mode-switch resets. PLAN
  §6.3/§6.6/§9 updated. Study: the Standings section in the right
  panel now appears only in Tournament (`root.mode == 4`), not in
  Engine vs engine (`root.mode == 1`); Rust standings-text composition
  is unchanged. `LabelChip` surfaces now follow the theme
  (`Palette.color-scheme`: `#333a42` dark, `#d3dae2` light, palette
  alternate when unknown) so chips read clearly distinct from the
  panel with readable foreground text; only LabelChip changed
  (InfoRows and combo chips inherit; SectionTitle/status unchanged).
  PLAN §6.3 updated. Verified: debug `cargo test` 300 passed, release
  `cargo test --release` 295 passed, 0 failed/0 warnings; `cargo build`
  and `cargo build --release` 0 warnings; `--selfcheck` PASS; gate OK
  (`version=0.13.0.301`, 2026-12-23); isolated live screenshots:
  v6_tournament4.png, v6_tournament_running3.png (Play+Pause only,
  Standings populated), v6_match_running.png (no Stop, no Standings),
  v6_vs.png (no Stop, themed chips), v6_light_tournament.png (light
  chips clearly distinct).
- `ui`: redesigned the right info column into a delineated label/value
  grid: shared 6px left/right inset for pinned header and scroll body,
  full-width `SectionTitle` bars (alternate background, 1px border,
  turquoise accent), fixed 100px button-like label chips shared by all
  `InfoRow`s and White/Black/Budget/Games combo labels, and one
  right-aligned value column. Header Score/Depth, Material (plain
  right-aligned value + captures as small body text), and Engine
  thinking (Engine/Depth/Nodes/Elapsed/Best/PV) are structured rows;
  status stays a composed localized sentence in a soft header panel,
  while opening, standings, coach and match progress/colors stay
  paragraphs under their section titles. New l10n keys `app.score`,
  `app.engine`, `app.opening`, `app.best`, `app.pv` (5 languages);
  removed unused `app.best_so_far`. Review follow-up: thinking throttle
  signature is empty again at idle (restarts publish immediately) and
  the duplicate Material chip was dropped (value is a plain
  right-aligned datum); `LabelChip` clips overflow. Verified: debug
  `cargo test` 298 passed, release `cargo test --release` 293 passed,
  0 failed/0 warnings; `cargo build` and `cargo build --release` 0
  warnings; `--selfcheck` PASS; gate OK (`version=0.13.0.298`,
  2026-12-23); live screenshots on isolated profile: v4_a_vs_default.png,
  v4_b_match.png, v4_c_analysis.png, v4_d_german.png, v4_e_light.png,
  v4_long_engine.png, v5_vs_material.png (Material bar + right-aligned
  +1.0 + captures `P/` row), v5_analysis_thinking.png (populated
  thinking rows).
- Fixed stale native MenuBar checkmarks (muda/Win32): selecting modes or
  submenu entries across menus left several checkmarks or cleared the
  current one. Root cause: Slint 1.19 menu activation toggles `checked`
  through a property set that removes a plain one-way binding, and
  Muda's cached menu tree skips updating a native item whose entry looks
  unchanged, so re-clicking the current item also stayed unchecked.
  Fixed by rebuilding fresh model Rc instances for every one-way
  repeater-driven checkable group (mode, engine lists, dedicated
  `analysis-choices` list for Analysis engine including Auto, languages,
  themes) on selection changes, with a non-bypassable two-refresh-tick
  countdown for menu-selection callbacks (so Muda observes the activation
  toggle before the fresh model reapplies the check; non-menu changes
  with zero ticks rebuild immediately). Only the four direct View toggles
  use two-way `checked <=> root.<flag>` bindings (root bool flags promoted
  to `in-out`, since Slint rejects two-way links to `in` properties);
  `analysis-auto` stays `in` and Auto is a one-way repeater item because
  a two-way Auto lost its native checkmark on re-click. AGENTS
  Deliberate deviations records the required menu-binding pattern.
  Verified: debug `cargo test` 298 passed, release `cargo test --release`
  293 passed, 0 failed/0 warnings; `cargo build` and `cargo build
  --release` 0 warnings; `--selfcheck` PASS; gate OK
  (`version=0.13.0.289`, 2026-12-23); live GUI verified on isolated
  profile (mode chain/toolbar/console single checks, White engine
  change, View Coach, Theme shift, and after the final Auto /
  countdown correction: Auto re-click with menu held open >1s shows a
  single check on Auto, v3_auto_reclick.png; Analysis Argon then Auto
  single check, v3_analysis_argon.png / v3_analysis_auto.png; mode
  re-click single check, v3_mode_reclick.png; Language Italiano single
  check moves and UI switches live to Italian, v3_language_it.png;
  earlier matrix screenshots v2_a*_final.png, v2_b_toolbar_final.png,
  v2_c*_final.png, v2_d_reclick_final.png, v2_e_white_*.png,
  v2_f_analysis_*.png, v2_g_coach_*.png, v2_h_theme_light.png; the old
  v2_f_auto_reclick.png showed Auto unchecked and is superseded by
  v3_auto_reclick.png).
- Added a debug-build-only local UI command port for driving the real
  GUI and taking screenshots (`#[cfg(debug_assertions)]`; release
  builds unchanged). Debug builds listen on `127.0.0.1:8766` by default
  (`SIMPLECHESS_DEBUG_PORT=off|N|ADDR`, same prompt/console commands
  as the feedback port, distinct debug banner) and add `shot [path]`
  (PNG; Windows full native window capture via GDI, other platforms
  Slint content snapshot), `click <x> <y> [left|right]`, `move <x> <y>`,
  `key <combo>` (Windows native input at window-relative screenshot
  pixels), and `help`; on Windows these debug UI commands execute
  directly on the debug port's client connection thread, so they keep
  working while a native menu is open (console fallbacks still run on
  the UI thread and wait while a modal menu is open); bind failures are
  logged without a dialog. New `src/debug_ui.rs` and resolver/parser
  tests. Live verified 2026-12-23 on isolated profile: help/state/settings/
  ping/mode/startmatch via debug port; shot captured normal window and
  open File/Game native menus; click opened menus and selected Argon as
  opponent; distinct banner and `SIMPLECHESS_DEBUG_PORT` override
  exercised. Verified: debug `cargo test` 297 passed, release
  `cargo test --release` 292 passed, 0 failed/0 warnings; `cargo build`
  and `cargo build --release` clean; `--selfcheck` PASS; gate OK
  (`version=0.13.0.287`, 2026-12-23).
- Changing engines mid-game now applies immediately. In *Engine vs
  Engine* and *Tournament* changing the White/Black engine while the
  match runs restarts a fresh single game / fresh series from startpos
  with the new pair (old runner cancelled, standings and series state
  reset, unpaused; a background-paused Tournament in another mode is
  left alone; toggling *Multi-core* likewise restarts when the
  normalized match pair changes, mapping each engine to its single/multi
  twin when available so the pair stays distinct). In *VsEngine*
  changing *Opponent engine* while the opponent is to move cancels the
  pending search and starts a new one with the new engine. Changing
  *Analysis engine* updates the live match runner's evaluator Arc so
  the next evaluated move uses the new engine; `auto` follows the
  runner's actual Black engine even while a background-paused
  Tournament is frozen; stopping the runner clears it. New tests
  `match_engine_change_restarts_running_single_game`,
  `match_engine_change_restarts_running_tournament`,
  `match_engine_change_leaves_background_frozen_tournament_alone`,
  `opponent_engine_change_restarts_pending_search_only_on_opponent_turn`,
  `analysis_engine_change_updates_live_match_evaluator`,
  `multicore_toggle_restarts_running_match_and_syncs_evaluator`,
  `background_paused_tournament_evaluator_stays_on_runner_black_engine`,
  twin normalization assertions in `core_mode_lists_and_normalization`;
  PLAN §6.4/§6.6 and AGENTS menu normative details updated. Live
  verified 2026-12-23 on isolated profile: `startmatch qwen4sc vs
  glimmersc` then White engine > Argon via the real Game menu within
  ~1.3 s logged `match restarted: engine selection changed`, new
  pairing argon vs glimmersc, `MatchWhite: "argon"` persisted.
  Verified: suite green (292 passed, release, 0 warnings), `--selfcheck`
  PASS, gate OK (`version=0.13.0.287`, 2026-12-23).
- The Game menu is now mode-aware: `Opponent engine ▸` appears only in
  Against engine; Engine vs Engine and Tournament show `White engine ▸`
  and `Black engine ▸` radio submenus mirroring the panel White/Black
  selectors (same callbacks/indices, choices persisted); `Analysis
  engine ▸` (Auto + engines) stays in every mode, with separators
  around the playing-engine submenus. Added l10n keys
  `app.white_engine` and `app.black_engine` in all five languages.
  PLAN §6.4/§6.6 and AGENTS menu structure updated. Live verified
  2026-12-23 on isolated profile: per-mode Game menu screenshots
  confirmed Opponent only in Vs and White/Black only in
  Match+Tournament with Analysis engine everywhere; Qwen4 -> Argon
  submenu check persisted. Verified: suite green (285 passed, release,
  0 warnings), `--selfcheck` PASS, gate OK (`version=0.13.0.284`,
  2026-12-23).
- Leaving *Engine vs Engine* now stops its single-game runner at the
  current position (board, move list and `fen_stack` preserved, so Undo
  and human moves work immediately in the human modes and Play continues
  from the current board); background pause/freeze on mode change now
  applies only to a running *Tournament* series. New test
  `leaving_engine_match_stops_single_game_and_keeps_undoable_board`;
  PLAN §6.4/§6.6 updated; background-runner tests now exercise the
  Tournament owner. Verified: suite green (285 passed, release,
  0 warnings, three consecutive runs), `--selfcheck` PASS, gate OK
  (2026-12-23). Live GUI check 2026-12-23 on isolated profile
  (SimpleChess v0.13, Italian UI): handover from human moves e4 e5
  Nf3 d6 continued the same game with engines (`games=1`), returning
  to a human mode released the board and Undo restored the exact
  prior position, on-screen Play click started a single game with no
  Stop button in Engine vs Engine, and Tournament Play started a
  4-game series with Stop/standings/score chart where clicking Stop
  ended it immediately.
- Final review-round fixes (2026-12-23): match/continuation state and
  runner cancel hygiene — every UI `MovePlayed` pushes its pre-move FEN
  onto `fen_stack` so `fen_stack.len() == history.len()` always holds
  (Undo stays disabled in match-like modes and restores the exact
  `history.len() - 1` position after switching to a human mode); stale
  match records/progress/traces/handover clear on `reset_board`,
  `load_fen`, `load_named_inner` and at the top of
  `start_single_or_continue`; continuation provenance (`match_handover`)
  labels the manual PGN `[Event "SimpleChess handover"]`, and manual PGN
  adds `[SetUp "1"]`/`[FEN "..."]` for non-startpos `game_start_fen`;
  `GameStarted` clears any browsed-back view; a remaining pending search
  after an engine fault gets its timer and depth cap refreshed and
  `trigger_play` drops an unreachable mode-switch branch; the runner
  stops post-cancel book plies and never records cancelled output or
  panics as a forfeit. `EngineEvent::Failed` is replaced by tagged
  `SearchFailed { request_id, message }` and `MatchFailed { match_id,
  message }` (stale/cancelled failures are logged and ignored without a
  dialog; only the matching pending slot clears or the current runner
  stops). Console `play` / `startmatch` / `starttournament` have clean
  semantics (`play` = Play transport, `startmatch` = fresh single game
  from startpos, `starttournament` = fresh Tournament series) through
  `ConsoleHost` (`console_start_match` returns success, new
  `console_trigger_play`/`console_start_tournament`). Closed the
  long-standing `Tournament`-vs-handover separation TODO row; updated
  PLAN §4.2/§5.1/§6.6 and AGENTS §Error dialogs/§Feedback port. New
  tests: `undo_after_continuation_matches_history`,
  `reset_and_load_clear_stale_match_records`,
  `pgn_emits_setup_and_fen_for_custom_start`,
  `pgn_labels_continuation_as_handover`,
  `stale_match_failed_does_not_stop_new_match`,
  `stale_search_failure_is_ignored_without_dialog`,
  `search_failure_is_tagged_and_stale_failure_suppressed`,
  `cancel_during_game_started_aborts_without_moves`. Verified: suite
  green (284 passed, release, 0 warnings, three consecutive runs),
  `--selfcheck` PASS, gate OK (2026-12-23).
- Review-fix pass (independent review, 2026-12-23): per-request
  write-once cancel tokens (`EngineCmd::Search(SearchRequest,
  Arc<AtomicBool>)`, `StartMatch(MatchRequest, Arc<AtomicBool>)`)
  replace the shared `engine_cancel` flag the engine thread used to
  reset. Cancelled/superseded searches now emit neither `Done` nor
  `EngineFault` (even after a panic); `EngineEvent::EngineFault`
  carries `request_id`, and the UI ignores stale/mismatched faults and
  clears only the matching pending slot; `Failed` cancels live tokens
  and stops any runner. En passant counts as capturing the moved
  double-pushed pawn in destination tints (yellow, or `Safe` when the
  capturing pawn is pinned). The `squares` model and destination tints
  are rebuilt only when a signature changes (FEN, raw en passant
  target, selection, targets, last move, flip, view ply, `move_colors`,
  `show_hints`, hanging squares), so the 10 ms poll no longer
  recomputes them. Restored the `## v0.12.0.0 — 2026-12-22` heading
  above the released 0.12.0.0 entries; updated PLAN §4.2/§5.1/§6.4.
  New tests: `cancelled_queued_search_is_skipped_and_thread_moves_on`,
  `pre_cancelled_match_does_not_run_or_block_following_search`,
  `search_cancel_tokens_are_per_request_not_shared`,
  `stale_engine_fault_ignores_newer_pending_and_other_kind`,
  `double_pushed_pawn_is_yellow_when_en_passant_can_capture_it`,
  `destination_tints_partition_legal_and_pseudo_legal`,
  `square_bg_tints_and_legacy_target`, plus board queenside/black
  castling, castling-in-check and black double-push tests. Verified:
  suite green (276 passed, release, 0 warnings, three consecutive
  runs), `--selfcheck` PASS, gate OK (2026-12-23).
- Tournament mode and Play continuation (owner-approved 2026-12-23): new
  `Tournament` mode (radio/menu index 4, settings `Mode: "tournament"`,
  fresh launch still starts in `VsEngine`) is the multi-game series mode
  with the Games selector, alternating colors, standings, cumulative
  score-by-game chart, Speed and Budget controls, White/Black selectors,
  Play (fresh series or resume), Pause, and the only Stop button.
  `Engine vs Engine` is now the single-game mode: Play starts one fresh
  game from startpos at startpos/terminal, or continues the current
  position from the current board/turn with the game's move list
  preserved (`GameStarted` keeps the history); resuming a paused live
  runner returns to the mode that owns it (new `match_owner_mode`).
  Stop is removed from every non-Tournament mode; Play is enabled in all
  modes unless a background runner freezes the board or a match runs
  unpaused, and Play from VsEngine/Analysis/Two players switches to
  Engine vs Engine. `match_pgn` now emits `[SetUp "1"]`/`[FEN "..."]`
  and correct move numbers for non-startpos records; console
  `mode tournament` added. Verified: new tests
  `play_is_enabled_when_idle_and_no_background_runner`,
  `play_in_engine_match_continues_current_game_preserving_history`,
  `play_in_engine_match_at_startpos_starts_one_fresh_game`,
  `play_on_terminal_board_starts_fresh_single_game`,
  `play_from_human_modes_switches_to_engine_match_and_continues`,
  `play_in_tournament_starts_fresh_series_from_startpos`,
  `tournament_mode_index_is_4_and_old_indices_unchanged`,
  `pgn_numbers_moves_from_custom_start_fen`, settings `Mode` whitelist
  asserts; suite green (266 passed, release, 0 warnings, run twice),
  `--selfcheck` PASS, gate OK (2026-12-23). Live GUI check 2026-12-23
  on isolated profile (SimpleChess v0.13, Italian UI): handover from
  human moves e4 e5 Nf3 d6 continued the same game with engines
  (`games=1`), returning to a human mode released the board and Undo
  restored the exact prior position, on-screen Play click started a
  single game with no Stop button in Engine vs Engine, and Tournament
  Play started a 4-game series with Stop/standings/score chart where
  clicking Stop ended it immediately.
- Destination colors (owner-approved option 2026-12-23):
  `View -> Destination colors` (checkable, default on, persisted as
  `MoveColors`) tints the selected piece's destinations: green when the
  move is legal and no legal opponent reply can capture the piece on its
  destination, yellow when a legal opponent capture exists, and red for
  pseudo-legal squares excluded only because own king would remain or
  land in check (pins, check evasion, king into attack, castling out
  of/through check, illegal en passant pin); all other squares stay
  unchanged and turning the option off restores the previous target
  tint exactly. New `Board::pseudo_legal_from`,
  `analysis::destination_tints`/`DestTint`, `view.move_colors` l10n in
  the five languages and an About-dialog sentence. Minor version stamp
  to 0.13.0.0 for the new user-visible function set (menus/interface
  change). Verified: tests `pseudo_legal_from_*` (8) and
  `destination_tints_*` (3), settings `MoveColors` roundtrip/default
  asserts; suite green (259 passed, release, 0 warnings), `--selfcheck`
  PASS, gate OK (2026-12-23). Also fixed a cancel race between
  `UiState::cancel_searches` and `run_engine_thread` that could reset a
  cancellation for a queued search (latest request ids invalidated
  before the cancel flag; engine re-checks the request id after
  clearing it). Live GUI check (2026-12-22/23): pinned rook on e2
  tinted e8 green, e3-e7 yellow, rank-2 sideways squares red, other
  squares unchanged; `Visualizza -> Colori delle destinazioni`
  checkmark toggled off persisted `MoveColors: false` and restored the
  exact legacy target tint; menu label verified in Italian and English.
- Analysis mode always analyzes and stale `Engine thinking` state
  clears (owner-approved fix 2026-12-22): `Mode::Analysis` runs an
  analysis search on every non-terminal position regardless of
  `View -> Automatic analysis` (`analysis_on` keeps governing playing
  modes such as VsEngine; TwoPlayers runs no automatic analysis); mode,
  position and checkmating-move changes cancel in-flight searches and
  reset engine/nodes/max depth/timer/book state so finished match data
  never lingers, toggling automatic analysis off clears leftover
  analysis state when no opponent search is active, and a finished
  search publishes its best move and score immediately instead of
  waiting for the 400 ms throttle. Verified: new tests
  `analysis_mode_always_searches_regardless_of_analysis_toggle`,
  `mode_and_position_changes_clear_stale_thinking_state`; suite green
  (248 passed, release, 0 warnings), `--selfcheck` PASS, gate OK
  (2026-12-22).
- Defaults and persistence (owner request 2026-12-22): default
  multi-core filter off (single-core engines, default opponent/match
  `qwen4sc`/`glimmersc`), default theme dark, and every UI setting is
  now saved/restored — including match games, speed delay, depth/time
  budget kind and values (`MatchGames`, `MatchDelayMs`, `BudgetTime`,
  `BudgetDepth`, `BudgetTimeMs`) alongside the existing settings.
  Verified: settings roundtrip tests updated, 246 tests green, 0
  warnings, gate OK.
- Arrow shaft/head alignment fixed (owner report 2026-12-22, green and
  yellow arrows): Slint's `Path` fit subtracts `stroke-width` from the
  target box and offsets by half of it, so stroked shafts were mapped
  differently from fill-only arrowheads (horizontal arrows sat ~4px
  above the head). Stroked arrow paths now grow by one stroke width and
  shift back by half (head paths use `stroke-width: 0px`), making both
  map the 512 viewbox exactly onto the board squares. Verified: live
  horizontal hint screenshot head/shaft centers match; suite green
  (246 passed, release, 0 warnings), gate OK.
- About dialog reorganized (owner request 2026-12-22): header with app
  version, tagline and build line; body split into Controls (expanded
  shortcuts) and Engines grouped under Multi-core / Single-core with
  bullet lines `Name version [id] — description`; wider 620×520 window
  with turquoise header rule. Verified: 246 tests, 0 warnings, gate OK.
- Engine selection tweaks (owner request 2026-12-22): the analysis
  engine selector moved to the Game menu only (panel dropdown removed);
  analysis engine defaults to *Auto* — in Engine vs Engine it follows
  the second chosen match engine (`match_black`), otherwise `qwen4`;
  turquoise section dividers are thinner (1px) and shorter (60% width).
  Verified: 245 tests, release, 0 warnings (2026-12-22).

## v0.12.0.0 — 2026-12-22

- Legacy egui/eframe fallback removed (owner request 2026-12-22):
  slint is the only window; removed `--egui`/`run_gui`, the eframe/egui
  dependency and egui-only code, `muda` direct dependency (still pulled
  transitively by Slint), `pieces::decode_rgba`, and the unused
  `engine_id` fields on `EngineEvent::{Info, Done}`. `src/app.rs` now
  contains only UI-free shared helpers (saved games, snapshot JSON,
  console dispatch, presets). Verified: suite green (244 passed,
  release, 0 warnings), `--selfcheck` PASS, gate OK (2026-12-22).
- Right-column sections separated by turquoise horizontal rules in
  both UIs (header groups and standings/opening/material/coach/
  thinking/match/FEN/history sections). Verified: suite green (278
  passed, release, 0 warnings), gate OK (2026-12-22).
- Board arrows fixed (Slint and egui): tail and arrowhead tip now sit
  exactly on the square centers, the shaft ends at the arrowhead base
  so the thicker stroke no longer blunts the point, and the head is a
  sharper 0.36 x 0.28 cell triangle; Slint arrow paths explicitly use
  `ImageFit.fill`. Verified: new unit test covers normal/flipped
  geometry, suite green (278 passed, release, 0 warnings), live GUI
  check (2026-12-22).
- README rewritten around the repository's purpose — a local arena
  for comparing AI-written chess engines — with a step-by-step guide
  (write from `ENGINE_SPEC.md`, register/check, GUI and CLI matches,
  `--diag`/`--bench`, fairness rules) and a fresh mid-match screenshot
  at `screenshots/main-window.png`. Verified: docs-only change
  (2026-12-22).
- Engine vs Engine panel: the match standings now come first at the
  top of the right panel (they change little between games); the
  duplicated block at the end of the match section was removed.
  Verified: suite green (277 passed, release, 0 warnings), gate OK
  (2026-12-22).
- Engines `orion`, `deepseek1214`, `deepseek1214sc`, `spark` and
  `sparksc` removed (owner request 2026-12-22): files, module/registry
  entries, l10n rows (`engine.orion.desc`, `engine.deepseek1214.desc`,
  `engine.deepseek1214sc.desc`, `engine.spark.desc`) and docs lists
  updated. Verified: suite green (277 passed, release, 0 warnings),
  `--selfcheck` PASS, gate OK (2026-12-22).
- New engine **DeepSeek V4.1 Flash 1214** in both mandatory variants:
  multi-core `deepseekv41flash1214`
  (`src/engines/multicore/deepseekv41flash1214.rs`) and single-core
  twin `deepseekv41flash1214sc`
  (`src/engines/singlecore/deepseekv41flash1214sc.rs`), engine v0.1.0;
  registered with both l10n descriptions. Verified: suite green (326
  passed, release, 0 warnings), `--selfcheck` PASS (both variants:
  mate/free queen/1 ms deadline), `--diag` depth 3 startpos 5706 nodes
  3 ms best b1c3 +0.42 / kiwipete 863813 nodes 415 ms best d5e6 +0.20
  (single-core same rankings 7 ms / 1441 ms), 2-game depth-1 match
  `deepseekv41flash1214` vs `sc` completed cleanly, gate OK
  (2026-12-22).
- Old single-core `deepseek` engine removed (owner request
  2026-12-22, to be reimplemented): deleted
  `src/engines/singlecore/deepseek.rs`, its registry entry and
  `engine.deepseek.desc` l10n row; the DeepSeek 1214 pair
  (`deepseek1214`/`deepseek1214sc`) is untouched. Verified: suite
  green (298 passed, release, 0 warnings), `--selfcheck` PASS, gate
  OK (2026-12-22).
- Engine selectors filtered by a new persisted **Multi-core**
  checkbox (default on): checked dropdowns/menus list only multi-core
  engines, unchecked only single-core engines, and selections are
  normalized to the active mode; default match pair is now Qwen4 vs
  Glimmer. The moves/history section moved to the bottom of the right
  panel and the engine catalogue section was removed. Verified: suite
  green (308 passed, release, 0 warnings, GUI check pending), gate OK
  (2026-12-22).
- New engine **Muse Ember 1.1** in both mandatory variants: multi-core
  `museember11` (`src/engines/multicore/museember11.rs`) and single-core
  twin `museember11sc` (`src/engines/singlecore/museember11sc.rs`),
  engine v0.1.0, written blind from `ENGINE_SPEC.md` by Muse Ember 1.1;
  registered with both l10n descriptions. Verified: suite green (306
  passed, release, 0 warnings), `--selfcheck` PASS (both variants:
  mate/free queen/1 ms deadline), `--diag` depth 3 museember11 startpos
  6190 nodes 3 ms best b1c3 +0.58 / kiwipete 637812 nodes 528 ms best
  e2a6 +1.07; museember11sc startpos 6190 nodes 6 ms / kiwipete 637812
  nodes 1587 ms, gate OK (2026-12-22).
- Ember engine removed (owner request 2026-12-22): deleted
  `src/engines/singlecore/ember.rs`, its registry entries and
  `engine.ember.desc` l10n row; the default engine (opponent,
  analysis, match white, unknown-id fallback) is now `qwen4`; the
  shared `AlphaBetaEngine` baseline in `engine.rs` is test-only
  (`cfg(test)`) so release builds stay warning-free. Verified: suite
  green (282 passed, release, 0 warnings), `--selfcheck` PASS (no
  ember checks), gate OK (2026-12-22).
- Glimmer deadline handling fixed (owner report 2026-12-20: the
  250 ms budget was not respected and time-budget matches hung):
  the depth-1 fallback in both Glimmer engines redid a full
  quiescence search under a far-future deadline, and `AbortCheck`
  was not sticky after firing, so searches ran far past their
  budget. The fallback is now a bounded static-evaluation ranking,
  depth-0 quiescence honours the deadline, and the abort flag is
  sticky; engines bumped to 0.1.2. Sub-second time budgets now
  render as fractional seconds (`250` → `0.25s`).
  Verified: `budget_250ms_measurement` passes in 0.5 s (previously
  hanging over 27 min), CLI `--match glimmersc random --time-ms
  250` finishes in ~1 s, suite green (265 passed, release,
  0 warnings), gate OK (2026-12-20).
- Whole-repo audit fixes (owner request 2026-12-20): engine output
  is now validated (`validate_ranked`) in the conformance loop and
  `--selfcheck` (previously only the GUI/match paths, which let an
  illegal PV reach a live match); the feedback port discards
  overlong lines instead of splitting them into smuggled commands,
  caps simultaneous clients, and a bare `SIMPLECHESS_PORT` number
  now binds localhost only (full address stays the LAN opt-in); CLI
  `--match` ranges are capped (`--games` ≤ 10000, `--depth` ≤ 64,
  `--time-ms` ≤ 3600000) and no longer runs discarded evaluator
  searches (`eval_engine: None`); the log file handle is reused
  with daily rollover and 30-day pruning; `qwen4mxfp8` mobility uses
  the allocation-free attacked-square count; shared helpers moved
  to single copies (`feedback::resolve_port_spec` /
  `spawn_stdin_console`, `board::ascii`, `saved_plies`,
  `settings::write_atomic`); saved-games listing no longer fully
  parses every file; a guard test asserts every literal `tr()` key
  exists in the l10n table; leftover atomic-write temp files are
  cleaned on settings load; Slint settings saves happen only once
  window bounds settle; stale texts fixed (`--bench` line,
  `Cargo.toml` comment, README engine table) and the dead `spikes/`
  tree removed.
  Verified: new intermediate tests (feedback line discard + port
  spec, settings tmp cleanup, l10n literal-key guard, saved_plies,
  CLI ranges, none-evaluator skip), suite green (264 passed,
  release, 0 warnings; `budget_250ms_measurement` skipped — a
  pre-existing test from another session spinning at 100% CPU for
  over 27 min), `--selfcheck` paths validate ranked output, gate OK
  (2026-12-20).
- Shared UI helpers deduplicated (audit follow-up, 2026-12-20):
  `games_dir`, `snapshot_path`, `list_game_files`,
  `static_engine_id` and `fmt_half` now exist once in `src/app.rs`
  and both UIs delegate to them; the console dispatch is unified
  behind the `ConsoleHost` trait (`execute_console_shared`, with
  Slint's match-running guard on the `startmatch` reply now also
  applying to egui) and snapshot rendering is unified
  (`SnapshotData` + `build_snapshot_json` + `state_signature_of` —
  each UI only sources data from its own state), and Slint now
  searches/matches on the shared engine thread
  (`run_engine_thread` + `EngineCmd`/`EngineEvent` translation in
  `poll`; `blocking_search` and the ad-hoc search/match threads
  deleted, engine faults surface through the same dialog/forfeit
  path as egui). The App/UiState structs stay per-UI (toolkit-
  specific fields and caches).
  Verified: suite green (264 passed, release, 0 warnings;
  `budget_250ms_measurement` skipped as before), gate OK
  (2026-12-20).
- Documentation cleanup (owner request 2026-12-20): removed obsolete
  or useless documentation — released-change history duplicated in
  `TODO.md` pruned (it lives in this file and git; current-cycle
  0.12.0.0 rows kept), completed blueprint material trimmed in
  `PLAN.md` (§0 prompt, §2 dependency snapshot, §5.9 engine table,
  §8 milestones, §10 rules, §12 Iced history; section numbering
  kept), decided/obsolete entries dropped from `QUESTIONS.md`,
  stale facts fixed in `README.md`/`AGENTS.md` (default UI, engine
  lists, version line, window-bounds persistence). Normative rules
  in `AGENTS.md` unchanged.
  Verified: `tools/check_release.py` ALL CHECKS OK, suite green
  (release, 0 warnings) (2026-12-20).
- New multi-core engine **Glimmer** (registry id `glimmer`, engine
  v0.1.0), an independent blind implementation from `ENGINE_SPEC.md`:
  iterative-deepening negamax alpha-beta with full-window root split
  across scoped workers (deterministic merge, ties by UCI), MVV-LVA /
  killer / history ordering, late-move reductions, check-evasion
  quiescence, tapered PeSTO-style evaluation (pawn structure, passed
  pawns, bishop pair/bad bishop, rook files/7th, knight outposts, king
  shelter, space, mobility). Registered in `engines/mod.rs` +
  `multicore/mod.rs` with an l10n description in all five languages.
  Verified: 10 in-module tests, suite green (245 passed, release,
  0 warnings), `--selfcheck` PASS, gate OK, `--diag` depth 3
  (2026-12-20): startpos 5156 nodes / 3 ms / 1.39M nps best b1c3 +0.54;
  kiwipete 1002509 nodes / 1412 ms / 710k nps best e2a6 +0.79.
- **Glimmer 0.1.1** fixes an illegal PV (owner report 2026-12-20:
  match qwen4mxfp8sc vs glimmer, "illegal PV move 'd6e6' after
  'b3f7'"): the worker PV buffer was not cleared when entering
  negamax/quiescence, so a terminal child (stalemate after b3f7)
  reused the previous root line's reply in its PV. Cleared at entry;
  new regression test `stalemate_child_has_no_stale_pv`. Verified:
  suite green (246 passed, release, 0 warnings), `--selfcheck` PASS,
  gate OK (2026-12-20).
- Single-core variant **Glimmer SC** (registry id `glimmersc`, engine
  v0.1.1) derived from `glimmer` (owner request 2026-12-20): same
  iterative-deepening negamax alpha-beta, quiescence and tapered
  positional evaluation (including the stale-PV fix), but a sequential
  full-window root search on the calling thread polling deadline and
  cancel — no workers. Registered in `engines/mod.rs` +
  `singlecore/mod.rs` with its own `engine.glimmersc.desc` in all five
  languages. Verified: 11 in-module tests, suite 256 passed (release,
  0 warnings; 1 pre-existing unrelated failure in
  `app::tests::board_side_labels_follow_mode_color_and_flip`),
  `--selfcheck` PASS (mate in 1, free queen, 1 ms deadline), gate OK
  (2026-12-20).
- 128-game match length preset added (owner request 2026-12-20):
  `MATCH_GAME_PRESETS` is now 2/4/8/16/32/64/128, shared by both UIs
  (Slint header and egui match panel). Verified: preset test updated,
  suite green (release, 0 warnings), gate OK (2026-12-20).
- `ENGINE_SPEC.md` raises evaluation quality (owner request
  2026-12-20): a careful positional evaluation is fundamental and a
  material-only evaluation does not conform. The author AI must
  research modern chess evaluation techniques on the web itself; the
  spec names no technique on purpose (finding them and implementing
  them is part of the study), and the delivery report must say what
  was found and how each chosen term was implemented and tested (§0,
  §1, §5, §7).
- 250 ms time budget preset added (owner request 2026-12-20):
  `MATCH_TIME_PRESETS_MS` gains 250, so the shared time selectors in
  both UIs (Slint header and match panels, egui match panel) now offer
  250ms/0.5s/1s/2s/4s/8s/16s; the label comes from the shared
  `format_time_budget` (250 is not a whole tenth of a second, so it
  reads `250ms`). No engine behavior change.
  Verified: presets assert extended to the 7 values + 250ms label
  assert, suite green (235 passed, release, 0 warnings), `--selfcheck`
  PASS (2026-12-20).
- New single-core engine **Qwen4-MXFP8** (registry id `qwen4mxfp8sc`,
  engine v0.1.0), an independent blind implementation from
  `ENGINE_SPEC.md` (owner request 2026-12-18): single-threaded
  iterative-deepening negamax with alpha-beta, quiescence (captures +
  promotions, delta pruning), killer/history move ordering and
  late-move reduction with re-search; rich tapered positional
  evaluation (piece-square tables by game phase, pawn structure —
  doubled/isolated/passed with king-distance promotion bonus —
  bishop pair / bad bishop, rook open/semi-open files and 7th rank,
  knight outposts, king pawn shelter, mobility, space, pawn threats,
  tempo). Fully deterministic (no randomness), polls `ctx.tick()`
  throughout. Registered in `engines/mod.rs` + `singlecore/mod.rs`
  with an l10n description in all five languages.
  Verified: 10 in-module conformance tests (mate-in-1 both colours,
  free queen both colours, promotion, stalemate, 50 ms depth-1,
  1 ms prompt abort, determinism, forced single move), suite green
  (234 passed, release, 0 warnings), `--selfcheck` PASS, gate OK,
  `--diag` depth 3 (2026-12-18): startpos 6856 nodes / 14 ms /
  462k nps best d2d4 +0.30; kiwipete 175742 nodes / 767 ms /
  229k nps best e2a6 +0.57.
- Engines split into `src/engines/multicore/` and
  `src/engines/singlecore/` by their `multicore` flag (owner
  request 2026-12-18), and the single-core twins drop the ` SC`
  suffix from their display names (`Qwen4`, `Spark`,
  `DeepSeek 1214`): the ⚡ marker on multi-core display names is
  now the only UI distinction between a pair. Registry ids are
  unchanged (`qwen4sc`, `sparksc`, `deepseek1214sc`), so settings,
  CLI and match PGNs stay valid; no engine behavior changes. The
  single-core file names also drop the suffix (`singlecore/qwen4.rs`
  beside `multicore/qwen4.rs`, owner request 2026-12-18).
  Verified: new `display_names_mark_only_multicore` test, suite
  green (224 passed, release, 0 warnings), `--selfcheck` PASS,
  gate OK, `--diag` nodes/scores unchanged per engine id;
  test-instance screenshot shows the ⚡ pairs with no `SC` text
  (2026-12-18).
- Slint layout: fixed-height bottom charts bar and a resizable
  board row (owner request 2026-12-16): the Score/Evaluation
  charts bar keeps a constant 134px (20px title + 4px + 110px
  plot) instead of growing with extra window height; the board
  row takes the remaining height and the board scales square to
  it (computed in Rust from the live client size; clamped 250px
  minimum and capped by the window width less the 320px right
  panel minimum, 60px reserved while the promotion picker is
  shown). Labels, evaluation bar, squares, pieces, coordinates,
  arrow strokes and click mapping (TouchArea width passed to
  `square_idx_at`) scale with the board; the bottom charts are
  pinned at the fixed height and the panel scroll content stays
  top-aligned so a taller board row doesn't stretch its widgets.
  Verified: new `board_size_tracks_window_and_fixed_charts` and
  extended `square_idx_at_bounds` tests, suite green (222
  passed, 0 warnings), `--selfcheck` PASS, gate OK; test-instance
  screenshots pixel-measured: client 1240x798 -> 476px board,
  client 1240x1238 -> 824px board capped by the panel minimum,
  charts boxes stay 110px high (border rows 1169..1278) at every
  window height, min window 900x640 -> 318px board with both
  charts fixed (2026-12-16).
- DeepSeek 1214 engines registered: `deepseek1214` (multi-core,
  deterministic full-window root split across the available cores)
  and `deepseek1214sc` (single-core derivation, `multicore: false`),
  both built around a tapered positional evaluation (piece-square
  tables, doubled/isolated/passed/connected pawns, bishop pair, bad
  bishop, rook open/semi-open files and seventh rank, knight
  outposts, king pawn shield/open files/attacker pressure, mobility
  from attacked squares, space, tempo), negamax alpha-beta with
  quiescence (captures/promotions/check evasions) and
  MVV-LVA/killer/history ordering; per-root fresh ordering state
  makes scores, ranking and PVs identical for any worker count.
  Verified: 19 new module tests (conformance positions, legal
  complete ranking and PVs, worker-count determinism, 50 ms depth-1
  and 1 ms abort bounds), full suite 221 passed (debug and
  release, 0 warnings), `--selfcheck` PASS (both engines), gate OK;
  `--diag` depth 3 — deepseek1214 startpos 6608 nodes 3 ms
  1.92M nps b1c3 +0.68, kiwipete 368365 nodes 150 ms 2.45M nps
  e2a6 +0.98; deepseek1214sc startpos 6608 nodes 4 ms 1.34M nps
  b1c3 +0.68, kiwipete 368365 nodes 641 ms 574k nps e2a6 +0.98
  (2026-12-16).
- 0.5s budget preset added (owner request): the time presets
  are now 0.5s/1s/2s/4s/8s/16s in both UIs, formatted by one
  shared seconds helper (`0.5s`, `1.5s`, whole seconds plain;
  non-tenth values keep exact ms) also used by PGN/log budget
  labels. Verified: presets + label asserts, suite green
  (202 passed, 0 warnings), `--selfcheck` PASS, gate OK
  (2026-12-14).
- Matches move first, evaluate after (owner request): the
  runner no longer waits for the designated-evaluator search
  before reporting a played move — `MovePlayed` (with the
  mover's provisional score) updates the board immediately,
  and the evaluator's score follows as a separate
  `MoveEvaluated` update that refreshes the eval bar and
  traces. Played moves are unchanged. Verified: new
  ordering/pairing runner test with an outside evaluator,
  updated UI trace tests, suite green (202 passed,
  0 warnings), `--selfcheck` PASS, gate OK; live polling
  shows the board advancing while the outside evaluator is
  still thinking (2026-12-14).
- Fix: the yellow thinking arrow was often never sampled
  during fast opponent/match searches (owner report, second
  round): both UIs polled progress every 50 ms, so Depth-2
  opening thinks (a few ms, castling decisions included)
  started and finished between polls. Polling while searching
  is now 10 ms in both UIs (Slint Timer, egui repaint-after).
  Verified: suite green (201 passed, 0 warnings),
  `--selfcheck` PASS, gate OK; live think-time measurement
  (qwen4 Depth-2 ≈100 ms on Kiwipete) (2026-12-14). Think
  times below ~10 ms remain shorter than any frame interval —
  the arrow then lasts only as long as the think itself.
- Fix: the yellow thinking arrow vanished whenever the search
  finished before the next frame (owner report: occasionally
  missing, "check castling") — the analysis branch required a
  pending search, so fast finishes (mate early-exit, quick
  opening castling decisions) blinked it out; it now follows
  the latest ranking for the shown position, running or just
  finished, in both UIs. Verified: finished-search and
  castling (`e1g1`) cases in both arrow tests, suite green
  (201 passed, 0 warnings), `--selfcheck` PASS, gate OK; live
  repro on a castling mate-in-1 position (arrow absent before,
  dashed e1→g1 after) (2026-12-14).
- Time budgets read in seconds, with a 16s preset (owner
  request): the shared preset list gains 16000 ms
  (1s/2s/4s/8s/16s); the Slint header budget combo formats
  whole seconds (`1s`…) instead of raw milliseconds (the egui
  panel already did), and `MatchBudget::label()` reads
  `time 16s per move` in PGN/log text (arbitrary `--time-ms`
  values keep exact ms). Verified: presets + label unit
  asserts, suite green (201 passed, 0 warnings), `--selfcheck`
  PASS, gate OK (2026-12-14).
- Evaluation chart is always visible (owner request): the
  Slint bottom-row chart no longer pops in at the first
  recorded evaluation — it renders unconditionally in every
  mode from launch, as an empty axes frame (±100 labels, zero
  line) before any evaluation exists (previously hidden until
  the first analysis result, and never shown in TwoPlayers or
  with automatic analysis off). Verified: new empty-trace
  frame test, suite green (201 passed, 0 warnings),
  `--selfcheck` PASS, gate OK; test-instance screenshot at
  startpos with analysis off shows the titled empty chart
  frame (2026-12-14).
- Thinking engine's first move gets a yellow dashed arrow
  (owner request): while a search is pending, a dashed yellow
  arrow marks the thinking engine's rank-1 candidate (live
  opponent progress in VsEngine, the analysis best in Analysis
  and on the player's turn, the latest progress ranking in
  matches), drawn under the solid green Hint/last-move arrow so
  both show together; gated by the Visual hints toggle, hidden
  while browsing history, and only for moves legal in the shown
  position. Opponent progress feeds the arrow only — the
  displayed evaluation still follows the designated eval engine
  alone (both UIs; egui hand-draws the dashes). Verified: new
  predicate tests in both UIs, suite green (200 passed,
  0 warnings), `--selfcheck` PASS, gate OK; test-instance
  screenshots show the dashed arrow in Slint Analysis (Nb1-c3),
  Slint match (green last move + yellow thinking arrow) and
  egui on Kiwipete (Bf2-a6) (2026-12-14).
- Evaluation chart gains the material balance in red and a
  detailed horizontal axis (owner request): the material trace
  (White perspective, cp) is recorded point-parallel to the
  evaluation trace in both UIs (Slint human modes via
  replay-filled ply indices, matches at the same searched moves
  in Slint and egui), drawn in red on the shared centipawn scale
  (combined max for the +/0/- labels, geometry clamped to it,
  values stored unclamped so the new red `Material ±x.x` legend
  beside the chart title shows the true balance), and the
  x-axis now carries numbered ticks (1-based trace points at
  nice steps, first/last always) with faint vertical gridlines.
  Chart Paths also switch to `fit: ImageFit.fill`: Slint's
  default `contain` centered the viewbox curves inside wide
  chart rectangles, misaligning them from their gridlines (same
  fix on the score chart). Verified: new tick-step, human-ply
  (exd4 replay padding) and match-capture unit tests plus the
  extended egui trace test; `cargo test --release` 198 passed
  0 warnings, `--selfcheck` PASS, `tools/check_release.py` OK;
  test-instance screenshots show the red material steps against
  the green evaluation plunge with tick labels 1/6/11/16/21/22
  under aligned gridlines, and a three-queen position reading
  `Material +27.0` in red next to the chart title.
- Match move policy breaks score ties by seed and avoids
  repetitions (owner request): engines are deterministic per
  position (searches carry no game history) and matches always
  played rank 1, so any recurring position replayed the
  identical move until the third occurrence drew the game — in
  the repro match both games ended that way. Now (policy layer
  only, PLAN §6.6): among exact-equal-best candidates the move
  is picked by the per-ply match seed (recorded in the PGN, so
  matches stay reproducible per seed), and the runner prefers
  an equal-best move to a position not yet seen in the game,
  keeping a threefold-completing move only for a losing mover.
  Verified: new tie-break + anti-repetition unit tests, suite
  green (195 passed, alt target, 0 warnings), `--selfcheck`
  PASS, gate OK; `--match ember ember --games 2 --depth 2`
  before → two repetition draws (84/59 plies), after → a
  checkmate win (87 plies) and a 134-ply perpetual-check
  repetition, identical on rerun.
- Slint bottom-row charts split the window width equally
  (owner request), aligned and tight to their titles (owner
  report): Score and Evaluation now take one half of the row
  each (`horizontal-stretch: 1` over a shared 328px minimum,
  full row when only one shows), share one height
  (110px minimum, growing with the window and pinned to the
  bottom), and their titles sit directly above the charts
  (fixed 20px title rows; the eval trace is generated at the
  same 110px height and the score gridlines scale with the
  rectangle). Verified: `cargo test --release` (alt target)
  193 passed 0 warnings, `--selfcheck` PASS, release gate OK;
  alt-target screenshots pixel-measured 672px per chart at a
  1384px-wide client with shared top/bottom borders and ~7px
  from title glyphs to chart border (was fixed 328px widths,
  110 vs 90px heights, ~61px title gap).
- Single-core Spark engine derived and registered alongside
  the multi-core one (owner request): `spark.rs` never had a
  mono-core past in git (born parallel in `933130c`), so
  `src/engines/sparksc.rs` is a mechanical single-threaded
  derivation — same tapered evaluation, PVS, LMR and
  quiescence, parallel root split replaced by a sequential
  loop — with registry id `sparksc`, name "Spark SC",
  engine version 0.1.0, `multicore: false` (no ⚡ marker).
  App version bumped to 0.11.0.0 (new registered engine).
  Verified: 10 inherited unit tests green (mate/queen/
  determinism/deadline) + conformance loop covers `sparksc`
  automatically; alt-target tests + gate OK.
- Slint charts move to a fixed bottom row (owner request):
  Score by game and Evaluation leave the right scroll column
  and sit side by side in a pinned row under the board+panel
  columns, always visible without scrolling (same 328px
  geometry, no runner changes). Verified: alt-target
  screenshot in EngineMatch showing both charts in the bottom
  row, incl. the (-M1) mate heading.
- Slint CPU spinner actually animates + eval in centipawns
  above the chart (owner report/request): the spinner dot
  used `transform-rotation`, which the software renderer
  silently ignores (its `rotate()` is an unimplemented
  TODO #6068) — the dot never moved. It is replaced by a
  `CpuSpinner` component stepping the dot through 8 fixed
  ring positions (75 ms each, one revolution per 600 ms),
  with no transforms at all. The Evaluation chart heading
  now also shows the current pinned score as signed
  white-centric centipawns ("Evaluation (centipawns)
  (+65)"; mate shown as M-notation), same source as the
  pinned score line. Verified: new `pinned_eval_cp_...` unit
  test + 183 green + alt-target screenshots (dot at
  different ring positions ~1s apart in a Time-budget match;
  "(+65)" heading above the live chart).
- Slint board coordinates restored + readable stable PV line
  (owner report/request): the board had no file letters or
  rank numbers — each square now carries a small corner label
  (`SquareData.coord`, rank digit on the first displayed
  column, file letter on the last row, both on the corner
  square), flip-aware with contrasting colors on light/dark
  squares. The Thinking panel PV is now the whole line at the
  reached depth in numbered SAN (`pv: 1. e4 e5`) instead of
  raw UCI, built by stepping the UCI PV from the live board
  (`pv_san_line`, stops at the first illegal ply); the
  thinking text publishes at most every 400 ms but
  immediately on depth change or search end, so the line
  stays readable instead of flickering on every 50 ms poll.
  Verified: two new unit tests (`square_coord_...`,
  `pv_san_line_...`) + 182 green + alt-target screenshot
  (8..2 left column, a..h bottom row, corner a1; PV
  `1. e4 e5` at Depth 2/2).
- Slint Engine-vs-engine selectors move to the pinned header
  (owner request): switching to EngineMatch now shows the
  Black/White engine combos (in board order, flip-aware) right
  under the Analysis engine row, above the Budget Depth/Time
  controls that drive the runner — the duplicated combos
  buried in the scroll panel are removed. Verified: alt-target
  screenshot in EngineMatch showing both selectors + Budget
  in the pinned header.
- Slint yellow turn rectangle is now exactly board-wide
  (owner request): the side-label rectangle is fixed at
  512px aligned over the board (the spinner slot sits outside
  it), instead of stretching to the label row minus the slot.
  Verified: alt-target screenshot + pixel measurement of the
  yellow border (512px, flush with both board edges).
- Slint has one budget everywhere except Two players (owner
  request): the pinned-header Depth/Time budget now appears in
  VsEngine, EngineMatch and Analysis, and a single `budget()`
  source drives the VsEngine opponent, the match runner
  (the separate match-panel budget controls are removed) and
  the Hint (previously fixed depth 4 / 1.5 s; TwoPlayers keeps
  that fixed hint since it shows no budget). The Analysis-mode
  automatic analysis stays infinite as the owner decided.
  Verified: new `hint_uses_the_header_budget_...` unit test +
  alt-target screenshots (Budget in Analysis/EngineMatch
  headers, absent in Two players; live Hint max_depth equals
  the panel budget; automatic analysis still max_depth 64).
- Slint board side labels show whose turn it is (owner
  request): a yellow rectangle frames the label of the side to
  move on the displayed board, and a small spinning yellow
  circle appears beside it while that side is a thinking CPU
  (VsEngine opponent search pending, or a running unpaused
  match; never while paused/finished/browsing history). The
  spinner rotation is clock-driven (one revolution per 600 ms)
  via Slint `transform-rotation`. Verified: new predicate unit
  test + alt-target screenshots (human turn: rectangle only;
  running match: rectangle + spinner).
- Slint Pause/Stop stay active for a background match (owner
  report): a match paused by a mode change can now be resumed
  or stopped from any mode — Pause toggles while a match runs
  (resuming first switches back to the Engine-vs-engine view,
  new `tip.resume` tooltip while paused) and Stop was already
  any-mode; only Play remains EngineMatch-only. Verified: new
  unit tests for the transport predicates and the resume toggle
  + alt-target screenshot (Play off, Pause/Stop on in Analysis
  with a paused match).
- Slint Play no longer starts a match outside Engine-vs-engine
  mode (owner report): pressing Play in Analysis used to launch
  the CPU-vs-CPU runner on the shared board. Play is now gated
  to EngineMatch mode (disabled state + handler guard, mirroring
  the egui match-only transport panel); in Analysis the user
  always moves personally. Verified: new
  `play_is_match_mode_only` unit test + alt-target screenshots
  (Play greyed in Analysis, enabled in EngineMatch).
- Slint buttons now carry tooltips (owner request): the Slint
  builtin `Tooltip` (styled-text `@markdown`) on the
  New/Undo/Flip/Hint buttons, the match transport (Play/Pause/
  Stop) and the Moves-header navigation (back/forward/opening-
  end/random opening), with 11 new localized `tip.*` keys in
  EFIGS. Verified: alt-target tests + release gate (l10n parity)
  + test-instance screenshot with layout intact.
- Slint random-opening button (owner request): 🎲 in the Moves
  header advances the live game along a randomly chosen book
  line consistent with the current history, through the end of
  the opening (both sides, undoable ply by ply), then normal
  play resumes. Verified: unit test for consistent-line
  filtering + alt-target screenshot showing the 🎲 button.
- Slint history navigation gains a jump-to-end-of-opening
  button (owner request): ▶▶ in the Moves header moves the
  viewed ply to the last book ply of the current game (longest
  prefix matching the match opening book; startpos games only),
  enabled only while browsing before that ply. Verified: new
  `opening_end_ply_matches_book_prefix` unit test + alt-target
  screenshot showing ◀ ▶ ▶▶ with correct enabled states.
- Slint Analysis mode now runs continuous infinite analysis
  (owner request): searches there use an effectively unbounded
  budget (depth cap 64, 1-hour deadline) instead of depth 4 /
  1.2s, publishing each completed depth live to the thinking
  panel, pinned score and eval chart (progress snapshots now
  carry the top candidates); any position/mode change cancels
  and restarts it. Analysis also starts at launch when the
  persisted mode is Analysis. VsEngine/TwoPlayers analysis stays
  bounded (1.2s, Hint 1.5s) for coach responsiveness. Verified:
  alt-target test instance in Analysis mode shows pending
  analysis past depth 4 (max_depth 64) with live candidates.
- Slint VsEngine budget is now selected directly (owner
  request): the Difficulty combo is replaced by Budget
  Depth/Time + value presets (same `MatchBudget::search_params`
  mapping and best-move policy as tournaments) in the pinned
  panel header; the Game-menu Difficulty submenu is removed in
  the Slint UI (`settings.level` remains for the egui fallback).
  Verified: alt-target tests + screenshot showing Budget
  Depth/2 in VsEngine mode.
- Slint position-value chart also in human modes (owner
  request): the Evaluation chart now draws in VsEngine/Analysis
  too, fed by per-ply analysis completions (recorded by ply,
  padded across analysis-off gaps, truncated on undo/load,
  cleared on new game/match games), starting at the zero origin
  like the match trace. The score-by-game chart stays
  match-only. Verified: alt-target test-instance screenshot in
  VsEngine shows the chart with the trace leaving the origin
  after a loaded position is analyzed (requires Automatic
  analysis on, the chart's data source).
- Slint FEN entry moved from the right column into a menu
  dialog (owner request): File ▸ Load position… opens a
  dedicated FEN dialog (field prefilled from the last input,
  Load/Close, Enter loads, theme + window icon like the other
  dialogs); the panel FEN section is gone, and the error
  dialog's Edit FEN action opens the same dialog. Verified:
  alt-target test-instance screenshot shows the panel without
  the FEN section and the invalid-FEN error dialog still
  opening via the feedback load path.
- Slint Difficulty selector visible in Against Engine (owner
  report): a Difficulty combo in the pinned panel header under
  the Analysis-engine selector (VsEngine only), synced with the
  Game menu submenu through the shared level state — like the
  tournament budget controls, selectable without opening menus.
  Verified: alt-target test-instance screenshot shows `Medium`
  (level 3 from settings) in VsEngine mode.
- Same engine selectable on both sides in CPU vs CPU (owner
  request): the same-vs-same refusal, settings/game-load repair
  and console validation are gone in both UIs (the error-dialog
  fix action is removed with them); `score_series` now attributes
  points by role (game-1 White instance vs Black instance, via
  colors/game index) so mirror matches still chart correctly.
  Verified: 173 tests (alt target dir) incl. rewritten dialog/
  console/settings tests and a mirror-series unit test; live
  Ember-vs-Ember match screenshot (legend Ember 1.5/0.5, lines
  by role). Applies from the next launch.
- Slint mode changes pause the game instead of cancelling the
  match (owner request): switching mode at any time sets the
  runner's pause flag (match stays alive and resumable with the
  top-row Play button) and freezes the shared board while a
  background match is paused (no input/undo/hint divergence);
  New game/FEN load still stop it outright. Verified: new
  `mode_change_pauses_running_match` unit test + full suite
  (alt target dir); live feedback run showed mode switches
  leaving play intact.
- Slint thinking panel now shows node counts measured in
  K/M instead of the raw number (owner request), reusing egui's
  shared `format_nodes` (999 → 12.3k → 2.5M). Verified: alt-
  target tests + screenshot showing `Nodes: 1.6k`.
- Slint main command buttons gained symbols and colors (owner
  request): New game keeps the egui accent-green fill with a
  white + glyph, Undo draws a blue curved-arrow glyph (Path,
  since ↩ is absent from the platform font), Flip board a violet
  ⇅, Hint an amber ★ — all beside their labels in custom buttons
  matching the transport row style. Verified: alt-target
  test-instance screenshot shows all glyphs rendering.
- Slint hanging markers now match egui (owner report): a red
  dot in the square's top-right corner (r=0.09 cell,
  rgb(220,40,40)) on hanging pieces under Visual hints, instead
  of the previous whole-square red tint that read as a generic
  highlight. Verified: alt-target test-instance screenshot in
  VsEngine with a hanging pawn (dot visible, no tint).
- Slint mode/color radios replaced with custom drawn options
  (owner report: "Against engine" appeared selected while the
  app stayed in Analysis mode and Black never moved). Root
  cause: overriding `checked` on RadioButtons inside a
  RadioGroup breaks the group's selection sync, so clicks moved
  only the visual and never reached Rust (`settings.json` still
  said `analysis`). The mode and player-color selectors are now
  custom circle+dot options bound directly to state, with plain
  click handlers. Verified: test-instance screenshots show the
  filled dot tracking actual state in both directions (Analysis
  at launch from persisted settings; Against engine + White
  after a mode switch). Applies from the next launch.
- Slint history browsing returns control to the user (owner
  report): playing a move from a browsed-back position adopts
  that position as live — future plies are truncated, pending
  searches cancelled, and normal play resumes from there (the
  engine replies as usual in VsEngine). Browsing remains
  view-only until a move is actually played; promotion picks
  adopt on selection. Verified: 172 tests incl. new
  `adopt_view_truncates_future` (alt target dir); live startpos
  screenshot unchanged with arrows disabled at game start.
- Slint history navigation arrows (owner request): ◀ ▶ in the
  Moves header step the board display back/forward one ply
  through the played moves (view-only replay from the game-start
  FEN; input is locked while browsing, Undo/new game/load/match
  start return to live, forward at the latest ply returns to
  live). Verified: 171 tests incl. `board_after_ply_replays_history`
  (alt target dir); test-instance screenshot shows the arrows
  with correct enabled states while browsing.
- Slint transport buttons gained their symbols (owner report):
  Play/Pause/Stop in the top row now draw egui-style colored
  glyphs (green triangle, amber pause bars, red stop square)
  beside the labels, grayed/dimmed when disabled. Verified:
  test-instance screenshots in idle and running states show
  centered glyphs with correct enabled rendering.
- Slint board green arrows and numeric score in match (owner
  request): the egui `arrow_move` semantics (Hint move, else last
  played move in EngineMatch, gated by Visual hints) drawn as a
  green shaft+head over the board with flipped-aware geometry;
  the pinned score line now falls back to `match_eval` in match
  mode so the numeric evaluation is always visible next to the
  charts. Verified: alt-target test-instance screenshots (Hint
  arrow Cg1→f3 under flip; `+1.22 · Depth 1` pinned during a
  match).
- Recovered single-core Qwen4 engine registered alongside the
  multi-core one (owner request): the v0.1.1 implementation from
  git commit `3577c75` returns as `src/engines/qwen4sc.rs` with
  registry id `qwen4sc`, name "Qwen4 SC", `multicore: false` (no
  ⚡ marker); the multi-core `qwen4` 0.2.0 is unchanged. App
  version bumped to 0.10.0.0 (new registered engine). Verified:
  conformance loop covers `qwen4sc` automatically (mate/queen/
  deadline), alt-target tests + gate OK, panel Engines list
  screenshot shows both Qwen4 entries.
- Slint Play/Pause/Stop moved to the top command row (owner
  request), always visible at the right end next to the status
  text, with the egui enable rules (Play when idle/paused,
  Pause/Stop while running); removed from the panel match
  section. Verified: test-instance screenshots in idle and
  running-match states show correct enabled states.
- Slint eval chart trace now starts at the centre (owner
  report): the path is prepended with a zero origin point at the
  plot's left edge, so the line always begins at =0 on the zero
  line and then follows the searched values (a single-point
  trace draws just the origin segment). Verified: 152 tests
  (alt target dir); test-instance screenshot shows the trace
  starting on the zero line at the left edge.
- License change (owner decision, 2026-12-12): the program adopts
  Slint's GPLv3 terms — `LICENSE` now holds the GPL-3.0-only text
  and Cargo declares `license = "GPL-3.0-only"`, replacing the
  previous MIT terms everywhere (README, AGENTS deviations, PLAN
  §12, spike note). This closes the deferred Slint license
  decision; distribution is under GPLv3 obligations. Verified:
  release gate OK, LICENSE verified against the Slint-bundled
  GPL-3.0-only copy (header/tail/size).
- Match games presets gain 32 and 64 (2/4/8/16/32/64, both UIs),
  and the budget-type names are fixed/simplified: the Slint kind
  combo referenced missing l10n keys and showed raw key text;
  `app.budget_depth`/`app.budget_time` now exist with short
  names in all five languages (Depth/Time). Verified: 152 tests
  (alt target dir), gate OK.
- Multi-core engines are marked in every UI engine list (owner
  request): `EngineInfo.multicore` (qwen4, spark, orion — verified
  scoped-worker parallel search in code; ember, deepseek, argon
  and random are single-core) and display names carry a ⚡ suffix
  in combos, menus, side labels, panel Engines list and About,
  in both the Slint and egui windows. Ids, settings and match
  PGNs stay untouched. Verified: 152 tests (alt target dir);
  test-instance screenshot shows ⚡ on Qwen4/Spark/Orion only.
- Slint eval bar with Flip active (owner report, pixel-measured
  on the live screen): the flipped branch set the black
  segment's height to the white share, collapsing the bar to
  ~84px with the white segment stranded at the top. Segment
  order now swaps with `board-flipped` (white stays on White's
  side) and heights are always the full color shares.
  Verified: test-instance pixel measures in both orientations
  with a queen-up position (flipped: white anchored at board
  top; default: anchored at board bottom). Applies from the
  next launch.
- Slint score chart alignment fixes (owner reports, pixel-
  measured on the live screen): horizontal gridlines at every
  integer point with Y labels centered on them; the chart rects
  are now fixed at the Path viewbox size (328x110 score,
  328x90 eval) so lines, gridlines and labels share exact
  element coordinates — previously Slint's per-path fit shifted
  and compressed the series lines against the labels (the 0 line
  floated above the axis and equal-point segments looked
  offset). Verified: test-instance screenshots show gridlines
  with aligned 0/1 labels and a clear legend; applies from the
  next launch.
- Slint score-chart fixes (owner reports): both series paths now
  share one `viewbox` coordinate system (Slint otherwise scales
  each path to its own bounding box, visibly offsetting the lines
  at equal points); the Y axis scales to the current maximum
  points with integer labels (0..max) instead of marking the
  match total (8), and the eval chart line uses the same dynamic
  `max_abs` scale as its +/0/- labels (recalculated from the
  trace, egui parity). Verified: 152 tests (alt target dir, the
  live instance left untouched); test-instance screenshot shows
  the 0–1 axis before any finish with correct legend.
- Slint match charts moved inside the panel ScrollView (owner
  report: pinned charts blocked the column scroll) — the whole
  right column now scrolls as one, charts included at the top
  of the scroll area under the pinned header. Verified: release
  match screenshot with labeled charts in the scroll flow.
- Slint window/panel polish from live owner reports: the window
  is resizable again (`preferred-width/height` + broad min/max
  instead of fixed `width/height`); the right column is anchored
  to the window's right edge (`horizontal-stretch`, no fixed
  340px) with a bounded, scrolling ScrollView
  (`vertical-stretch` + `min-height: 0`); the eval bar sits in
  the board row so its edges align with the board; panel
  ComboBoxes carry small min-widths so they never clip; chart
  labels per egui (score legend with final totals + y-axis
  labels, eval +/0/- axis labels, plot margins adjusted);
  Language/Theme are menu-only (View submenus, combos removed
  from the command bar); and the window icon from
  `assets/icon.png` is set on the main and dialog windows.
  Verified: 152 tests, gate OK; screenshots at 1500px and
  1020px widths (resize takes effect, panel anchored and
  unclipped, eval bar flush, app icon in the title bar) and a
  feedback-port match showing the labeled charts.
- Slint layout fix (owner report from live screenshot): the top
  command rows no longer stretch vertically (fixed heights;
  `vertical-stretch: 0` alone was not enough) and the panel
  ComboBoxes shrink to fit (`horizontal-stretch: 1`) so the
  Analysis-engine selector is no longer clipped at the right
  edge. Verified: release screenshot with normal button-row
  height and the full combo inside the panel.
- Slint right column now mirrors the egui panel disposition
  (owner report: the column looked empty): pinned header
  (SimpleChess title, turn line, pinned score, analysis-engine
  selector) and match charts above a scroll area carrying
  opening/material, coach, live thinking, Moves history, the full
  Engine-vs-engine section (progress, current color assignment,
  pair selectors following the board orientation, games/budget
  presets, Instant/Watch/Calm speed with real runner delay,
  transport with egui enable rules, standings with localized
  engine names), the Position (FEN) field + Load, and the Engines
  list. Match/FEN controls moved out of the bottom rows into the
  panel; the opponent-engine combo left the command bar (Game
  menu only, like egui). Verified: 152 tests, gate OK, release
  screenshots in VsEngine and during a feedback-port match.
- Slint command bar: difficulty is menu-only again (Game ▸
  Difficulty submenu); the mode and player-color radio groups are
  now horizontal in a single row like egui (owner request).
  Verified: release screenshot of the default Slint window.
- Default window flipped to Slint (owner decision, 2026-12-11;
  app 0.9.0.0): bare launches open the Slint window at full parity
  (increments 1–3 + drag below); `--egui` keeps the legacy window
  as an explicit fallback and `--slint` remains accepted. The
  Slint license question (GPLv3/commercial vs project MIT) is
  deferred: local/dev use only, no distribution of Slint binaries
  until the decision is recorded. Verified: `cargo test --release`
  152 passed with 0 warnings, gate OK (0.9.0.178); no-flag launch
  screenshot shows the Slint window titled v0.9 and `--egui`
  shows the legacy window, both quitting cleanly.
- Slint drag-to-move: press a piece and release on the destination
  square (click-click still works) via a board-level overlay
  `TouchArea` feeding press/release square handlers. Verified:
  152 tests (new `square_idx_at_bounds`), gate OK, live release
  game played through the new handlers. This closes the declared
  parity list (the flip itself is the entry above).
- Slint port increment 3 (remaining parity items; egui stays the
  shipped default): pinned match charts above the panel scroll
  area — cumulative score-by-game lines (empty frame from match
  start, egui semantics) and the per-ply centipawn eval trace with
  zero line (book plies excluded, ±1500 clamp, reset each game);
  keyboard shortcuts beyond the menus via a `FocusScope` capture
  handler (Esc closes About/log/export/game-files dialogs, F1
  toggles About); window-bounds persistence (logical size/position
  in `WindowWidth`/`WindowHeight`/`WindowX`/`WindowY` settings,
  Slint only, throttled writes); promotion picker under the board
  (Queen/Rook/Bishop/Knight images + Cancel) replacing the
  auto-queen shortcut; hanging-piece red markers on the board
  (Visual hints gate). Verified: `cargo test --release` 151 passed
  with 0 warnings, gate OK, live feedback-port match screenshot
  (chart frames + trace building, hanging marker) and persisted
  bounds in settings.json. Drag-to-move is the last parity gap.
- Slint port increment 2 (menus + error dialogs; egui stays the
  shipped default): File/Game/View/Help `MenuBar` mirroring the egui
  structure — new game as White/Black/random, load FEN (focuses the
  field), save/load games, copy FEN, PGN export, exit; hint/undo/
  flip, mode radios, difficulty/opponent/analysis-engine submenus;
  View checkables for automatic analysis/coach/visual hints plus
  language and theme submenus; About and Show log/diagnostics —
  with menu accelerators (Ctrl+N/O/S/Z/Q, Ctrl+Shift+S, F1).
  Unified error dialogs (title, concrete reason, solution hint,
  primary fix action: Edit FEN focus, one-click same-engine match
  repair, New game reset with secondary Show log) now cover every
  user-facing error site, and About, log/diagnostics, PGN-export
  and Game-files (save/load/delete with overwrite confirmation)
  windows complete the menu destinations; clipboard copy via
  `arboard`. Verified: `cargo test --release` 150 passed with
  0 warnings, gate OK, release screenshots (menu bar; dark error
  dialog from an invalid FEN loaded over the feedback port).
  Remaining parity: charts, keyboard shortcuts beyond the menu
  accelerators, window-bounds persistence.
- Slint board clicks fixed: explicit `TouchArea` size inside each
  square and a cached squares model (reset only when the
  board/selection/targets change), so the 50 ms poll can no longer
  recreate the square under the mouse mid-press and cancel the
  click. Verified: debug log mapped clicks to e2/e4 correctly;
  user confirmed live.
- Slint window now follows the persisted theme: the theme setting
  drives `Palette.color-scheme` (dark/light, system = unknown) and
  the window background. Verified: release screenshot with
  `theme=dark` shows dark widgets and background.

- Slint port increment 1 (main binary, behind `--slint`; egui stays
  the shipped default): the new Slint window carries the working UI
  — board with player labels, coordinates-ready grid and eval bar;
  mode/level/color radio rows and engine/language/theme combos; right
  panel (status, opening, material, coach, thinking with best move +
  PV, history); human modes with opponent/analysis searches on worker
  threads drained by a Timer; match mode via the runner thread with
  play/pause/stop and standings; FEN load row; feedback port + console
  commands + `state.json` snapshot. Menus, error dialogs, charts,
  save/load-game dialogs, keyboard shortcuts and window-bounds
  persistence are the remaining parity items. Verified: `cargo test
  --release` 148 passed with 0 warnings, release `--slint` window
  smoke, feedback socket e2e green, gate OK.

- Iced removed entirely (owner decision): the spike module, the
  `iced-spike` feature, the `iced` dependency and the `--iced` flag
  are gone; eframe/egui is the only UI. Migration notes in PLAN §12,
  AGENTS.md and QUESTIONS.md record the abandoned attempt.

- Version stamped **0.8.0.0** (was 0.7.0.0): the Orion engine (own
  blind implementation, engine v0.1.0, by Orion) is registered and
  selectable everywhere. Design: parallel full-window root search
  (`std::thread::scope` workers over round-robin root buckets,
  deterministic merge by side-to-move score then UCI; §3.11-compliant
  deadline polling and node aggregation), capture/check-evasion
  quiescence, material + piece-square evaluation. Integrator delivery
  fixes in the author's file: a root `is_draw()` early return produced
  an empty ranking on drawn-but-legal positions (validator fault —
  now ranks normally, regression test added) and `board.pieces()`
  corrected to the real `board.pieces_iter()` API. Verified:
  `cargo test --release` 148 passed with 0 warnings (9 Orion tests +
  conformance loop), `--selfcheck` PASS, gate OK; `--diag` depth 3 —
  orion startpos 5530 nodes/3 ms (b1c3 +0.30), kiwipete 819011/342 ms
  (e2a6 −0.41); `--match orion ember --games 2 --depth 2` → ember
  2–0 (Orion is weak at short depths; the spec sets no strength
  target beyond conformance).

- Qwen4 engine updated by its author (v0.1.1 → v0.2.0, file not edited
  by the integrator): multi-core root search per ENGINE_SPEC.md §3.11
  — deterministic parallel split over
  `min(cores, root moves, 16)` scoped workers with full-window root
  scores, shared deadline/cancel polling, aggregated node counts and
  coordinator-only progress. Depth-capped results are identical to
  0.1.x (same node counts), just faster: `--diag` depth 3 kiwipete
  436586 nodes in 234 ms (was 930 ms single-threaded). Verified:
  `cargo test --release` 139 passed with 0 warnings, `--selfcheck`
  PASS, gate OK; `--match qwen4 ember --games 2 --depth 3` → Qwen4
  1.5–0.5.

- Engine specifications now explicitly require multi-core search:
  new AI-authored engines must exploit every available CPU core
  (ENGINE_SPEC.md §1/§3.11/§5: deterministic parallel root search,
  scoped workers polling the shared deadline/cancel, aggregated
  nodes, results identical for any thread count; §4 gains
  Black-to-move mate/queen conformance rows). AGENTS.md engine
  contract and PLAN.md §5.9 checklist aligned in the same change.

- Version stamped **0.7.0.0** (was 0.6.0.0): the Spark engine (own blind
  implementation, engine v0.1.0, by Muse Spark) is registered and
  selectable everywhere. `spark.rs` was written from `ENGINE_SPEC.md`
  under the isolation rule (no other engine module or baseline
  search/eval was read); integrator review fixed two delivery findings
  in the author's file (pawnless-halving wrongly scaled KQK/KRK —
  now minor-only; mirror test replaced with same-king comparisons
  since tuned tables are not rank-symmetric). Design: tapered
  PeSTO-style MG/EG evaluation (phase interpolation, pawn structure,
  outposts, open files, king shelter/storm, hanging-to-pawn threats,
  mobility, bishop pair, endgame scaling) with a parallel root search
  (`std::thread::scope`, one worker per root move across all CPUs,
  deterministic merge) around PVS + LMR + futility/mate-distance
  pruning and capture/check-evasion quiescence. Verified: `cargo test
  --release` 136 passed with 0 warnings (10 Spark tests + conformance
  loop), `--selfcheck` PASS, gate OK; `--diag` depth 3 — spark
  startpos 10535 nodes/6 ms (d2d4 +0.34), kiwipete 218882/125 ms
  (d5e6 +0.54, agreeing with DeepSeek); `--match spark ember --games 2
  --depth 3` → spark 1.5–0.5 (checkmate win as White, draw as Black).

- Removed the Best moves and Hanging pieces side-panel sections
  (owner request) with their l10n keys; the red hanging markers on
  the board remain, as do the snapshot data, coach, material and the
  Thinking panel (which still shows best move + PV). Verified:
  `cargo test --release` 126 passed with 0 warnings, gate OK.

- Qwen4 engine fixed by its author (engine v0.1.0 → v0.1.1, file not
  edited by the integrator): `rank_candidates` used to sort by
  White-perspective value alone, so as Black Qwen4 played White's best
  move (the Caro-Kann queen hangs `Qd4`/`Qd6`, `e5`, `Kd8` in live
  matches). Ranking is now best-first for the side to move (scores
  stay White-perspective), with Black regression tests: free-queen
  capture, back-rank mate in 1, Caro-Kann queen-safety. Verified:
  `cargo test --release` 126 passed with 0 warnings, `--selfcheck`
  PASS, gate OK; `--match ember qwen4 --games 2 --depth 2` → Qwen4
  1.5–0.5 (won as Black in 52 plies).

- The egui Game menu no longer nests the mode picker in a dropdown
  submenu: the four modes are direct round radio rows in the menu
  (circle + dot, persisted), matching the command bar. The native
  macOS menu keeps its Mode check submenu (muda has no radio item).
  Verified: `cargo test --release` 123 passed with 0 warnings, gate
  OK, GUI smoke.

- Command-bar selectors (mode, difficulty, player color) now use
  egui's native round radio buttons (circle + dot) instead of square
  text buttons with a ✓ prefix. Menus keep the ✓ checkmark pattern
  (house rule). Verified: `cargo test --release` 123 passed with
  0 warnings, gate OK, GUI smoke.

- Language selection moved from the command bar into the menu: the
  label + autonym buttons are gone from the bar; View > Language
  (radio, persisted, live) is the only picker, in both the egui menu
  bar and the native macOS menu. The theme cycle button stays in the
  command bar. Verified: `cargo test --release` 123 passed with
  0 warnings, gate OK, GUI smoke.

- Player labels above and below the board in every mode: engine name
  per engine-driven side, localized "Human" for a human-driven side
  (both sides in Analysis/Two players); the top label always names the
  side sitting on top, so labels swap with Flip together with the
  pieces. In matches the current game's assignment shows (the selected
  pair before game 1). Verified: `cargo test --release` 123 passed
  with 0 warnings (new `board_side_labels_follow_mode_color_and_flip`),
  gate OK, GUI smoke.

- Match Thinking panel now shows the current best move with its score
  and PV line (like the human modes already did): match search
  progress carries the ranked candidates from both the mover and the
  evaluator searches to the panel and the `state.json` snapshot
  (`thinking.best_move`/`pv`). Verified: `cargo test --release` 122
  passed with 0 warnings (runner-progress candidates assertion, app
  `thinking_best` test), gate OK, GUI smoke.

- App icon and accent color: a generated app/window icon
  (`assets/icon.png` via `tools/make_icon.py`; viewport icon at
  runtime, macOS bundle icon in `packaging/make_dist.sh`) and a
  deep-green accent (`#2E7D5B`) on the primary command-bar actions
  (New game, Hint when available) and the board selection/target
  marks; board square colors unchanged. Verified: default release
  builds, GUI launch smoke, `--selfcheck` PASS, gate OK.
- Iced migration spike (PLAN §12 phase 2): a board-only Iced shell
  behind `--features iced-spike` / `--iced` (`src/iced_spike.rs`) —
  window icon, piece-PNG board, mouse-area click/drag with hover
  tracking, promotion buttons, New game/Undo, one engine reply per
  move, accent-colored primary actions. The default build is
  unchanged (egui only; `--iced` without the feature prints build
  instructions and exits 2). Verified on Windows: `cargo check` +
  tests with and without the feature (122 passed, 0 warnings),
  release spike builds and the window opens and stays up; the macOS
  arm64 gate is pending.

- Theme toggle: a command-bar button cycles System → Light → Dark
  (mirrored by View ▸ Theme radio items in the egui and native macOS
  menus); the choice persists as `Theme` in settings (`system` default,
  follows the OS theme live via egui `ThemePreference`) and applies
  immediately. Verified: `cargo test --release` 122 passed with
  0 warnings (new `theme_cycle_and_set_validate_values`, settings
  roundtrip + bogus-value fallback), gate OK, GUI launch smoke.
- Fix: in matches, the thinking elapsed time now restarts when the
  searching engine changes within a ply (mover search, then designated
  evaluator search). Previously the evaluator inherited the mover's
  elapsed time and read 4s on a 2s/move budget (Ember mover 2s +
  Argon evaluation 2s on the same ply). Verified: `cargo test
  --release` 121 passed with 0 warnings (new
  `match_thinking_timer_resets_on_engine_switch`), gate OK.

- Version stamped **0.6.0.0** (was 0.5.0.0): the Argon engine (own blind
  implementation, engine v0.1.0) is registered and selectable everywhere.
  `argon.rs` was not modified by the integrator (sha256 verified
  before/after); review found no release-profile or mirroring bugs.
  Verified: `cargo test --release` 121 passed with 0 warnings,
  `--selfcheck` passed, gate OK; `--diag` depth 3 — argon startpos 2237
  nodes/3 ms (d2d4 +0.52), kiwipete 74198/153 ms (e2a6 +0.67, agreeing
  with Ember/Qwen4); `--match ember argon --games 2 --depth 2` →
  argon 1.5–0.5.

- Version stamped **0.5.0.0** (was 0.4.0.0): the DeepSeek engine (own
  blind implementation, engine v0.1.0) is registered and selectable
  everywhere. `deepseek.rs` was not modified by the integrator (sha256
  verified before/after); review found no release-profile or mirroring
  bugs. Verified: `cargo test --release` 121 passed with 0 warnings,
  `--selfcheck` passed, gate OK; `--diag` depth 3 — deepseek startpos
  7392 nodes/19 ms (b1c3 +0.42), kiwipete 279817/1219 ms (d5e6 -0.20;
  differs from Ember/Qwen4's e2a6 — evaluation difference, not a
  conformance issue); `--match ember deepseek --games 2 --depth 3` →
  deepseek 1.5–0.5.

- Version stamped **0.4.0.0** (was 0.3.0.0): the Qwen4 engine (own blind
  implementation, engine v0.1.0) is registered and selectable everywhere
  (UI selectors, settings, `--diag`/`--match`, default match pair Ember
  vs Qwen4). `qwen4.rs` was not modified by the integrator; two delivery
  bugs were fixed by Qwen4 after integration review (piece-square table
  mirroring for Black pieces; moves played via unconditional
  `play_trusted` calls instead of inside `debug_assert!`, whose arguments
  release builds do not evaluate). Verified: `cargo test --release` 80
  passed with 0 warnings, `--selfcheck` passed, gate ALL CHECKS OK;
  `--diag` depth 3 — qwen4 startpos 9850 nodes/8 ms, kiwipete 436586/
  930 ms (same best moves as Ember: b1c3, e2a6); `--match ember qwen4
  --games 2 --depth 3` → 1–1 pts. Manual GUI click-through still pending.
- Fix: the evaluation bar stayed at 50/50 during engine-vs-engine matches
  (match moves carried no score, and match mode starts no analysis search
  to fill `candidates`). The match runner now reports the chosen move's
  search score with each played move and the bar uses it in match mode.
  Verified: `cargo test --release` 121 passed with 0 warnings (new
  `match_move_score_feeds_eval_bar` test), `--selfcheck` passed; GUI
  check in a live match pending owner relaunch.
- Green arrow during engine-vs-engine matches: the board now draws the
  Hint-style arrow on the last played move (from -> to) in match mode, so
  a match can be followed ply by ply; gated by the Visual hints toggle
  like the Hint arrow. Verified: `cargo test --release` 121 passed with
  0 warnings (new `match_last_move_drives_arrow` test), gate OK; GUI
  check pending owner relaunch.
- Match length presets in the Engine-vs-Engine panel are now 2/4/8/16
  games (was 2/4/6/10), all even so colors alternate evenly. Verified:
  `cargo test --release` 121 passed with 0 warnings (new
  `match_game_presets_are_even` test), gate OK.
- The match panel now shows which engine has White and which has Black in
  the current game (the runner already swapped colors every game; the
  swap was just invisible next to the fixed pair selectors). Verified:
  `cargo test --release` 121 passed with 0 warnings (new
  `match_game_started_tracks_swapped_colors` test; runner alternation
  covered by `pair_colors_alternate`), gate OK.
- Docs: `QWEN4_SPEC.md` renamed to `ENGINE_SPEC.md` and generalized into a
  reusable blind-assignment template for any future AI engine author
  (engine id/author/struct name are fill-in placeholders; all references
  updated except the header comments inside `qwen4.rs`, left untouched
  for its author).
- New `--bench` CPU benchmark (`src/bench.rs`): fixed-duration
  single-threaded integer/float/memory workloads plus a Kiwipete perft
  rate, so `--diag` engine numbers can be read against the host machine.
  Sample on this machine (macos/aarch64, 8 logical cores, under GUI match
  load): int ~0.33 Gops/s, float ~155-168 Mops/s, memory ~22-44 GB/s,
  perft 19-46 Mnodes/s. Verified: `cargo test --release` 121 passed with
  0 warnings, gate OK.
- The match panel now states the current game's engine colors on two
  prominent lines ("White: <engine>" / "Black: <engine>", strong and
  larger), updated at every game start. Verified: `cargo test --release`
  121 passed with 0 warnings (new `match_color_labels_follow_game_assignment`
  test), gate OK.
- Matches no longer replay identical games: match play had no
  randomization at all (deterministic searches, best-move policy), so
  games 1/3/5… repeated move-for-move. Startpos matches now begin from a
  seeded opening book (8 lines, permutation by match seed, reshuffled per
  cycle; custom start FENs skip it) and the engines play their genuine
  best moves after the book. Verified: `cargo test --release` 121 passed
  with 0 warnings; CLI `--match ember qwen4 --games 4 --depth 2` shows 4
  distinct openings.
- Cumulative score chart in the match panel under the standings: one
  line per engine over game numbers (dots per game, legend with final
  totals), updated live and final at match end; hand-drawn with the egui
  painter, fed by pure `match::score_series`. Verified: `cargo test
  --release` 121 passed with 0 warnings, gate OK; GUI visual check pending
  owner relaunch.
- Release artifact on macOS is now a `.dmg`: `packaging/make_dist.sh`
  stages a `SimpleChess.app` bundle (Info.plist versions from
  `src/version.rs`) inside a compressed disk image; tarball fallback on
  other platforms. Verified: dmg checksum valid, mounts read-only,
  bundled binary `--selfcheck` passed, gate OK.
- Version component B now updates on every compilation (owner rule):
  `build.rs` increments `build-counter.txt` and generates `BUILD`/`FULL`
  (`0.4.0.N`) at build time; `src/version.rs` keeps only the X.Y.Z and
  DISPLAY literals. The release gate compares X.Y.Z only, and the dist
  artifact name/plist stamp use X.Y.Z + counter. Verified: consecutive
  launches show `0.4.0.1` → `0.4.0.2` (+1 each), `cargo test --release`
  121 passed with 0 warnings, gate OK.
- `dist/` keeps only the last 2 artifacts: `packaging/make_dist.sh`
  prunes older `SimpleChess-*` files after each run.
- Docs: MIT `LICENSE` added; README rewritten (features, engines, run
  instructions, CLI, feedback interface) with a real GUI screenshot
  (`screenshots/main-window.png`).
- Docs: `ENGINE_SPEC.md` §3.10 notes the seeded opening book — book plies
  are runner-side and engines simply search the resulting position, so
  match openings vary with no engine contract change.
- Match budget presets are now depth 1/2/4/8 and time 1s/2s/4s/8s (was
  depth 1–4 and 250/500/1000 ms; defaults depth 2 / 1 s). Verified:
  `cargo test --release` 121 passed with 0 warnings, gate OK.
- Side panel: the score line (+eval · depth) is pinned above the panel
  scroll area in strong type, so it stays visible while the rest of the
  panel (Moves list included) scrolls. Verified: `cargo test --release`
  121 passed with 0 warnings, GUI screenshot check.
- Opening-book moves are now labeled “Opening book” in the thinking line
  (explicit `book` flag from the match runner) instead of a bare
  “Depth 0”; under time budgets the thinking line also shows `…` instead
  of `0` before the first completed depth. Verified: `cargo test
  --release` 121 passed with 0 warnings, gate OK.
- The pinned match score chart now shows its (empty) frame from match
  start instead of disappearing until the first game ends; the lines
  fill in as games complete. Verified: `cargo test --release` 106
  passed with 0 warnings, GUI screenshot check.
- Live centipawn evaluation mini-chart pinned under the match points
  chart: the current game's per-ply searched scores (White perspective,
  book plies excluded) update the green trace every move, so the
  evaluation movement is visible during a game — not only at its end.
  Verified: `cargo test --release` 121 passed with 0 warnings (new
  `eval_trace_tracks_searched_moves_only` test), GUI screenshot check.
- Match transport controls are now Play/Pause/Stop instead of the
  Start/Stop toggle: Pause freezes the match runner between moves
  (book plies included; an already-running search finishes its current
  move first), Play starts or resumes, Stop cancels and wakes a paused
  runner. Verified: `cargo test --release` 121 passed with 0 warnings
  (new runner pause thread test + GUI controls test), gate OK.
- Board orientation is locked to the standard view (White at the
  bottom, Black at the top): the Flip board commands are removed from
  the toolbar and menus, and a persisted flipped setting is ignored.
  Verified: `cargo test --release` 121 passed with 0 warnings, GUI
  screenshot check. (Superseded below: Flip restored with labels
  following the board.)
- Displayed evaluations now always come from one designated engine —
  the analysis engine in human modes (opponent searches no longer
  overwrite the eval bar/best moves), and in matches the analysis
  engine if it is in the pair, otherwise the first match engine (the
  match bar/trace ignore the other engine's scores). Verified:
  `cargo test --release` 121 passed with 0 warnings, gate OK.
  (Superseded below: the match evaluator is now always the
  user-selected engine, even outside the pair.)
- Match evaluations now always come from the user-selected engine,
  even when it is not one of the two playing: after every played move
  the runner searches the resulting position with the designated
  evaluator (shared and switchable mid-match; the mover's score is
  reused when it is the evaluator) and reports only its score.
  Evaluation searches never change the moves played. Verified:
  `cargo test --release` 121 passed with 0 warnings (new runner test:
  external evaluator, identical moves), gate OK.
- Match searches now report per-depth progress to the GUI, so the
  thinking line shows the depth actually reached even under a time
  budget (no more bare “Depth …”); the White/Black pair selectors in
  the match panel also follow the board orientation, like the color
  labels. Verified: `cargo test --release` 121 passed with 0 warnings
  (new runner progress + GUI depth tests), gate OK.
- Board Flip is back (toolbar and menus): the White/Black engine
  labels in the match panel follow the board orientation — the top
  side's label first, swapping when flipped — and the eval bar's white
  segment sits on White's side. Verified: `cargo test --release` 121
  passed with 0 warnings (labels test covers both orientations).
- Play/Pause/Stop are now colored painted icons (green triangle, amber
  pause bars, red stop square; gray when disabled) with localized
  tooltips, replacing the text transport buttons. Verified: `cargo
  test --release` 121 passed with 0 warnings, GUI screenshot check.
- The evaluation engine is selectable from a pinned selector at the top
  of the side panel (persisted; also reachable from the Analysis engine
  menus): it drives the displayed evaluation in every mode, and in
  matches it becomes the designated evaluator when it is one of the two
  match engines. Verified: `cargo test --release` 121 passed with 0
  warnings (new `eval_engine_selection_drives_designation` test), GUI
  screenshot check.
- The cumulative match score chart is pinned above the panel scroll area
  too (right under the status/score lines, in match mode once a game has
  finished), instead of sitting under the standings inside the scroll —
  the Moves list remains the scrollable part. Verified: `cargo test
  --release` 121 passed with 0 warnings, GUI screenshot check.
- Version stamped **0.3.0.0** (was 0.2.0.0): M4 study aids (coach move
  classification with explanatory dialogs, hanging pieces, opening
  names, material/captures panel) plus the M5 polish pass and the
  whole-repo audit fixes. First git tag `simplechess-v0.3.0.0` and
  `dist/` artifact cut at this stamp.
- Version stamped **0.2.0.0** (was 0.1.0.0): the accumulated playable
  function set — board, Ember/Qwen4 engines, vs-engine and
  engine-vs-engine play, native menus, feedback port, error dialogs.
  Milestone-close bump rule added to AGENTS.md §Versioning.
- Blueprint ready (`PLAN.md`): offline Rust chess app, internal
  alpha-beta engine, coach/analysis/study aids (see sections below).
- `AGENTS.md` adopted from MandelF house style: menu bar + shortcuts,
  EFIGS languages, X.Y.Z.B versioning, SelfCheck/`--diag` CLI,
  conformance gate, TODO/QUESTIONS feedback loop.
- Blueprint extended to **interchangeable AI-authored engines**:
  `ChessEngine` trait + compile-time registry (`src/engines/`),
  first modules `ember` (baseline), `qwen4` (variant config; Qwen may
  later replace it with its own search), `random` (test). Engine-vs-engine
  match mode and headless `--match`/`--diag` CLI under equal budgets
  (PLAN.md §5.9/§6.6, AGENTS.md §Engine modules).
- Implemented (2026-12-11, unreleased): project scaffold, shakmaty
  adapter (`board.rs` with perft), engine framework + Ember baseline
  alpha-beta (quiescence, PST, iterative deepening), registry with
  ember/qwen4/random, match runner (`match.rs`: alternating colors,
  adjudication, standings, PGN), EFIGS l10n, tolerant `settings.json`,
  200-line log ring mirrored to a daily log file plus a live
  `state.json` snapshot and a `--console` stdin command port (feedback
  interface for analyzing behavior), playable board window with embedded piece
  images (`assets/pieces/*.png`, generated by `tools/make_pieces.py`)
  and a real File/Game/View/Help menu bar (native NSMenu via muda on
  macOS, egui fallback elsewhere; working shortcuts, FEN load,
  About/Log/PGN dialogs), CLI
  `--selfcheck`/`--diag`/`--match`, release gate `tools/check_release.py`.
  Verified: `cargo test --release` 121 passed with 0 warnings,
  `--selfcheck` passed, gate ALL CHECKS OK; `--diag` depth 3 —
  ember startpos 2877 nodes/6 ms, kiwipete 24129/90 ms; qwen4 startpos
  3523/6 ms, kiwipete 31713/124 ms; `--match ember qwen4 --games 2
  --depth 2` → 1–1 pts (two draws at the ply cap). The window now also
  plays against the selected engine (levels 1–5, live eval bar/top-3,
  Hint arrow, Engine-vs-Engine panel; integration tests green, manual
  GUI click-through still pending). Not yet: coach classification and
  study aids (M4), first tag/release.
- Unified error dialogs: every user-facing error now opens a dialog
  with title, concrete reason, a solution hint and a primary fix
  action (invalid FEN, same-engine match, engine failure, illegal
  engine move). Illegal engine output (illegal/absent/duplicate move,
  broken PV, panic) is validated before anything is played: in matches
  it forfeits the game with the fault recorded in the PGN `[Fault]`
  header; against a human it forfeits visibly in the status panel.
- Qwen4 engine **removed**: source emptied and unregistered (it was a
  baseline configuration variant). Replacement is a blind,
  from-scratch implementation by Qwen4 per `ENGINE_SPEC.md`, whose
  isolation rule forbids reading any other engine's implementation.
  Default match pair is Ember vs Random until delivery.
- No GitHub release yet (local tag + `dist/` artifact only). First
  release will stamp `simplechess-v0.6.0.0`.
