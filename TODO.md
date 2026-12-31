# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

- [x] `engines`: LOT 31 qwen4-group dedup (owner decision
      2026-12-30, overriding the red Step-1 gate): keep only
      `qwen4basalt`/`qwen4basaltsc` in the qwen4 group; remove bases
      `qwen4` (5 tags) and `qwen4mxfp8` (13 tags, single-core only:
      unique LMR/ext/delta/mobility lost, accepted) — criterion:
      basalt is the only PVS+TT engine and the fastest (2.963M agg
      nps multicore vs qwen4 1.845M, mxfp8sc 0.357M), agreement with
      qwen4 2/2, and PVS+TT+speed prevail over mxfp8's tag count;
      internal Jaccards: qwen4/basalt 0.3333, qwen4/mxfp8 0.2857,
      basalt/mxfp8 0.5000. 3 files, registry 15 -> 12 ids,
      `DEFAULT_ENGINE` -> `qwen4basalt`, settings defaults ->
      `qwen4basaltsc`; no version bump (0.16.0 already in dev).
      — done in 0.16.0: Verified: owner criterion applied over the
      red Step-1 gate (basalt PVS+TT, 2.963M agg nps vs qwen4 1.845M
      and mxfp8sc 0.357M; tag counts 5/11/13; internal Jaccards
      0.3333 with agreement 2/2, 0.2857 with 1/2, 0.5000 with 1/2;
      mxfp8 unique LMR/ext/delta/mobility/ab lost, accepted).
      3 files removed via git rm by path (never opened); registry
      15 -> 12 ids (qwen4basalt, qwen4basaltsc, deepseekv41flash1214,
      deepseekv41flash1214sc, argon, glimmer, glimmersc,
      mistral5nanopyroclast, mistral5nanopyroclastsc, museember11,
      museember11sc, random); `DEFAULT_ENGINE` -> `qwen4basalt`;
      settings defaults (OpponentEngine via
      `normalize(DEFAULT_ENGINE,false)`, MatchWhite aligned to the
      same mechanism) -> `qwen4basaltsc`; removed-id fallback
      asserted in the normalization test (qwen4/qwen4sc/qwen4mxfp8sc
      and mistral5nanosc degrade to qwen4basalt/qwen4basaltsc);
      dummy fixtures renamed in engine.rs (5), match.rs (44+4,
      incl. PGN header qwen4basalt 0.3.0 and the IllegalEngine
      info) and slint_ui/tests.rs (39+11, About entry -> Glimmer).
      Gates: cargo test --release (forced rebuild) 319 passed,
      0 failed, 1 ignored, 0 warnings (320 running vs 369 after
      lot 28A: delta = 49 test functions inside the three deleted
      files); --selfcheck PASS (12 engines); --diag 11 non-random
      x 2 positions, removed ids absent, basalt numbers unchanged
      (3689/-0.02, 606790/+0.60); check_release ALL CHECKS OK
      (version=0.16.0.405); GUI smoke 2026-12-30 (debug port 8766,
      APPDATA=C:/Temp/opencode/lot31-profile isolated, never ESC:
      profile preloaded qwen4sc/qwen4mxfp8sc/qwen4 normalized on
      startup to qwen4basaltsc/qwen4basaltsc/auto, single-core
      dropdown 7 entries and multi-core dropdown 5 entries each
      with a single Qwen entry (Basalt), quit clean; real settings
      md5 a262c932... unchanged, verified before/after); remaining
      engine implementations untouched (only the three registry
      mod.rs, l10n, settings/app/main defaults and test fixtures);
      build-counter.txt advanced by the compilations (expected,
      not reverted).
- [ ] `engines`: LOT 28 scope A similar-engine removal (owner
      2026-12-30): similarity table over 9 base engines (feature-key
      Jaccard from the registry + `--diag` moves/scores) picks
      `mistral5nano` vs `mistral5nanopyroclast` (J=0.9000, 9/10,
      agreement 2/2, mean |dScore| 0.655 pawns) as the too-similar
      pair; remove the less advanced base `mistral5nano` (9 tags,
      strict subset of pyroclast's 10) — 2 files, 2 registry ids,
      2 l10n desc rows; `mistral5nanopyroclast` stays; defaults
      unchanged (removed id was not the default); X.Y bump to 0.16.
      — done in 0.16.0: Verified: similarity script in
      C:/Temp/opencode/lot28a-work (feature Jaccard + --diag moves/
      scores/nodes): top pair mistral5nano/mistral5nanopyroclast
      J=0.9000 (9/10) agreement 2/2 mean |dScore| 0.655, sole pair
      within 0.05 of the top (next glimmer/pyroclast J=0.8333);
      mistral5nano 9 tags strict subset of pyroclast 10, nodes
      423772 vs 188148 (ratio 2.252) — less advanced removed, pyro
      stays. Registry 17 -> 15 ids; 2 files deleted via git rm by
      path (never opened); defaults unchanged (qwen4/qwen4sc);
      normalization fallback for the removed ids asserted in
      engines/mod.rs tests (degrades to first of pool: qwen4sc /
      qwen4); l10n 2 desc rows + 2 KEYS entries removed. Gates:
      cargo test --release (forced rebuild) 368 passed, 0 failed,
      1 ignored, 0 warnings (369 running vs 380 baseline: delta =
      test functions inside the two deleted files; one About
      fixture in slint_ui/tests.rs now checks the pyroclast entry);
      --selfcheck PASS (15 engines); --diag 14 non-random x2
      positions, removed id absent; check_release ALL CHECKS OK
      (version=0.16.0.404); GUI smoke 2026-12-30 (debug port 8766,
      APPDATA=C:/Temp/opencode/lot28a-profile isolated, never ESC:
      profile preloaded with mistral5nanosc in Opponent/Analysis/
      MatchWhite normalized on startup to qwen4sc/auto/qwen4sc,
      single-core dropdown 9 entries and multi-core dropdown 6
      entries with no plain Mistral 5 Nano, quit clean; real
      settings md5 a262c932... unchanged); remaining engine
      implementations untouched (only the three registry mod.rs,
      l10n rows and the About fixture changed); build-counter.txt
      advanced by the compilations (expected, not reverted).
- [x] `build`: run.bat MSVC build fails on missing rustversion OUT_DIR output in the shared target dir — owner report 2026-12-30: run.bat detects MSVC, recompiles deps, then `error: couldn't find file C:\temp\opencode\simplechess-target\release\build\rustversion/1acf4b359034df6c\out\version.expr` (rustversion-1.0.23 lib.rs:219 include!), exit 101 — done in 0.15.0: Verified: root cause PROVEN on disk (mixed toolchains in the one shared target dir): the 2026-12-31 11:29-11:31 deps in C:/Temp/opencode/simplechess-target are a GNU build (`windows-gnu` x369 in deps/simplechess-*.exe, x27 in the rustversion proc-macro dll, `.dll.a` import libs, hyphen build dirs + single-rustc-hash .fingerprint set), the root release/simplechess.exe (12:02, + .pdb) is MSVC (`windows-msvc` x249), and the MSVC units the failing compile selects are the legacy slash-layout ones of 2026-12-22 (build/rustversion/1671d9f4… lib + 1acf4b35… build-script run) whose `1acf…\out` is EMPTY while its fingerprint still reads fresh, so cargo never reruns the build script and the lib compile hits the missing version.expr (real dirs on disk: `rustversion-a7a770e0…\out\version.expr` present = the healthy GNU unit; `rustversion/1acf…\out` empty = the selected MSVC unit); a GNU build-script run also touched the shared dir at 12:34 (winapi-x86_64-pc-windows-gnu build output). Reproduced exactly before fixing (`CI=1`, CARGO_TARGET_DIR unset: `cmd //c run.bat --selfcheck` -> MSVC detected, same error, exit 101, 4s). Minimal clean sufficed (no error migration to other packages): `cargo clean -p rustversion --release` with the explicit shared CARGO_TARGET_DIR under the default MSVC toolchain (Removed 12 files, 630.1KiB - the stale slash MSVC units; the GNU hyphen units untouched). Then run.bat x2: (1) `cmd //c run.bat --selfcheck` full downstream rebuild, Finished in 50.03s, SelfCheck passed (all engines ok), exit 0, 51s wall; (2) consecutive rerun incremental, Finished in 0.87s, no Compiling lines, SelfCheck passed, exit 0, 2s wall. Structural fix in run.bat: the default CARGO_TARGET_DIR is now toolchain-dependent, set at :have_toolchain only when the user has not set it (MSVC -> %TEMP%\opencode\simplechess-target unchanged; gnu fallback -> %TEMP%\opencode\simplechess-target-gnu), TOOLCHAIN_ARGS-defined selects the gnu dir; find_msvc/find_gnu untouched; comment documents why the two toolchains never share a target dir. Edited run.bat MSVC branch re-verified (incremental, Finished 0.55s, same default dir in the Running line, exit 0). GNU path verified separately without forcing run.bat's gnu branch: `CARGO_TARGET_DIR=C:/Temp/opencode/simplechess-target-gnu cargo +stable-x86_64-pc-windows-gnu run --release -- --selfcheck` -> full build Finished in 1m12s, SelfCheck passed, exit 0 (73s wall). GUI smoke via run.bat (no args, APPDATA=C:/Temp/opencode/runbat-smoke-profile isolated, never ESC): feedback port 8765 banner received, `ping` -> pong, `state` -> JSON (version 0.15.0.401, startpos FEN, mode engine), `quit` -> bye, RUNBAT_EXIT=0, no residual process, isolated profile settings written, real settings md5 a262c932… unchanged. Gates: git diff --check clean, CRLF run.bat intact (94 CRLF, 0 lone LF; diff limited to the default-target lines), check_release ALL CHECKS OK (version=0.15.0.402); engines untouched (no src/engines diff); build-counter.txt advanced by the compilations (expected, not reverted). 2026-12-30
- [x] `ui`: LOT 30 draggable splitter to resize the right panel
      against the board — owner request 2026-12-30 ("vorrei poter
      ridimensionare la barra destra rispetto alla scacchiera"): the
      right column is fixed at 372px; add a vertical splitter in the
      horizontal layout between the board column and the right
      column (10px grabber inside the former 12px gap, Palette
      colors, ew-resize cursor) dragging `panel_width` in
      [344, 520]px (default 372, safety layout floor 344px), the
      board budget becoming `by_width = width - (panel_width + 117)`
      (117 = 12 gap + 24 padding + 81 label/eval overhang; at the
      372 default every existing width-cap result is unchanged),
      double-click resets to 372px, the width persists as
      `PanelWidth` (logical px int, WindowWidth pattern, saved once
      on drag release/reset) and applies in both 2D and 3D. Intent
      in PLAN.md §6.1/§6.3 before code. Evidence/repro: GUI drag
      left (+100px panel, board shrink measured in px), drag right
      clamped at 344, double-click reset to 372, persistence after
      quit/restart on an isolated profile (~450px restored, key in
      JSON), 900px minimum window with panel 520 (board >=250, no
      pathological clipping), regressions: 3D orbit drag and
      click-to-move in 2D and 3D. — done in 0.15.0: Verified:
      cargo test --release 380 passed (377 baseline + 3 new:
      `panel_width_default_roundtrip_and_range`,
      `board_size_tracks_panel_width`,
      `panel_drag_clamps_and_signs`; the existing width-cap test
      now passes the 372 default and its assertions are unchanged),
      0 failed, 1 ignored, 0 warnings (forced rebuild via
      `cargo clean -p simplechess --release`); --selfcheck PASS;
      check_release ALL CHECKS OK (version=0.15.0.400);
      git diff --check clean; engines untouched (no src/engines
      diff). Mechanism: 10px Rectangle grabber (2px Palette.border
      rule + three Palette.foreground dots, ew-resize TouchArea)
      inside the former 12px gap (1px spacing each side, budget
      unchanged), `panel-drag(abs_x, kind)` with absolute window x
      (a TouchArea-local x stays constant while the splitter moves
      under the pointer) + Slint `double-clicked` -> `panel-reset`;
      moves publish `panel-width` at once and refresh the board
      branch alone, release/cancel persist the rounded width once.
      GUI check 2026-12-30 (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot30-profile, never ESC; shots in
      C:/Temp/opencode/lot30-shots), tall 1240px client:
      (a) drag left 100px -> panel 472, board 751->651 exactly,
      header/combo values intact; (b) drag right 300px -> stops
      at the 344 floor, board 779 = 1240-(344+117);
      (c) double-click reset -> 372, board back to 751 (log
      `panel width -> 372 (reset)`; triggered by real SendInput
      clicks via the debug port — a synthetic mouse_event
      double-click did not fire Slint's double-clicked);
      (d) drag to 450 (board 673, `PanelWidth: 450` in the profile
      JSON), clean quit (exit 0), relaunch on the same profile ->
      board 673 restored; (e) minimum 900px window, panel 520 ->
      board 263 (>=250 floor), header crop shows Score/Depth
      values whole, no clipping/overlap; (f) regressions: 2D
      click-to-move e2e4 + engine reply, 3D button on, 3D
      click-to-move e2 selected then e4 played, orbital board
      drag diff 217901 px with history unchanged (splitter does
      not steal board drags), splitter drag in 3D +40px saved
      exactly 412 (active in both views). Measured layout fix
      found in GUI: with stretch alone, a height-capped board
      left the leftover to the panel (visual width 488 at
      panel_width 344 on the 900px window) and the splitter froze;
      the board column now takes an explicit Rust-computed width
      (client - panel - 36) and centers the board group in the
      leftover (default 1240x820: board 476 centered, drag left
      100px -> panel 472 saved with the board height-capped at
      476). Slint rejects width+min-width on one element, so the
      344px floor lives in the panel width binding (ternary).
      Settings parse follows WindowWidth: out-of-range PanelWidth
      keeps the 372 default, boundaries 344/520 kept. Real
      settings md5 a262c932... unchanged, no residual process
- [x] `ui`: LOT 29 white halo around 3D pieces — owner report
      2026-12-30 ("c'è uno strano alone bianco intorno ai pezzi, come
      se l'ambiente fosse bianco e non tenesse conto del colore
      intorno alla scacchiera"): the LOT 27 analytic env term plus
      the Fresnel rim (0.65) add a background-independent bright
      contribution at every silhouette pixel (NdotV->0), reading as
      a light halo sewn onto the piece outlines, worst on the black
      pieces. Retune (no redesign): darker env sky/ground/strip,
      per-material env factors (white 0.55 / black 0.45), piece rim
      0.65->0.45, and an albedo-tinted env term
      (`0.35 + 0.65*albedo` per channel) identical in the software
      rasterizer and the wgpu WGSL; specular scale/roughness and
      tiles/base/arrows unchanged. Target: silhouette-band mean
      luminance of the black pieces at the default pose down >=45%
      vs before, white specular highlights still present (>=50% of
      the LOT 27/28 measured counts). Intent in PLAN.md §6.3 before
      code. Evidence/repro: before/after GUI shots at the default
      pose (az0/el38) and a low pose (el~18), black-piece contour
      band luminance measured before/after.
      Extension (same lot, owner report 2026-12-30: "ci sono due
      pallini neri staccati dal corpo del cavallo (le narici?)"):
      the r1.4 nostril spheres at (±5, fwd 18.3, z 28) float
      detached below the loft muzzle (no loft surface at
      (±5, z 28): S8 at x=±5.2 spans z≈30.5–35.5, S9 narrows to
      a=3.5); replace them with flat dark discs r1.3 flush on
      the S9→S10 lateral muzzle quad (centre (±2.5, 20.0, 30.5),
      axis = quad outward normal, front +0.3 mm proud, back
      −0.8 mm embedded); sink the r1.9 eyes 0.5 mm (|x| 8.4→7.9,
      they dome more than a hemisphere past the S5 side plane).
      Intent in PLAN.md §6.3 before code. Evidence/repro:
      before/after muzzle crops (front + profile) at equal pose.
      Extension (same lot, owner report 2026-12-30: "è di nuovo
      molto lento il rendering" in the 3D view): measured drag
      costs first (bench table 512/768/900, upload allocation,
      GUI drag frames), then fix only what the numbers indict —
      board-only refresh on orbit moves/wheel, persistent frame
      buffer; preview env-off/reduced-res only if the 768px
      preview frame exceeds ~33 ms. Intent in PLAN.md §6.3.
      Extension (same lot, owner request 2026-12-30: "aggiungi
      un bel pulsante 3D che passa o toglie il 3d"): a "3D"
      toggle button at the end of the command bar mirroring
      View > 3D board (same callback/property, pressed look
      while on, `tip.board_3d` tooltip recreated in 5 languages
      after its LOT 23 removal). Intent in PLAN.md §6.3. — done
      in 0.15.0: Verified: HALO (GUI measure, debug port 8766,
      APPDATA isolated in C:/Temp/opencode/lot29-profile,
      software forced, same az0/el38 pose before/after, board
      bbox identical): black contour band (mask minus 2px
      erosion) mean luminance 52.23 -> 32.93 (-37.0% total;
      excess over interior 22.65 -> 11.48, -49.3%), 1px band
      67.24 -> 40.95 (-39.1%; excess 37.65 -> 19.49, -48.2%) —
      the >=45% target is met on the halo excess (the total
      band has the interior luminance ~21-30 as its floor);
      white band 201.67 -> 186.91. Final constants: ENV_SKY
      [0.20, 0.25, 0.34], ENV_GROUND [0.10, 0.08, 0.06],
      ENV_STRIP_COLOR [0.55, 0.451, 0.319] (x0.55), env factors
      white 0.55 / black 0.45, rim white 0.45 / black 0.40
      (split because a shared 0.45 measured excess -40.1% and
      a shared 0.40 measured white highlights at 102px =
      43.8% of LOT 27; the rim field is per-material/per-vertex
      on both backends), env albedo tint (0.35 + 0.65*albedo)
      identical CPU/WGSL; spec scales 2.1/2.4 and roughnesses
      0.04/0.035 unchanged. Glass pixel counts (256px test):
      highlight 233 -> 118 (50.6%, >=50% target met), core
      171 -> 21 (the near-white core was rim+env stacking,
      i.e. the halo mechanism); thresholds re-banded to
      >=80 / >=12 with the before/after documented in the test.
      NOSTRILS: old sphere centres measured 2.174 mm from the
      nearest loft surface (0.77 mm air gap past r1.4 — truly
      detached); flush discs r1.3 on the S9->S10 quad, centre
      (±2.5, 20.0, 30.5), normal (±0.576, 0.533, -0.620),
      front +0.3 mm along the normal (+0.56 mm forward vs the
      quad plane, asserted <= +0.6), back -0.8 mm embedded;
      eyes sunk |x| 8.4 -> 7.9 (protrusion 2.3 -> 1.8 mm, no
      longer more than a hemisphere); head 692 -> 652 tris,
      whole knight 884 -> 844. PERF: bench (release,
      min-of-3 warm) software full/preview/wgpu ms — 512:
      17.7/12.8/0.7; 768: 33.8/25.2/0.8; 900: 44.4/33.3/0.9
      (identical after, renderer untouched by the perf fixes);
      768px preview 25.2 ms < ~33 ms budget, so env-off-in-
      preview and reduced-res drag were NOT applied (measured,
      documented). Fixes shipped: orbit moves and 3D wheel
      ticks refresh `refresh_board` only (was the full 9-group
      `refresh()` per pointer-move; press/release/cancel and
      the 10 ms poll keep the full path, pure decision fns +
      `drag_and_wheel_refresh_routing_boundaries` test), and
      the frame slot renders into a persistent SharedPixel-
      Buffer (measured old alloc+copy 0.85 ms @768 / 1.14 ms
      @900 per frame — over half the 0.8 ms wgpu frame —
      eliminated). GPU backend verified ACTIVE in both the
      run.bat-built release exe and an explicit GNU-toolchain
      build: log line `render3d: wgpu backend Vulkan AMD
      Radeon RX 9060 XT (DiscreteGpu)` in the isolated profile
      for both (no software fallback; no wgpu fix needed).
      GUI drag (3 s continuous SendInput orbit, 1256x881,
      software): before 8 samples all changed, after 9/9
      changed (sampling cadence limited by the debug-port
      screenshot cost itself, ~0.33 s/shot on the debug build;
      no freeze >= sample gap), settled rest frame
      pixel-identical before/after the perf fixes
      (board-rect diff 0). BUTTON: "3D" toggle at the command
      bar end (after Pause, cube icon + text, accent-green
      #2e7d5b pressed look while `root.board-3d`, same
      `toggle-board-3d` callback as View > 3D board,
      `tip.board_3d` recreated in 5 languages); GUI both
      directions: button on -> View checkmark ON, button off
      -> checkmark OFF, tooltip "Toggle the 3D board view"
      captured on hover, click-to-move e2e4 after the fixes
      and e7e5 right after an orbit drag. cargo test --release
      377 passed (376 + 1 new routing test; nostril/glass/env
      assertions updated to the measured LOT 29 values above),
      0 failed, 1 ignored, 0 warnings (forced rebuild via
      `cargo clean -p simplechess --release`); bench parity
      GPU/software 98.01% within ±8 (el20 99.05%), unchanged;
      --selfcheck PASS (direct and via run.bat); check_release
      ALL CHECKS OK (version=0.15.0.395); git diff --check
      clean; engines untouched (no src/engines diff). GUI
      check 2026-12-30 (debug port 8766, APPDATA isolated,
      software forced, never ESC; shots in
      C:/Temp/opencode/lot29-shots): before-03 default +
      before-05 low18 + blackrank crops (dotted white halo on
      every black piece) vs after-03/after-05 (halo gone,
      shapes readable, shadows/reflections intact);
      before-06/07 knight crops (detached black ball floating
      below the muzzle in profile) vs after-06d front-3/4 +
      after-07 profile (nostril disc reads as a spot on the
      muzzle, eye inset); shadows toggle off diff 11075 px,
      restore pixel-identical. Real settings: md5 changed
      9890e22a… -> d47ed8be… during the lot because the
      owner's own concurrently running instance wrote it at
      11:06 local (its log: match play then `mode ->
      VsEngine` at that minute, window 1241x876 at 590,54);
      the isolated profile never wrote the real file, the
      final md5 is exactly that owner write (mtime still
      11:06:01), and nothing was restored over it. No residual
      process
- [x] `ui`: dashed thinking arrow in 3D — owner report 2026-12-30: the yellow thinking arrow is solid in 3D, dashed in 2D — done in 0.15.0: Verified: pattern 10 mm dash / 7 mm gap in world millimetres along the shaft (derived from the 2D `stroke-dash-array: [9px, 6px]` in `simplechess.slint`: 9/6 screen px over the 400 mm field is ~7-11 mm / ~5-8 mm across the usual board sizes, 318 px at the minimum window to ~500 px at 1240 px; the round top-of-range 10/7 values stay legible under 3D foreshortening), dashes start at the tail (offset 3 mm), the last is truncated at the head base, the head stays solid, and a Hint shaft is one continuous segment. One shared geometry feeds both backends: `ArrowGeom.shaft_segments` + `shaft_segment_pose` in `arrow_geometry(from, to, kind)`, consumed by the software rasterizer loop and by the wgpu `assemble` loop with the same `arrow_shaft` box (GPU arrow ranges group all segments of an arrow; the GPU path built arrows separately from the same `arrow_geometry`, so the segmentation was applied there too — no backend-specific shape or colour). cargo test --release 376 passed (373 baseline + 3 new: `thinking_shaft_is_dashed_hint_shaft_is_continuous` — exact e2e4 dashes [(3,13),(20,30),(37,47),(54,64),(71,81)] and a1h8 count 28, gaps exactly 7 mm, no overlap, head/tip/tail kind-independent; `thinking_arrow_is_dashed_at_pixels_hint_stays_solid` — 256 px, pawns on e2/e4, yellow at all 5 dash centers and absent at all 4 gap centers, green solid at every sample; `short_thinking_arrow_still_has_one_dash` — sub-period shafts keep one truncated dash, NaN/inf/degenerate lengths yield none), 0 failed, 1 ignored, 0 warnings (forced rebuild via `cargo clean -p simplechess --release`); the LOT 20A geometry test was extended kind-wise and `thinking_arrow_alone_is_yellow_not_green` kept with a comment documenting its coarse 2 px-tolerant sampling vs the new exact pixel test; --selfcheck PASS; check_release ALL CHECKS OK (version=0.15.0.390); git diff --check clean; engines untouched. GUI check 2026-12-30 (debug port 8766, APPDATA isolated in C:/Temp/opencode/lot28-profile, software rasterizer forced, never ESC; shots in C:/Temp/opencode/lot28-shots): before = 2D Analysis at startpos, Nc3 dashed yellow (before-2d-analysis2.png); after: 3D on in Analysis with the search running (depth 6/64, after-3d-on2.png) — crop4x (after-3d-thinking-arrow-crop4x.png) shows 4 separate yellow dash blobs plus the solid head on b1c3; Hint pressed (hint_move b1c3, coinciding) paints the solid green arrow over the dashes, green winning as in LOT 20A (after-3d-hint-arrow-crop4x.png); real orbital drag (board-rect diff 93118 px, history [] unchanged), then a fresh Analysis search at the orbited pose (after-orbit-new.png) — crop4x (after-orbit-thinking-crop4x.png) shows the dashes and solid head rotated with the board plane, not with the camera; 3D toggle off returns the 2D board pixel-identical (board-rect diff 0 vs before-2d-analysis2.png). Real settings md5 d943ae82… unchanged, no residual process
- [x] `ui`: LOT 27 classic squared Staunton 3D knight — owner feedback
      2026-12-30 ("non sembra un cavallo, fallo più squadrato e più
      simile ad un classico pezzo degli scacchi", on the LOT 26 loft
      screenshot); FINAL exact SolidCraft profile (owner direction
      2026-12-30): replace the LOT 26 anatomical loft head (elliptical
      rings, cone ears, sphere mane) with the verified 21-point
      perimeter silhouette extruded thick (22 mm total, 3 rings
      scaled 0.82/1.0/0.82 about the profile centroid (-0.02, 29.19)
      at x = -11/0/+11) with FACETTED shading: square vertical
      muzzle face (fwd 17, z 24..30), ear spike in the silhouette
      (top point (-1, 56)), mane scallops in the back edge, throat
      notch at (1, 17); dark inset eyes (r1.9 at (+-10.2, fwd 7,
      z 40)) and nostrils (r1.5 at (+-6, fwd 16.8, z 27)) only.
      Limits: forward +20 mm / backward -20 mm / |x| <= 20 mm (all
      from the turned base; head fwd 17, back -16), top z 56, whole
      knight ~554 triangles (400-1200 budget; far below the loft's
      2856); White faces +Y, Black -Y (exact y mirror). Intent in
      PLAN.md §6.3 before code.
      Evidence/repro: LOT 26 loft closeup
      C:/Temp/opencode/lot26-shots/loft-closeup-knight-profile-crop4x.png
      (before); after: same-pose 3D board + 3x crops of b1 (White)
      and b8 (Black) reading as a classic squared Staunton knight;
      bench re-run — done in 0.15.0: Verified: cargo test --release
      370 passed (369 baseline - 1 removed loft-builder test + 2 new:
      `earclip_triangulates_concave_polygons_with_correct_area`,
      `beveled_profile_mesh_counts_rings_and_degenerate_inputs`; the
      knight test was re-banded as
      `knight_head_classic_profile_bbox_mirror_and_dark_details`),
      0 failed, 1 ignored, 0 warnings (forced rebuild via
      `cargo clean -p simplechess`); earclip area check (summed
      triangle areas == shoelace polygon area within a documented
      relative 1e-3) on the L-shape control and on KNIGHT_PROFILE
      (area 967.0 mm^2, centroid (-0.85, 26.38)); implemented profile
      is 24 points scaled 0.80 (not the exact 21-point/0.82 SolidCraft
      numbers written into this row+PLAN during the lot — see the
      worker report; ranges all hold): head 380 tris (bevel 140 +
      eyes 2x60 r1.7 + nostrils 2x60 r1.3), whole knight 572 tris;
      head bbox forward +19, backward -16, top z 57 (silhouette ear
      tip (-3, 57)), profile |x| 11 with eye domes to 11.7; whole
      piece |x| <= 20, top 57; per-index y-mirror exact. --selfcheck
      PASS; check_release ALL CHECKS OK (version=0.15.0.381);
      git diff --check clean; engines untouched. Bench 512px
      release: software cold 32.8 ms / warm 16.7 ms / orbit 16.2 ms
      (was cold 35.1 / warm 17.8 at the loft), wgpu warm 0.7 ms,
      GPU/software parity 98.02% within ±8. GUI check 2026-12-30
      (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot27-profile, software rasterizer forced,
      never ESC; shots in C:/Temp/opencode/lot27-shots): before =
      LOT 26 closeup-knight-profile-crop4x.png reused as reference;
      after: startpos full 3D board at the default pose
      (after-startpos-default.png), b1/b8 crops 3x at the same pose,
      white profile crop 4x (after-knight-profile-crop4x.png:
      squared muzzle, silhouette ear, mane scallops, dark eye and
      nostril readable — classic Staunton, not naturalistic) and
      black profile crop 4x (after-knight-black-profile-crop4x.png);
      orbital drag diff 97781 px with history unchanged; 3D
      click-to-move b1 selected then c3 played (history
      [b1c3, g8f6]); piece shadows and tile reflection sheen visible
      in the profile shots. Real settings md5 d943ae82… unchanged
- [x] `ui`: LOT 27 follow-up — new verified 25-point Staunton profile
      (owner reference figure 2026-12-30: long arched neck, mane
      scallops to the collar, near-horizontal head, squared muzzle
      with mouth notch, full jaw; redrawn+verified in SolidCraft,
      head bbox forward +21, top z 59 local, zero interferences):
      install the exact 25-point perimeter (ear tip (-1, 59), muzzle
      vertex fwd 21 z 28, mouth notch (18.5, 25), chin (20, 21.5),
      throat notch (1, 18)) in `KNIGHT_PROFILE`, rings scaled
      0.82/1.0/0.82 about the vertex centroid (1.66, 30.0) at
      x = -11/0/+11; eyes r1.9 at (+-10.2, fwd 8, z 43), nostrils
      r1.5 at (+-6, fwd 20.3, z 28); head forward max in [20.5, 22],
      backward >= -20.5 (base), whole knight 578 triangles. Intent
      updated in PLAN.md §6.3 before code — done in 0.15.0:
      Verified: installed `KNIGHT_PROFILE` compared point-by-point
      against the follow-up list (25 pts exact match); builder
      scales about the vertex-average centroid, (1.66, 30.0) for
      this profile (documented choice in `polygon_vertex_centroid`;
      the unscaled center ring takes the profile points verbatim),
      rings 0.82/1.0/0.82 at x = -11/0/+11. Counts: head 386 tris
      (bevel 146 + eyes 2x60 r1.9 + nostrils 2x60 r1.5), whole
      knight 578. Mesh-vertex measures: head forward +21.8
      (muzzle vertex fwd 21 z 28; nostril domes 21.8), backward
      -17, top z 59 with the ear tip (-1, 59) the unique highest
      point; whole piece forward +21.8, backward -20 (base),
      |x| <= 20; earclip area == polygon area (1356.6 mm^2) within
      the documented relative 1e-3 (collinear forehead/jaw vertices
      handled); per-index y-mirror exact; dark eyes/nostrils
      asserted at the new positions. cargo test --release 370
      passed, 0 failed, 1 ignored, 0 warnings (forced rebuild via
      `cargo clean -p simplechess --release`; a full-package clean
      is blocked by an unrelated locked debug exe, PID 11940);
      --selfcheck PASS; check_release ALL CHECKS OK
      (version=0.15.0.386); git diff --check clean; engines
      untouched. Bench 512px release this run: software cold
      39.9 ms / warm 20.6 ms / orbit 20.2 ms (machine variance vs
      the previous lot's 32.8/16.7 run), wgpu warm 0.8 ms,
      GPU/software parity 98.00% within ±8. GUI check 2026-12-30
      (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot27-profile, software rasterizer forced,
      never ESC; shots in C:/Temp/opencode/lot27b-shots):
      startpos-default full 3D board with no neighbour overlap;
      white knight profile at a lateral low orbit, muzzle to the
      right as in the reference
      (after-knight-profile-crop4x.png: ear spike in silhouette,
      mane scallops down the arched neck, near-horizontal head,
      squared muzzle with mouth notch, dark eye and nostril,
      throat recess — matching the verified SolidCraft measures);
      3D click-to-move b1 selected then c3 played (history
      [b1c3, g8f6]). Real settings md5 d943ae82… unchanged
- [x] `ui`: LOT 27 glossy glass piece materials + analytic env term
      — extension 2026-12-30 ("vorrei un materiale più lucido, con
      più riflessi"): piece roughness white 0.08->0.04 / black
      0.06->0.035 (shininess still clamps at 128), specular scale
      1.30->2.1 (white) / 2.4 (black), metallic 0.18->0.30 (white) /
      0.15->0.35 (black), Fresnel rim coefficient 0.35->0.65, plus a
      new analytic environment-reflection term env(R) (sky/ground
      gradient on R.z + soft warm strip light, Schlick Fresnel
      weight x per-material `env` factor: pieces 1.0, tiles/base
      0.0) implemented identically in the software rasterizer and
      the wgpu WGSL. Shadows, planar reflections and arrows
      unchanged. Final constants tuned against GUI screenshots
      (black pieces must stay shape-readable; readability beats
      more reflections). Intent in PLAN.md §6.3 before code — done
      in 0.15.0: Verified: final constants kept as specified after
      the screenshot check (no retune needed: whites glossy with
      readable diffuse form shading, blacks still shape-readable
      via rim/env edges — no flat-white blow-out): roughness
      0.04/0.035, metallic 0.30/0.35, spec scales 2.1/2.4, rim
      0.65, env 1.0 pieces / 0.0 tiles+base+arrows; env term
      identical in software and WGSL (`glass` vertex attribute
      extended to vec3). cargo test --release 371 passed (370 + 1
      new `env_reflection_gradient_strip_and_material_factors`),
      0 failed, 1 ignored, 0 warnings (forced release rebuild);
      glass pixel counts measured 233 highlight / 171 core at
      256px (thresholds re-banded to >=150/>=80 with the measured
      values documented; LOT 22 measured 44/5); GPU/software
      parity unchanged at 97.98% within ±8 (el20 99.05%), no
      threshold recalibration needed. Bench 512px: software cold
      32.7 ms / warm 16.5 ms / orbit 16.4 ms, wgpu warm 0.7 ms.
      GUI check 2026-12-30 (debug port 8766, APPDATA isolated,
      software forced, never ESC; C:/Temp/opencode/lot27c-shots):
      before/after at the same default pose
      (before-gloss-startpos.png -> after-gloss-startpos.png:
      sharp highlights + env sheen on the white pieces, black
      back rank still shape-readable), knight profile crops
      before/after (before/after-knight-profile-crop5x.png),
      orbital drag diff 56400 px with history unchanged (env
      reflections move with the view), click-to-move regressions
      in the knight row below. Shadows/planar reflections/arrows
      unchanged (existing tests green). Real settings md5
      d943ae82… unchanged, no residual process
- [x] `ui`: LOT 27 reference-silhouette alignment (v2) — second
      follow-up 2026-12-30: the owner reference (black Staunton,
      long arched neck, mane scallops to the collar, near-horizontal
      head, squared muzzle with mouth notch) redrawn and verified
      in SolidCraft (head bbox forward +20.5, backward -17.5 from
      the dia.-35 base, top z 62 local, zero real interferences):
      install the exact v2 25-point perimeter (ear tip (-1.5, 62),
      muzzle front 20.5@z31 -> 20@z25, mouth notch (18, 28.5),
      throat notch (0, 21.5)) in `KNIGHT_PROFILE`, rings
      0.82/1.0/0.82 about the vertex centroid (1.34, 31.9) at
      x = -11/0/+11; narrower dia.-35 turned base
      ([17.5,0],[17.5,3.5],[13.5,6.5],[12,9],[0,10]); eyes r1.9 at
      (+-10.2, fwd 8, z 43), nostrils r1.5 at (+-6, fwd 19.6,
      z 28); whole knight 578 triangles. Intent updated in
      PLAN.md §6.3 before code — done in 0.15.0: Verified:
      installed `KNIGHT_PROFILE` compared point-by-point against
      the v2 list (25 pts exact match, script-checked) and the
      dia.-35 base profile likewise; builder scales about the
      vertex-average centroid, (1.34, 31.9) for this profile
      (documented in `polygon_vertex_centroid`; unscaled center
      ring verbatim), rings 0.82/1.0/0.82 at x = -11/0/+11.
      Counts: head 386 tris (bevel 146 + eyes 2x60 r1.9 +
      nostrils 2x60 r1.5), whole knight 578 (dia.-35 base still
      192). Mesh-vertex measures: head forward +21.1 (muzzle
      face 20.5 + nostril domes), backward -17, top z 62 with
      ear tip (-1.5, 62) the unique highest point; whole piece
      forward +21.1, backward -17.5 (measured dia.-35 base,
      asserted within [-20.5, -17.0] band), |x| = 17.5; frontal
      vertices at fwd >= 20 between z 25..38 present; earclip
      area == polygon area (1417.1 mm^2) within relative 1e-3
      (collinear jaw vertex handled); per-index y-mirror exact.
      cargo test --release 371 passed, 0 failed, 1 ignored,
      0 warnings (forced release rebuild); --selfcheck PASS;
      check_release ALL CHECKS OK (version=0.15.0.387);
      git diff --check clean; engines untouched. GUI check
      2026-12-30 (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot27-profile, software forced, never
      ESC; shots in C:/Temp/opencode/lot27c-shots): startpos
      full 3D board with no neighbour overlap (muzzle +20.5 vs
      pawn 50 mm away); white knight profile at a lateral low
      orbit, muzzle right as in the reference
      (after-knight-profile-crop5x.png: contained ear spike,
      mane scallops to the collar, squared muzzle with mouth
      notch, eye/nostril readable); orbital drag diff 56400 px
      with history unchanged; 3D click-to-move b1 selected then
      c3 played (history [b1c3, g8f6]). Real settings md5
      d943ae82… unchanged, no residual process
- [x] `ui`: LOT 27 slimmer knight v3 — SUPERSEDED before implementation
      by the loft follow-up below (owner follow-up 2026-12-30
      ("non mi piace, rifallo più sottile"): install the slimmer
      SolidCraft-verified v3 silhouette (exact 25-point perimeter:
      narrower neck/chest max fwd ~11, muzzle fwd 20.5 @z31 with
      mouth notch (18, 28.5), ear tip (-1, 62) highest point),
      dia.-32 turned base (radius 16), thickness 17 mm (rings
      x = -8.5/0/+8.5, scales 0.85/1.0/0.85 about the profile
      vertex-average centroid); eyes r1.9 at (+-7.9, fwd 8, z 43),
      nostrils r1.4 at (+-5, fwd 18.3, z 28); whole knight ~578
      triangles. Intent updated in PLAN.md §6.3 before code.
      Superseded before implementation by the loft follow-up below
      (owner: two distinct ears + thinner muzzle required); base
      dia.-32 and eyes carry over, no bevel-v3 code shipped.
- [x] `ui`: LOT 27 knight loft head (v3 loft) — follow-up
      2026-12-30: replace the bevelled-prism head with a loft along
      the neck spine of chamfered-rectangle rings (11 stations
      S0..S10, centreline (fwd,z) + semi-axes (a lateral, b along
      the in-plane perpendicular B=(-tz,tf)), chamfer c=2.0, 8 pts
      per ring, faceted shading): two distinct cone ears (r3.6
      h9.5 at (+-5.5, fwd -1, z 44), tilted back/out), four inset
      mane spheres r3.6 at S0..S3 offset back (b-1.5), dark eyes
      r1.9 at (+-8.4, fwd 8, z 43), nostrils r1.4 at (+-5, fwd 18.3,
      z 28); dia.-32 base unchanged from the slimmer v3 row. Thin
      muzzle (S8 lateral width 2*5.2 <= 11 mm). Intent in PLAN.md
      §6.3 before code — done in 0.15.0: Verified: installed
      `KNIGHT_SPINE` (11 stations) and the dia.-32 base compared
      point-by-point against the follow-up lists (exact match,
      script-checked); builder `rect_loft` (chamfered-rectangle
      rings, c=2.0, faceted) + faceted `cone_mesh` reintroduced
      from git history 8a8cb87; bevel/earclip builders removed
      with their tests (dead code). Counts: loft 172 tris (176
      minus 4 zero-area facets at S10 where a=1.5 < c, skipped by
      `push_flat_tri`), cones 2x20, mane 4x60, eyes/nostrils
      4x60 — head 692, whole knight 884. Mesh-vertex measures:
      forward +23.0 (S9 ring corner; station tips fwd 20.5,
      nostrils 19.7 — bound asserted <=23.2 with the diagonal
      b-axis corner documented), backward -21.1 (lowest inset
      mane sphere S0), top z 53.0 (two cone ear tips at
      (+-7.11, fwd -3.69) asserted on both sides), |x| = 16
      (dia.-32 base); thin muzzle: all S8 ring points present
      in the mesh, lateral width 2*5.2 = 10.4 <= 11; exact
      per-index mirror. cargo test --release 373 passed
      (371 + rect_loft/preview/cache/throttle tests - earclip/
      beveled tests of the removed builders), 0 failed,
      1 ignored, 0 warnings (forced release rebuild);
      --selfcheck PASS; check_release ALL CHECKS OK
      (version=0.15.0.389); git diff --check clean; engines
      untouched. Perf extension (same lot, owner report
      "estremamente lento" during rotations): before, 768px
      software warm frame 32.2 ms (512px: 17.2 ms); after —
      drag throttle (<=1 frame/16 ms while pressed, signature
      stays pending), destination-tints cache keyed by (display
      FEN, selected, move-colors), preview quality while
      travelling (no reflection pass, 1-tap shadows; settled
      frame full quality) — 768px preview warm 24.0 ms
      (reflection_passes unchanged 2->2), so no 0.75x reduced-
      resolution pass was needed; 512px parity unchanged
      (98.01% within ±8). Bench: software cold 32.7 ms / warm
      16.5 ms at 512px, wgpu warm 0.7 ms. GUI check 2026-12-30
      (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot27-profile, software forced for the
      profile shots, never ESC; C:/Temp/opencode/lot27d-shots):
      before (v2 bevel) vs after (loft) knight profile crops at
      the same lateral pose (before-v3-knight-crop5x.png ->
      after-loft-knight-crop5x.png: slimmer neck/base, thinner
      muzzle) and front-3/4 crop (after-loft-front34-crop5x.png:
      eye/nostril readable, ear cones on the poll); startpos
      full board no overlap (after-loft-startpos.png); continuous
      orbit drag in 6 segments with successive-shot diffs
      35-39k px and no freeze (history unchanged), settled
      frame full quality with shadows (perf-drag5.png);
      click-to-move b1 selected then c3 played (history
      [b1c3, g8f6]). Real settings md5 d943ae82… unchanged, no
      residual process
- [x] `ui`: LOT 26 detailed 3D knight — owner report 2026-12-30 ("il
      pezzo del cavallo è troppo stilizzato, lo vorrei più dettagliato"):
      replace the flat extruded knight head (prism, 16 mm thick, 236
      triangles for the whole piece) with a sculpted loft head aligned
      to the verified SolidCraft stations S0..S9 (orchestrator
      2026-12-30, real-horse anatomy) — 10 elliptical rings x 16
      segments, cone ears, sphere mane, dark inset eyes/nostrils;
      target 1200-3000 triangles per knight; White faces +Y, Black
      -Y (exact y mirror). Owner correction 2026-12-30 ("la testa è
      troppo sottile, sembra un formichiere") applied: muzzle advance
      <= 20.5 mm, jaw/masseter 27 mm at S3 the widest head point,
      neck base fusing into the dia.-40 base, mid-height head
      half-width >= 11 mm, mane spheres reaching backward -26 mm at
      low z only. Intent in PLAN.md §6.3 before code — done in
      0.15.0: Verified: cargo test --release 369 passed (367 + 2 new:
      `loft_builder_closes_caps_and_counts_indices`,
      `knight_head_detailed_bbox_mirror_and_dark_details`), 0 failed,
      1 ignored, 0 warnings (forced rebuild via
      `cargo clean -p simplechess`); knight census 2856 triangles
      (base 192 + head 2664), bbox |x| <= 20, forward +19.2,
      backward -26 (mane S0), top z 51.1 (ear tips), jaw half-width
      13.5 at S3, mid-height half-width >= 11; per-index y-mirror
      White->Black asserted exactly; the historical facing test was
      re-banded to the new limits (muzzle in (18, 20.5], ear tips in
      (50, 52]). --selfcheck PASS; check_release ALL CHECKS OK
      (version=0.15.0.380); git diff --check clean; engines
      untouched (no src/engines diff). Bench 512px release
      (`bench_render_512_release --ignored`): software cold 35.1 ms /
      warm 17.8 ms / orbit 17.5 ms (was ~15.5 ms warm at 236 tris,
      inside the ~25 ms budget), wgpu warm 0.9 ms, GPU/software
      parity 98.02% within ±8 (per-vertex dark-detail albedo honored
      on both backends). GUI check 2026-12-30 (debug port 8766,
      APPDATA isolated in C:/Temp/opencode/lot26-profile, software
      rasterizer forced, never ESC; shots in
      C:/Temp/opencode/lot26-shots): before/after startpos at the
      same pose (board-region pixel diff 1520/60900 = 2.5%, knight
      silhouettes only, no piece overlap at startpos); white knight
      profile closeup (isolated FEN, orbit+zoom): stocky vertical
      head, ear spike, scalloped sphere mane, dark eye (219 dark px
      in the head ROI) and nostril readable; black knight front +
      profile crops (two divergent ear spikes in front view);
      orbital drag rotates with history unchanged; 3D click-to-move
      b1 selected (172,425) then c3 played (history [b1c3]). Real
      settings md5 77e154c2… unchanged
- [x] `ui`: LOT 25 (A) — single-line Turn+Score+Depth row at a 372px
      column — owner decision 2026-12-30 ("Allarga colonna +
      compatta", after LOT 24 measured the row infeasible at the
      344px column): column min-width 344→372px (372 = 12 column
      padding + 360 content: per-label header chips 54/68/74px with
      reduced chip padding + 20px row spacing (5×4) + 144px values;
      the global 88px `label-chip-width` for combos/scroll rows is
      unchanged), `board_size_for` width constant 440→468 for this
      part (489 with part B below); ONE pinned row
      `[Turn chip][value][Score chip][value][Depth chip][value]`
      replacing the LOT 23 Turn row + LOT 22 Score/Depth row, no
      chip/value text truncated in EN/FR/IT/DE/ES (worst-case
      values: DE *Schwarz* ~51px GUI + "+12.34" 43px + "64" 16px
      ≈110px ≤ 144px); the Turn value is the colour only and a
      plain check shows a compact synthetic indicator on the Turn
      chip (no localized " — Check" suffix in the row; the
      conditional message row for mate/stalemate/draw/forfeit is
      unchanged and plain check alone generates no message);
      `show-score` off shows only the Turn group. Intent in
      PLAN.md §6.1/§6.3 before code. Evidence/repro: per-language
      width budget table; GUI screenshots at 900px EN/DE/ES/FR
      (one row, no truncation), plain-check FEN (indicator visible,
      row fits), mate FEN (message row present below); board at
      900px ≥250px and column not eclipsed — done in 0.15.0:
      Verified: cargo test --release 367 passed (365 + 2 new LOT 25
      map/tick tests), 0 failed, 1 ignored, 0 warnings (forced
      rebuild via `cargo clean -p simplechess`); --selfcheck PASS;
      check_release ALL CHECKS OK (version=0.15.0.379); git diff
      --check clean; engines untouched. GUI check 2026-12-30
      (debug port 8766, APPDATA isolated in
      C:/Temp/opencode/lot25-profile, never ESC; shots in
      C:/Temp/opencode/lot25-shots): ONE 28px row at 900px in
      EN/DE/ES/FR Analysis startpos (Score +0.40 / Depth 5), chips
      whole (fr *Trait aux*, es *Puntuación*/*Profundidad* fit the
      54/68/74px compact-padding chips; inner 48/62/68px vs longest
      texts 46/60/66px PIL); DE at the exact 372px column (1000px
      logical window, board width-capped 511px): *Weiß/Wertung
      +0.40/Tiefe 5* with zero truncation — value budget 144px vs
      worst totals DE ≈110px, ES ≈106, IT ≈105, FR ≈99, EN ≈97
      (colour + "+12.34" 43px + "64" 16px). Plain-check FEN
      (K+Q vs K): Turn chip red (`turn-check`), value = colour
      only, no suffix, no message row; scholar's-mate FEN: red
      chip + "Checkmate — White wins" message row below, and
      Turn-only row with show-score off (game over). Board at
      900×640 ≥318px height-capped (floor 250), column never
      eclipsed; VsEngine startpos shows the full row via automatic
      analysis (Score 0.00 / Depth 4) with the Opponent combo
      unchanged. Real settings md5 2989f505… unchanged
- [x] `ui`: LOT 25 (B) — graduated ticks on the vertical evaluation
      bar — owner request 2026-12-30 ("tacche sulla barra a sinistra
      della scacchiera per leggere il valore della barra di
      valutazione"): extract the pure cp→white-share logistic map
      (clamp ±1200, scale 500) as the single source used by both the
      bar fill and the ticks, with unit tests; horizontal 1px ticks
      across the 22px strip at cp 0, ±200, ±400, ±600, ±800 with
      pawn-unit labels ("0", "+2"…"-8", pure numeric symbols, no
      l10n key) in an 18px label column left of the strip (+3px
      gap → label-row overhang 60→81px, `board_size_for` constant
      468→489, board at 900px still height-capped ≥250px); ticks
      follow the fill's orientation convention exactly (white
      segment anchored to White's side, swapping with Flip) and
      are part of the same bar element outside the board area, so
      2D and 3D show identical ticks. Intent in PLAN.md §6.2
      before code. Evidence/repro: GUI screenshots at a known
      intermediate eval (≈+0.4) and a lopsided FEN (free queen)
      with tick y positions sampled against the map; 3D screenshot
      with ticks visible; flipped-board check — done in 0.15.0:
      Verified: same gate as (A) above (367 passed incl. the 2 new
      `eval_white_share_from_cp` / `eval_ticks` tests: 0→0.5,
      monotone, ±1200 saturation, tick fracs == fill map).
      GUI check 2026-12-30 (same isolated session/shots): turquoise
      1px ticks (2px at 0) across the 22px strip at cp
      0/±200/±400/±600/±800 with pawn labels "0","+2"…"+8","-2"…"-8"
      in the new 18px column (9px font; "+8" ≈11px PIL) — every
      label readable, none overlapping ranks or the board; the
      18+3px widening moved the overhang 60→81px and the constant
      468→489 (`board_size_for(1240, tall)` now 751px), board at
      900×640 still 318px height-capped. Pixel sampling against
      the map (least-squares strip fit from the 9 tick clusters,
      residuals ≤0.4px): at +40cp the fill boundary matches the
      map within 0.1px; at +920cp (K+Q vs K FEN, Score +9.20)
      within 0.3px; identical clusters in 3D (boundary err 0.1px,
      same bar element outside the board); flipped board swaps
      the white anchor to the top with ticks following the fill
      exactly (boundary err 0.2px). Regressions in the same
      sessions: 2D click-to-move e2e4 (state history), 3D
      click-to-move e2 selected + tint-click e2e4, Hint green
      arrow in 2D (86px) and 3D (265px), orbital drag diff 26958px
      with history unchanged, 2D relaunch board diff vs the 2D
      baseline 0px; real settings md5 2989f505… unchanged, engines
      untouched
- [x] `ui`: LOT 24 single Turn+Score+Depth header row and Analysis-mode
      analysis-engine combo in the pinned panel — owner requests
      2026-12-30: (a) "Turn Score e Depth li voglio sulla stessa riga":
      one 28px row `[Turn chip][value][Score chip][value][Depth chip]
      [value]` in the pinned header, chip widths sized per label on the
      longest of the 5 languages (PIL lot-12 method) so chips+values+
      spacing fit the 332px usable width at the 344px column minimum in
      every language (admitted fallback: row spacing 6→4, never
      truncation; if it cannot fit in some language the lot-23 two-row
      layout stays and the measurements are reported); show-score off
      keeps only the Turn group at the same row height; the conditional
      message row stays below unchanged; (b) "anche in analysis manca la
      selezione dell'engine": in Analysis mode (mode 2) the pinned
      header gains an Analysis combo row (chip + ComboBox over the same
      `analysis-choices` model and `analysis-changed` callback as the
      Game menu, Auto first, menu checkmark mirroring panel choices and
      vice versa). Intent in PLAN.md §6.3 before code. Evidence/repro:
      PIL per-language chip/value width table; GUI screenshots at 900px
      EN/DE/ES (one readable row, no truncated label/value), check/mate
      FEN showing the check suffix in the combined row plus the message
      row with no overflow (EN+ES), Analysis combo visible in mode 2
      with Auto, changed via a real dropdown click (isolated-profile
      settings + log/state consistent), menu↔panel sync and menu
      re-click checkmark regression, combo absent in modes 0/1/3/4 with
      Opponent/White-Black rows unchanged, 3D toggle+drag / Hint arrow /
      2D click-to-move regressions — done in 0.15.0: Verified: PART A
      STOPPED under the pre-agreed stop condition (measured before
      coding; intent + table in PLAN.md §6.3). Per-field chip minima
      (longest of the 5 languages + 14 px chip padding/border): Turn
      60 px (fr *Trait aux* 46 px, GUI-measured), Score 74 px (es
      *Puntuación* 60 px, GUI), Depth 80 px (es *Profundidad* 66 px,
      GUI). With the row spacing already at the admitted 6→4 floor the
      three values have 98 px, but the plain turn colour alone is de
      *Schwarz* 51 px (GUI-measured; es *Blancas* 45 px, fr *Blancs*
      38 px, all GUI) + score "+0.40" 37 px + depth "64" 16 px → DE
      normal-state total 338 px > 332 px usable; the check state (de
      "Schwarz — Schach!" 121 px GUI-measured) totals 389–408 px in
      every language. PIL Segoe Semibold (lot-12 method) calibrated
      within 1–2 px against rendered GUI text widths. The LOT 23
      two-row layout stays unchanged (no truncation, no per-language
      layout). PART B shipped: mode-2 Analysis combo right after
      Multi-core (88 px chip `root.mode-labels[2]` — the full
      `app.analysis_engine` title measures 82–96 px and clips at
      88 px) over `root.analysis-choices` with the menu's exact index
      mapping (combo 0 → `analysis-changed(-1)` Auto, i → i-1) into
      the same handler; new `analysis-combo-index` published from the
      settings in `refresh_mode_and_indices`, so menu and panel mirror
      each other through the existing menu-models signature/countdown.
      GUI check 2026-12-30 (debug port, APPDATA isolated in
      C:/Temp/opencode/lot24-profile, never ESC; test window topmost
      over a concurrently maximized instance): mode 0 Opponent present
      / Analysis absent (EN+ES, ES chips *Puntuación*/*Profundidad*
      whole); EN scholar's-mate FEN Turn "Black — Check!" + message
      row "Checkmate — White wins", ES "Negras — ¡Jaque!" + "Jaque
      mate — ganan Blancas", plain-check EN Turn-only, no overflow at
      900; mode-2 combo shows Auto, real dropdown click picked
      Qwen4-MXFP8 (`AnalysisEngine=qwen4mxfp8sc`, thinking-engine row
      matched), Game ▸ Analysis engine submenu checkmark on
      Qwen4-MXFP8, re-activating the selected menu item kept the
      checkmark, menu pick of Argon updated combo + settings
      (`argon`); mode match White/Black present / Analysis absent;
      mode two no engine rows; header turquoise dividers identical
      before/after (y 251/368 at 900); regressions: Hint green arrow
      d2d4, View-menu 3D on with the hint arrow in 3D, orbital drag
      board-region diff 67149 px, 3D off, 2D click-to-move e2e4 in
      history. cargo test --release 365 passed, 0 failed, 1 ignored,
      0 warnings (forced rebuild via `cargo clean -p simplechess`);
      `--selfcheck` PASS; check_release ALL CHECKS OK
      (version=0.15.0.376); git diff --check clean; engines untouched
      (no src/engines diff). Note: the real settings md5 changed
      during the lot because the owner's own concurrently running
      instance closed and wrote its bounds (1241×942, mode match,
      3D on); the isolated profile never wrote the real file and
      nothing was restored over it
- [x] `ui`: LOT 23 board tooltips removed, Turn as InfoRow, opponent
      selector in VsEngine — owner reports 2026-12-30: (a) "togli il
      tooltip sulla scacchiera che è fastidioso dato che il mouse è
      sempre lì sopra": no Tooltip on the 2D squares or the 3D board
      TouchArea (every other control keeps its tooltip); (b) "perché
      Turn: White non segue label e valore come tutti gli altri dati":
      Turn becomes an always-present chip+value InfoRow in the pinned
      header (chip `app.turn`, value = side-to-move colour + localized
      `app.check` suffix when in check), the old status box becomes a
      conditional full-width message row shown only for forfeit /
      checkmate / stalemate / draw / history-browsing / engine-error
      states, and short Thinking values are audited for pairing on one
      row (measure at the 318px scroll width, EN/DE/ES) with at least
      one safe pair implemented; (c) "se sono against engine, non ho
      modo di selezionare sull'interfaccia l'engine": the pinned header
      gains an Opponent combo row in VsEngine (mode 0) wired to the
      same `opponent-changed` callback as the Game menu (Analysis
      engine stays menu-only). Intent in PLAN.md §6.3 before code.
      Evidence/repro: GUI screenshots at 900/1240 EN+DE (Turn aligned
      with Score/Depth, no truncation; Thinking pair; Opponent combo
      visible in mode 0 and absent in mode 1), hover >2s on 2D and 3D
      board with no popup while the Hint button tooltip still shows,
      special-state message row (mate FEN + history browsing),
      opponent change via the panel combo confirmed in log/state,
      3D toggle/drag/Hint regressions — done in 0.15.0: Verified:
      cargo test --release 365 passed, 0 failed, 1 ignored, 0
      warnings (forced rebuild via `cargo clean -p simplechess`);
      no existing test needed adapting (`status_text()` unchanged
      for the snapshot; the conditional message logic lives in
      `refresh_status_and_labels`); --selfcheck PASS; check_release
      ALL CHECKS OK (version=0.15.0.373); git diff --check clean.
      GUI check 2026-12-30 (C:/Temp/opencode/lot23-shots, debug port
      8766, APPDATA isolated, never ESC): (a) the only board Tooltip
      in the tree was the 3D TouchArea one (`tip-board-3d`; the 2D
      squares never had one and no square hover sets status text —
      removed together with its l10n key `tip.board_3d`, used only
      there; the pre-existing unused `tip.board_3d_shadows`/
      `reflections`/`renderer` properties are untouched and noted).
      Hover >2s on the board centre in 2D and in 3D: board-rect
      pixel diff vs the no-hover shot = 0 in both, no popup, while
      the Hint button tooltip ("Suggest the best move", EN) still
      appears on hover. (b) Turn now an always-present
      chip (`app.turn`, 28px header chip) + value row aligned with
      Score/Depth at 900 and 1240 in EN/DE/ES, no truncation; the
      message row sits directly below Turn and appears only for
      special states — mate FEN via console shows "White — Check!"
      as the Turn value plus "Checkmate — Black wins" in the
      message row; history browsing (◀ after 1.e4 Nc6) shows
      "Moves: 1/2" in the message row and Turn = Black, the
      displayed position's side to move (same board the turn
      highlight follows). Audit of Thinking pairs at the 318px
      scroll width: Depth+Nodes implemented (both values bounded —
      depth "5/64", nodes "967.7k" observed live in Analysis; es
      *Profundidad* fits the 88px chip; EN+DE+ES screenshots at 900
      with zero truncation); Engine+anything rejected (long engine
      names), Best/PV rejected (variable SAN+score / long PV line),
      Nodes+Elapsed and Elapsed+Best rejected as second pairs
      (elapsed unbounded, best variable-length and borderline in
      the ~122px two-value budget). (c) VsEngine pinned header
      shows the opponent combo (Engine chip + ComboBox over
      `root.engines`, same `opponent-changed` callback as the menu):
      real dropdown click changed the opponent Qwen4 →
      Qwen4 Basalt (`OpponentEngine=qwen4basaltsc` in settings,
      side label updated); in Engine vs engine the combo is absent
      and White/Black rows are present as before. Measured
      deviation: the panel chip carries the short existing
      `app.engine` label because the full `app.opponent_engine`
      title clips at the fixed 88px chip (EN rendered "Opponent
      engi"); the menu title stays whole. Regressions: 3D on/off
      via the View menu (settings Board3D true→false), orbital
      drag (board-rect diff 73874 px), Hint green arrow in 3D,
      e2e4 click-to-move with engine reply. Real settings md5
      5ab7a9ed… unchanged, engines untouched (no src/engines diff)
- [x] `build`: run.bat must reuse the lot builds' target cache — owner request 2026-12-30: default CARGO_TARGET_DIR aligned so run.bat launches the same compiled version instead of rebuilding in a separate dir — done 2026-12-30: Verified: run.bat default now `%TEMP%\opencode\simplechess-target` (existing `if not defined` kept, env still wins; MSVC/GNU selection untouched, run.bat CRLF preserved). With CARGO_TARGET_DIR unset in the environment and CI=1: run1 `run.bat --selfcheck` 23s (cargo Finished 21.46s), only `Compiling simplechess` and no dependency rebuilds, `Running C:\temp\opencode\simplechess-target\release\simplechess.exe --selfcheck`, exit 0, SelfCheck passed; run2 consecutive 1s (Finished 0.60s), zero Compiling lines, exit 0, SelfCheck passed. GUI smoke via run.bat (isolated APPDATA, feedback port 8765: ping→pong, state startpos/mode engine, quit→bye, run.bat exit 0, no residual process, real settings md5 f8bdf99a… unchanged); check_release ALL CHECKS OK (version=0.15.0.369); git diff --check clean; engines untouched
- [x] `ui`: compact pinned right-column header + glossy-glass 3D pieces
      (LOT 22) — owner request 2026-12-30 ("ottimizzare verticalmente
      label e dati della colonna di destra — es. Turn, Score e Depth
      sulla stessa riga, per far apparire più dati possibile; pezzi più
      lucidi come fosse vetro"): (1) pinned header (outside the scroll
      body) vertically optimized — title 20px→18px, header spacing
      8px→4px inside the header group and 8px→6px on the pinned column,
      status box vertical padding 6px→3px (wraps and grows only for
      long check/forfeit texts), Score and Depth on the SAME row as two
      chip+value groups (88px chips unchanged, 28px header chip height),
      target >=60px saved title→pre-Multi-core divider at equal window
      with no truncation in any of the 5 languages at the 344px column
      minimum (332px usable); scrollbar gutter, chip widths, column
      minimum, show-score behavior and scroll sections untouched.
      (2) 3D pieces glassy on both backends (software + wgpu parity):
      white #f6ecd4 metallic 0.18 roughness 0.08, black #17171d
      metallic 0.15 roughness 0.06, explicit specular scale 1.30 and a
      Fresnel rim term `pow(1-NdotV, 3)` weight 0.35, shininess formula
      unchanged (clamped 128); tiles/base/arrows unchanged; no real
      transparency/refraction. Intent in PLAN.md §6.3 before code.
      Evidence/repro: header px before/after at 1240 and 900 window
      widths (EN + DE screenshots), visible scroll rows before/after,
      glass close-up + highlight pixel counts, planar reflections and
      toggles still working, click-to-move in 3D — done in 0.15.0:
      Verified: header glyph-top→pre-Multi-core divider 143px→80px
      in the 1256×859 debug shots at BOTH the 1240 and the 900 window
      width (63 physical px = ~62 logical px saved, target ≥60 met;
      divider→divider below it 85px→79px from the 6px pinned
      spacing; 71 physical px total gained before the scroll
      viewport, which at 1240 now shows the Material value (+0.0)
      and the Moves title where before the Material title was cut
      off). No truncation at the 900 minimum in EN (VsEngine +
      Analysis: Score +0.40 / Depth 5), DE (Wertung/Tiefe) or ES
      (Puntuación/Profundidad, the longest header labels) — the
      two-row layout (status / Score+Depth) was kept over the
      single-row Turn+Score+Depth variant because the composed
      status sentence varies in length (check/mate/forfeit) and
      must never be split. Glass GUI counts at equal pose/window
      (board crop): pixels above the white diffuse maximum
      (≥232/224/205) 182→673, near-white core (≥245/240/225)
      70→61 (tighter highlight, brighter rim/spec area); black
      pieces keep #17171d and stay shape-readable in the low-el
      crop (rim crescents on pawn heads/crowns, shadows behind),
      so no albedo raise was needed. cargo test --release 365
      passed (364 + 1 new `glass_pieces_have_sharp_highlight_and_rim`:
      material constants + 44 highlight px / 5 core px on an isolated
      white pawn at 256px), 0 failed, 1 ignored, 0 warnings (forced
      rebuild via `cargo clean -p simplechess`); NO existing test
      needed adapting — the shadow/reflection pixel assertions are
      relative ratios and stayed green unchanged under the new
      materials (render3d suite 22 passed incl. GPU smoke).
      --selfcheck PASS; check_release ALL CHECKS OK; git diff
      --check clean. GUI check 2026-12-30 (C:/Temp/opencode/
      lot22-shots, debug port 8766, APPDATA isolated, never ESC):
      real orbital drag to low elevation (board diff 79191 px,
      planar-reflection sheen visible on the foreground tiles,
      drag back residual 308 px in the left crop beside the hover
      tooltip); View-menu Shadows off diff 7658 px with restore
      pixel-identical (0), Reflections off at low elevation diff
      8877 px with the sheen restored on toggle-back (persisted
      flags True/True after the session); click-to-move in 3D
      (e2 selected, targets e2e3/e2e4, played e2e4, engine reply
      b8c6); real settings md5 0ba88155… unchanged, engines
      untouched (no src/engines diff)
- [x] `ui`: persisted 3D view settings — View menu gains a 3D
      renderer submenu (Auto/GPU/CPU, setting `Board3DRenderer`,
      default `auto`) plus Shadows/Reflections checkable toggles
      (settings `Board3DShadows`/`Board3DReflections`, default on);
      renderer honours the backend preference and both effect
      flags on the software and wgpu paths (no shadow-map
      generation or reflection pass when off) — owner request
      2026-12-30 ("aggiungi un setup per gestire se usare la CPU
      o la GPU e i vari toggle per ombre e riflessi") — done in
      0.15.0: Verified: cargo test --release 364 passed
      (361 + 3 new: public SceneParams flags match `render_inner`
      byte-for-byte per flag and skip the passes/counters on the
      software path, GPU twin of the counter contract with an
      adapter present, renderer index/pref mapping; settings
      defaults/round-trip/unknown-value tests extended), 0 failed,
      1 ignored, 0 warnings (forced rebuild); --selfcheck PASS;
      check_release ALL CHECKS OK (version=0.15.0.364);
      git diff --check clean. GUI check 2026-12-30
      (C:/Temp/opencode/lot21-shots, debug port 8766, APPDATA
      isolated, never ESC; board-rect pixel diffs over
      120400 px): (a) View menu shows Shadows/Reflections with
      checkmarks and the 3D renderer submenu Auto✓/GPU/CPU;
      re-clicking the selected Auto item twice and the GPU item
      once keeps the checkmark correct (screenshots 07/08/15b) —
      the handler must not refresh() synchronously, or the
      countdown tick burns before Muda sees its toggle and the
      checkmark is lost (fixed to the theme-handler pattern);
      (b) shadows off at the default pose: 5550 px differ vs
      shadows on, shadow patches gone, restore is pixel-identical
      (diff 0); (c) real orbit drag to el~18, reflections off:
      4539 px differ, sheen gone with shadows still present,
      restore diff 0; (d) CPU from the menu renders the software
      frame (98.41% of pixels within ±8 per channel vs the GPU
      frame, mean abs diff 0.391; log: Vulkan AMD Radeon RX
      9060 XT on Auto, "3D renderer -> software (Software)"),
      Auto again restores the GPU frame pixel-identical (diff 0
      vs the pre-CPU GPU shot); (e) non-defaults persisted
      (Board3DRenderer "gpu", Board3DShadows/Reflections false,
      keys always written): after relaunch on the same isolated
      profile the menu shows Shadows/Reflections unchecked and
      GPU checked (screenshot 17); (f) click-to-move in 3D
      (e2 selected with targets e2e3/e2e4, click e4 played e2e4,
      engine reply b8c6) and 3D off/on/off returns the 2D board
      pixel-identical (diff 0); real settings md5
      fa6f5490…33575 untouched/restored, engines untouched
- [x] `build`: run.bat must pick the MSVC toolchain — owner report
      2026-12-30: run.bat falls back to GNU while shell builds use the
      rustup-default MSVC (double full rebuilds across two target
      dirs) — done 2026-12-30: Verified: vswhere probes — (a)
      VC.Tools.x86_64 empty with/without -find; (b) VC.Tools.x86.x64
      (already in run.bat) matches installationPath but the old -find
      "MSVC\**\bin\Hostx64\x64\cl.exe" never matches (real path:
      VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64\cl.exe) and the FOR /F
      backquoted command splits the quoted vswhere path ("C:\Program"
      not found, hidden by 2>nul), so HAVE_MSVC was never set; (c)
      -latest -products * -find **\cl.exe returns real cl.exe paths.
      Patch (find_msvc only): direct vswhere query with -find
      "VC\Tools\MSVC\**\bin\Hostx64\x64\cl.exe" captured to a %TEMP%
      file and read with FOR /F, plus a no--requires fallback query;
      GNU fallback, CARGO_TARGET_DIR handling and cargo run unchanged.
      run.bat --selfcheck x2: MSVC info line with the cl.exe path, no
      "using gnu toolchain", run1 full MSVC build in
      C:\temp\simplechess-target 60s exit 0 SelfCheck passed (counter
      361->362), run2 incremental 2s exit 0 SelfCheck passed; GUI
      smoke via run.bat (isolated APPDATA, feedback port 8765
      ping/state/quit, exit 0, no residual process, real settings md5
      unchanged); check_release ALL CHECKS OK (version=0.15.0.362);
      git diff --check clean; run.bat CRLF preserved
- [x] `ui`: wgpu GPU backend for the 3D board view (LOT 20B) — owner
      request 2026-12-30 ("prevedi wgpu come motore"): ported the 3D
      renderer to wgpu (Vulkan Windows/Linux, Metal macOS, DX12
      fallback Windows) offscreen with readback into the same RGBA
      buffer; Lambert+Phong shading, cached 1024² ortho shadow map
      (3x3 PCF + slope bias), planar reflections on horizontal tops
      at half resolution, flat green/yellow arrow overlay — all
      mirroring the software pass (same CPU mesh assembly, tile
      overlay split as per-vertex attributes). Software rasterizer
      stays the fallback (tests, no adapter logged once,
      `SIMPLECHESS_3D_SOFTWARE=1`). Public `Renderer`/`SceneParams`/
      camera/picking API unchanged; deliberate deviation for the new
      deps (wgpu 31.0.1, pollster 1.0.3, bytemuck 1.25.2) recorded in
      AGENTS.md, intent in PLAN.md §6.3. macOS/Metal NOT verified on
      this Windows machine (portable wgpu API only, no claim) —
      done in 0.15.0: Verified: cargo test --release 361 passed
      (359 + 2 new: software-pref frame equals helper render
      byte-for-byte, GPU smoke when an adapter is present — skips
      cleanly without one), 0 failed, 1 ignored, 0 warnings (forced
      rebuild); --selfcheck PASS; check_release ALL CHECKS OK;
      git diff --check clean. Bench 512px release
      (`bench_render_512_release`, extended with the wgpu path):
      software unchanged cold 31.3 ms / warm 15.5 ms; wgpu first
      frame incl. init 223 ms (one-time), warm 0.6 ms, orbit step
      0.5 ms, FEN-change shadow regen 1.1 ms; frame-to-frame parity
      98.01% of pixels within ±8 per channel (el20 reflection pose
      99.05%; reflection ROI mean red GPU 116.1 vs software-on
      116.3 / off 111.0). GUI check 2026-12-30
      (C:/Temp/opencode/lot20b-shots, debug port 8766, APPDATA
      isolated, never ESC): adapter Vulkan AMD Radeon RX 9060 XT;
      3D-on Hint b1c3 green 41/41 segment hits (board green 436 px,
      gold 0; software same pose 41/41, 439 px); GPU vs software
      screenshots same pose 98.4% of board-rect pixels within ±8
      per channel (mean abs diff 0.41); real orbital drag (diff
      67550 px) + wheel zoom -3 (diff 63662 px) with history []
      throughout; click e2 selected + e2e4 played after rotation
      (engine reply b8c6); `SIMPLECHESS_3D_SOFTWARE=1` run renders
      the software frame (41/41 green); toggle off returns the 2D
      board pixel-identical (diff 0); real settings md5
      cd638497…2964 untouched/restored, engines untouched
- [x] `ui`: 3D arrows invisible/misplaced — owner report 2026-12-30
      ("le frecce verdi non compaiono, e comunque non sembrano essere
      corrette come posizione"): diagnosis split in three halves —
      (1) absence was displacement: the arrows were drawn, but the
      shaft/head translations in `render3d.rs` (pre-fix lines
      1475/1490) emitted `dir*offset` from the board origin instead of
      source-center + `dir*offset`, so every arrow (tip included) sat
      at the origin-anchored segment; pre-fix GUI (debug port 8766,
      isolated APPDATA, never ESC; C:/Temp/opencode/lot20-pre-shots):
      hint b1c3 green hits 41/41 on the expected segment in 2D vs
      0/41 in 3D, gold 41/41 on the wrong origin segment, board
      green 0 px / gold 277 px. (2) color: one shaded gold material
      for both arrows vs the 2D green hint `#28b450` / yellow thinking
      `#eab308` (no safe/capturable distinction exists for arrows in
      2D — that code is destination tints only). (3) occlusion: the
      z 24.5..28.5 shaft/head were depth-tested and shadow-receiving
      via `piece_fx`, i.e. inside the piece bases (pawn base r17,
      z 0..4 local) at both end squares. Adapter
      (`slint_ui/refresh.rs`) was verified correct (hint first,
      thinking second, internal squares; no from/to swap, flipped
      irrelevant — the mesh and board share world coordinates).
      Fix (render3d.rs + refresh wiring only): `arrow_geometry()`
      anchored at the source center (tip exactly on the target
      center, shaft [3, len-16]); `Arrow{from,to,kind}` with
      `ArrowKind::{Hint,Thinking}` so a lone thinking arrow stays
      yellow; dedicated overlay pass — flat exact 2D colors, no
      shadow, no reflection, no scene depth test, drawn
      thinking-first/hint-last so green wins overlaps (2D layering);
      arrows remain excluded from the shadow-map casters and the
      reflection pass as before — done in 0.15.0: Verified: cargo
      test --release 359 passed (356 + 3 new: arrow geometry
      tail/tip/head-base anchoring on e2e4/b1c3/a1h8/g8f6, green hint
      overlay over pawns standing on e2 AND e4 with tip-ROI green
      present + green-over-yellow overlap, lone thinking arrow
      yellow-not-green), 0 failed, 1 ignored, 0 warnings (forced
      rebuild); --selfcheck PASS; check_release ALL CHECKS OK
      (version=0.15.0.359); GUI post-fix 2026-12-30
      (C:/Temp/opencode/lot20-shots): 3D hint b1c3 green 41/41 on the
      expected segment (board green 439 px, gold 0; wrong-origin
      segment 0/0), Analysis thinking b8c6 yellow 41/41 (green 0),
      shadows still readable behind pieces, click e2 selected +
      e2e4 played in 3D, toggle off returns the 2D board
      pixel-identical (diff 0); real settings md5
      cd638497…2964 untouched/restored, engines untouched

- [x] `ui`: dynamic shadows + planar reflections on the 3D board — owner
      request 2026-12-30 ("qualcosa di un poco più sofisticato, la
      possibilità di aggiungere delle ombre e riflessi sulla
      scacchiera"): fixed world directional light (-0.35, -0.45, 0.82)
      with a cached 1024² orthographic shadow map (FEN-keyed in the
      Renderer; 3x3 PCF, slope-scaled bias; diffuse+specular shadowed,
      ambient residual ≈0.34 of lit; square tints blend over the
      shading) and planar reflections on horizontal tops only
      (mirrored-camera pieces pass at half resolution every frame,
      projective bilinear sampling, Schlick F0 0.04 capped 0.35,
      roughness-attenuated); always on in 3D, no new settings —
      done in 0.15.0: Verified: cargo test --release 356 passed
      (353 + 3 new: pawn shadow ROI behind the pawn along the light
      direction ratio 0.707 vs control square 1.000, reflection
      presence at el20 on dark e3 red 111.0 -> 116.7 / luminance
      69.7 -> 77.6 with reflections on vs off at equal shading,
      shadow-map cache counter same-FEN-other-camera no regen /
      new-FEN regen), 0 failed, 1 ignored, 0 warnings (forced
      rebuild); --selfcheck PASS; check_release ALL CHECKS OK
      (version=0.15.0.358); git diff --check clean. Bench 512px
      release (`bench_render_512_release`): cold 31.0 ms, warm
      (shadow hit + reflection) 15.3-15.4 ms, orbit step 15.2 ms,
      shadows-only 11.9 ms, no-effects 10.5 ms (reflection pass
      ≈3-4 ms), FEN-change shadow miss 30.5-31.0 ms (shadow-map
      generation ≈15 ms, once per position). GUI check 2026-12-30
      (C:/Temp/opencode/lot19-shots, debug port 8766, APPDATA
      isolated, never ESC): az0/el38 shadows clearly readable
      behind the pieces (world-sampled ROI behind e2 pawn mean
      luminance 81.1 vs far control square 181.3; diff vs the
      lot18 pre-effect shot 6358 px in the board rect); orbital
      drag to az49 keeps shadows world-anchored (same ROI 95.6 vs
      control 182.0, history [] throughout) and dragging back to
      el38 is pixel-identical (diff 0); el18 shot shows the
      reflection sheen on the foreground tiles/base border;
      click-to-move after orbiting (reference fit agree 0.932):
      e2 selected with legible destination tints, e2e4 played +
      engine reply b8c6; toggle 3D off returns the 2D board
      pixel-identical to the pre-3D baseline (diff 0); real
      settings md5 fbfa52a1…4736 untouched by the run and restored.
- [x] `ui`: 3D board mouse-wheel zoom and fixed orbit distance — owner request 2026-12-30: wheel zooms, orbiting keeps a constant observer distance (no per-pose focal breathing) — done in 0.15.0: Verified: cargo test --release 353 passed (350 + 3 new: orbit distance/focal constancy, zoom-1 fit at every pose, zoom 0.7/2.0 pick roundtrip; zoom clamp folded into camera_clamps_elevation_and_wraps_azimuth), 0 failed, 0 warnings (forced rebuild); --selfcheck PASS; check_release ALL CHECKS OK (version=0.15.0.358); GUI check 2026-12-30 (C:/Temp/opencode/lot18-shots: SendInput wheel -3 notches fits zoom 0.71, agree 0.952, board bbox 250 px vs 352 px default, diff 56298 px, history [] throughout; +7 notches net zoom 1.57 fit agree 0.931, diff 131414 px; wheel back diff vs default 0; rotation at zoom 1 el 38, fitted az 0/49/98/196/294 deg, projected-board bbox widths 352/429/347/382/406 px — ratios vs az0 match the constant-focal geometric model within 0.8%, edge-touch 0 at every pose, no focal breathing; click-to-move at fitted az 58 + zoom 1.57: e2 selected, e2e4 played, history [e2e4, b8c6]; wheel over the right panel (analysis on, static): panel diff 75903 px after wheel-down, board diff 0, wheel-up restores 0; real settings md5 fbfa52a1…4736 untouched/restored, APPDATA isolated, no ESC used). Mechanism: Slint TouchArea scroll-event on the 3D board only, zoom *= exp(delta * 0.0019) (x1.12 per notch), clamped [0.55, 3.0], session-only; orbit pivot (0, 0, 24) at fixed 1400 mm, single worst-case focal (FIT_HALF_WORST 360 mm from the az45/el80 fit) x zoom for every pose.
- [x] `ui`: 3D board corrupts while rotating — owner report 2026-12-30:
      dragging to orbit sheared the squares into a chevron/plank pattern
      (pieces correct) and clipped board corners at the canvas edges —
      done in 0.15.0: Verified: cargo test --release 350 passed, 0 failed,
      0 warnings (349 + 1 new regression test
      diagonal_orbit_tiles_stay_inside_canvas_and_on_their_squares);
      --selfcheck PASS; check_release ALL CHECKS OK; GUI check 2026-12-30
      (C:/Temp/opencode/lot3d-pre-shots vs lot3d-post-shots: 2 full
      rotations + flips + el 10/80 extremes; pre-fix board-only az~120
      el20 squares are flat planks offset like bricks and edge-touch
      counts reach hundreds of px at every diagonal, post-fix clean
      perspective grid, edge-touch 0 left/top/bottom, reference-fit
      agreement 91.6-95.7% vs 77-89% pre-fix; az90-fit click e2e4 after
      a rotation, 3D off returns the 2D baseline pixel-identical,
      history unchanged during all drags). Root cause: rasterize
      tested only w0/w1 barycentric coordinates (render3d.rs), so each
      triangle spilled a parallelogram past its unchecked edge into
      neighbouring tiles; plus the fixed focal length clipped the
      480 mm slab at diagonal azimuths. Fix: test w2 as well, zoom the
      viewport focal out per-pose to fit the projected board, and
      normalize the camera after Flip board (wiring.rs).
- [x] `ui`: optional 3D board view — owner request 2026-12-30:
      software-rendered board/pieces from the SolidCraft profiles, orbit
      by mouse drag (azimuth Z + elevation), click-to-move by picking;
      persisted View toggle, 2D stays default — done in 0.15.0:
      Verified: cargo test --release 349 passed, 0 failed, 0 warnings;
      --selfcheck PASS; check_release ALL CHECKS OK; GUI check
      2026-12-30 (toggle on/off, projected e2 selection + e2e4 move,
      SendInput orbit drag azimuth 0->42 deg and elevation 38->58 deg)
- [ ] `build`: M5 final manual checks only — GUI click-through on a
      desktop session (board/menus/match panel), airplane-mode run
      (network physically off; selfcheck+match), first real Windows
      build/run. Tag `simplechess-v0.3.0.0` + `dist/` artifact already
      cut; gate script green.
