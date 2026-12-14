# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

- [x] `match`: seeded equal-best tie-break + anti-repetition in
      the match move policy (owner request 2026-12-14) — engines
      are deterministic functions of the current FEN only (the
      request carries no game history), match play always took
      rank 1, and the runner counted repetitions only to end the
      game, so recurring positions replayed the identical move
      until the third occurrence drew. Fix at the policy layer
      only (PLAN §6.6 intent updated first; no trait change):
      `choose_candidate` picks among exact-equal-best candidates
      by the per-ply match seed, and the runner prefers an
      equal-best move to a not-yet-seen position (keeping a
      threefold-completing move only for a losing mover) —
      done: Verified: new `choose_candidate_match_breaks_ties_by_seed`
      + `avoid_repetition_prefers_new_position_among_equal_best`
      tests, suite green (195 passed, alt target, 0 warnings),
      `--selfcheck` PASS, gate OK; repro `--match ember ember
      --games 2 --depth 2` before → 2 repetition draws (84/59
      plies), after → 1-0 checkmate (87 plies) + repetition draw
      (134 plies, perpetual-check cycle), identical on rerun
      (seed-reproducible) (2026-12-14). Applies from next launch
- [x] `ui`: bottom-row charts share the window width equally and
      align, titles tight to the charts (owner request/report
      2026-12-14) — Score and Evaluation columns now take
      `horizontal-stretch: 1` over a shared `min-width: 328px`
      base (exactly half the row each when both show, full row
      when only one does), both rectangles share one height
      (`min-height: 110px`, growing with the window, pinned to
      the bottom padding) so tops and bottoms line up, eval
      traces generated at 110px like the score chart, score
      gridlines scaled proportionally to the rectangle height,
      and the titles are fixed 20px rows right above the
      charts — done: Verified: `cargo test --release` (alt
      target) 193 passed 0 warnings, `--selfcheck` PASS,
      `tools/check_release.py` OK; alt-target screenshots
      pixel-measured at 1384px client width (charts 672px
      each, shared top/bottom borders, title glyphs ~7px above
      the chart border, was ~61px and 625 vs 719px wide) and at
      a taller window (615 vs 614px, titles y693-705 vs chart
      tops y712) (2026-12-14). Applies from the next launch
- [x] `engines`: single-core Spark derivation (owner request
      2026-12-14) — no mono-core spark ever existed in git
      (born parallel in 933130c); derive `sparksc 0.1.0`
      single-threaded from current spark, register alongside,
      same playing behavior minus parallelism — done: Verified:
      10 inherited unit tests + conformance loop cover
      `sparksc` automatically; suite green (193 passed, alt
      target dir); `--selfcheck` shows sparksc PASS;
      test-instance screenshot shows "Spark ⚡ 0.1.0" and
      "Spark SC 0.1.0" adjacent in the panel Engines list;
      app bumped 0.10.0 → 0.11.0.0 (milestone-close).
      Applies from the next launch
- [x] `ui`: fixed bottom row for Score/Evaluation charts (owner
      request 2026-12-14) — move both charts out of the right
      scroll column into a pinned row under the board+panel
      columns, side by side, always visible — done: Verified:
      suite green (183 passed, alt target dir); test-instance
      screenshot in EngineMatch shows Score by game +
      Evaluation (centipawns) (-M1) side by side in the fixed
      bottom row, right column scrolls without charts
      (2026-12-14). Applies from the next launch
- [x] `ui`: CPU spinner never rotates (owner report 2026-12-14)
      — the dot uses transform-rotation, but the software
      renderer ignores rotate() entirely (TODO #6068 in its
      sources), so replace with 8 discrete dot positions
      around the ring stepped by the existing spinner angle
      — done: Verified: new `CpuSpinner` component (no
      transforms) + `spinner_step` (75ms/step, 600ms/rev);
      suite green (183 passed, alt target dir); test-instance
      match (Time 8000ms budget) screenshots show the dot at
      different ring positions ~1s apart (2026-12-14). Applies
      from the next launch
- [x] `ui`: evaluation in centipawns above the chart (owner
      request 2026-12-14) — show the current pinned score as
      a signed cp integer next to the Evaluation heading —
      done: Verified: new `pinned_eval_cp_shows_signed_centipawns`
      unit test + suite green (183 passed); test-instance
      screenshot shows "Evaluation (centipawns) (+65)" above
      the live chart (2026-12-14). Applies from the next
      launch
- [x] `ui`: board coordinates missing in Slint (owner report
      2026-12-14) — no file letters/rank numbers on the board;
      add corner labels inside edge squares (rank digit on the
      first displayed column, file letter on the last row,
      both on the corner), flip-aware — done: Verified: new
      `square_coord_labels_edges_only` unit test + suite green
      (182 passed, alt target dir); test-instance screenshot
      shows 8..2 down the left column, a..h across the bottom
      row and combined a1 on the corner (2026-12-14). Applies
      from the next launch
- [x] `ui`: readable stable PV line (owner request 2026-12-14)
      — at depth 5 show the whole 5-move line being thought,
      in SAN with move numbers (not raw UCI), and refresh it
      at time intervals / depth steps instead of rewriting the
      thinking text on every 50ms poll — done: Verified: new
      `pv_san_line_numbers_the_variation` unit test + suite
      green (182 passed); test-instance screenshot shows
      `pv: 1. e4 e5` in the Thinking panel at Depth 2/2 with
      the +0.00 score (2026-12-14). Applies from the next
      launch
- [x] `ui`: match engine selectors in the pinned header (owner
      request 2026-12-14) — switching to Engine-vs-engine must
      let the owner select both engines and their budget at a
      glance: move the White/Black engine combos from the
      buried scroll panel into the pinned header (budget is
      already there and drives the runner) — done: Verified:
      suite green (180 passed, alt target dir); test-instance
      screenshot in EngineMatch shows Black/White engine combos
      (board order) and Budget Depth/2 in the pinned header,
      no duplicate selectors in the scroll panel (2026-12-14).
      Applies from the next launch
- [x] `ui`: yellow turn rectangle as wide as the board (owner
      request 2026-12-14) — label-row rectangle was 486px
      (column width minus spacer/spinner slot); fix at 512px
      aligned over the board, spinner slot outside it — done:
      Verified: suite green (180 passed, alt target dir);
      test-instance screenshot + pixel measurement: the yellow
      border spans exactly 512px (x 54-565), flush with both
      board edges (2026-12-14). Applies from the next launch
- [x] `ui`: one budget shown and used in every mode except Two
      players (owner request 2026-12-14) — pinned-header
      Depth/Time budget appears in VsEngine, EngineMatch and
      Analysis; drives the VsEngine opponent, the match runner
      (replacing the separate match-panel budget) and the Hint
      in VsEngine/Analysis; Analysis automatic analysis stays
      infinite (owner decision), TwoPlayers keeps the fixed hint
      — done: Verified: new
      `hint_uses_the_header_budget_except_in_two_players` unit
      test + suite green (180 passed, alt target dir);
      test-instance screenshots show Budget Depth/2 in Analysis
      and EngineMatch headers and none in Two players; live
      Hint in VsEngine searched to max_depth 2 (the panel
      budget, not the old fixed 4); automatic Analysis still
      pending at max_depth 64 (2026-12-14). Applies next launch
- [x] `ui`: yellow turn highlight + CPU spinner (owner request)
      — yellow rectangle around the board-side label of the
      side to move; spinning circle next to it while that side
      is a thinking CPU (VsEngine opponent / running match)
      — done: Verified: new
      `turn_highlight_and_cpu_spinner_predicates` unit test +
      suite green (179 passed, alt target dir); test-instance
      screenshots show the yellow rectangle on "White: Human"
      (no spinner, human turn) and on "White: Ember" with the
      spinning yellow circle during a running match
      (2026-12-14). Applies from the next launch
- [x] `ui`: Pause/Stop stay active for a paused background match
      (owner report 2026-12-14) — after the Play gate, a match
      paused by a mode change left Pause disabled (only Stop
      worked) in human modes; Pause must toggle in any mode
      while a match runs (resuming switches back to EngineMatch
      first), Stop already any-mode; Play stays EngineMatch-only
      — done: Verified: new `pause_stop_stay_active_for_background_match`
      + `toggle_pause_resumes_background_match_into_match_mode`
      unit tests, suite green (178 passed, alt target dir);
      test-instance screenshot in Analysis with a paused match
      shows Play off but Pause (amber) and Stop (red) active
      (2026-12-14). Applies from the next launch
- [x] `ui`: Play must not start a match outside EngineMatch mode
      (owner report 2026-12-14) — Slint Play was enabled in
      Analysis and started the CPU-vs-CPU runner on the shared
      board; gate Play (enabled state + handler) to EngineMatch
      mode, mirroring the egui match-only transport panel — done:
      Verified: new `play_is_match_mode_only` unit test + suite
      green (176 passed, alt target dir); test-instance
      screenshots show Play greyed in Analysis and green/enabled
      in Engine-vs-engine (2026-12-14). Applies from next launch
- [x] `ui`: tooltips for the buttons (owner request) — Slint
      builtin Tooltip on New/Undo/Flip/Hint, transport and
      history buttons with localized tip.* texts — done:
      Verified: `cargo test --release` (alt target dir) 175
      passed 0 warnings; `tools/check_release.py` OK (l10n
      parity for the 11 new tip.* keys, EFIGS); test-instance
      screenshot shows the toolbar/Moves-header layout intact
      (2026-12-14). Applies from the next launch
- [x] `ui`: random opening played by button (owner request) —
      🎲 in the Moves header advances the live game along a
      randomly chosen book line consistent with the current
      history, through the end of the opening — done: Verified:
      new `consistent_book_lines_follow_history_prefix` unit
      test + full suite green (alt target dir); test-instance
      screenshot shows the 🎲 button in the Moves header at
      startpos (2026-12-12). Applies from the next launch
- [x] `ui`: jump-to-end-of-opening button in history navigation
      (owner request) — ▶▶ in the Moves header sets the viewed
      ply to the last book ply of the current game — done:
      Verified: new `opening_end_ply_matches_book_prefix` unit
      test + full suite green (alt target dir); test-instance
      screenshot shows ◀ ▶ ▶▶ in the Moves header with correct
      enabled states (2026-12-12). Applies from the next launch
- [x] `ui`: infinite continuous analysis in Analysis mode (owner
      request) — analysis searches run unbounded (publish each
      completed depth live to score/chart/thinking) until the
      position or mode changes — done: Verified: alt-target test
      instance in Analysis mode shows analysis pending with
      depth 6 (> old cap 4), max_depth 64 and live candidates at
      startup (2026-12-12). Requires Automatic analysis on;
      applies from the next launch
- [x] `ui`: replace the Difficulty selector with direct budget
      selection (owner request) — VsEngine opponent uses chosen
      Depth/Time budget like a tournament (best-move policy);
      panel Difficulty combo and Slint Game-menu Difficulty
      submenu removed, settings.level kept for the egui fallback
      — done: Verified: `cargo test --release` (alt target dir)
      173 passed; test-instance screenshot shows Budget
      Depth/2 combos in the pinned header in VsEngine mode
      (2026-12-12). Applies from the next launch
- [x] `ui`: position-value chart in human modes too (owner
      request) — eval trace from analysis completions drawn in
      VsEngine/Analysis like the match eval chart, starting at
      the zero origin — done: Verified: alt-target test-instance
      screenshot in VsEngine shows the Evaluation chart with the
      trace starting at the zero origin after a loaded position
      analyzed (requires Automatic analysis on, the chart's data
      source) (2026-12-12). Applies from the next launch
- [x] `ui`: move FEN entry from the right column into a menu
      dialog (owner request) — File ▸ Load position… opens a
      FEN dialog (field + Load/Close); panel FEN section removed;
      error-dialog Edit FEN action opens the same dialog — done:
      Verified: alt-target test-instance screenshot shows the
      panel without the FEN section (Moves → Engines directly)
      and the invalid-FEN error dialog still opening via the
      feedback load path (2026-12-12). Applies from the next
      launch
- [x] `ui`: level not selectable in Against Engine like in a
      tournament (owner report) — visible Difficulty combo in the
      pinned panel header (VsEngine only), synced with the Game
      menu submenu via the shared level state — done: Verified:
      alt-target test-instance screenshot shows the Difficulty
      combo under Analysis engine reading `Medium` (level 3 from
      settings) in VsEngine mode (2026-12-12). Applies from the
      next launch
- [x] `ui`: allow the same engine on both sides in CPU vs CPU
      (owner request) — remove the same-engine refusal/repair in
      settings load, game load, Start and console validation in
      both UIs; error-dialog fix action becomes obsolete — done:
      Verified: `cargo test --release` (alt target dir) 173 passed
      incl. rewritten same-engine dialog test, console test and a
      new mirror `score_series` role-attribution test; live
      test-instance match Ember vs Ember shows both pair
      selectors, chart legend `Ember 1.5 / Ember 0.5` and lines
      by role (2026-12-12). Applies from the next launch
- [x] `ui`: mode change at any time pauses the game instead of
      cancelling the match (owner request) — `set_mode` pauses the
      runner (resumable with Play) and freezes the shared board
      while a background match is paused — done: Verified: new
      `mode_change_pauses_running_match` unit test (runner stays
      alive+paused, board frozen while switched away, pause kept
      on return) + full suite green (alt target dir); live
      feedback run confirmed mode switches mid-session leave
      play intact (2026-12-12). Applies from the next launch
- [x] `ui`: node count shown measured in K/M, not raw (owner
      request) — Slint thinking line uses the shared egui
      `format_nodes` (999 → 12.3k → 2.5M) — done: Verified:
      alt-target test-instance screenshot shows `Nodes: 1.6k` in
      the thinking section (2026-12-12). Applies from the next
      launch
- [x] `ui`: symbols and colors on the main command buttons (owner
      request) — New/Undo/Flip/Hint get colored glyphs like the
      transport buttons (custom buttons, glyph + label) — done:
      Verified: alt-target test-instance screenshot shows + on
      green accent (New), drawn blue undo arrow (the ↩ text glyph
      is missing from the platform font, hence a Path), violet ⇅
      (Flip), amber ★ (Hint), all beside their labels (2026-12-12).
      Applies from the next launch
- [x] `ui`: Slint hanging markers are a whole-square tint instead
      of egui's red corner dot (owner report: red dots for attacks
      do not appear with the human) — draw the egui dot
      (top-right, r=0.09 cell, rgb(220,40,40)) and drop the tint —
      done: Verified: alt-target test-instance screenshot in
      VsEngine with a hanging pawn shows the red corner dot and
      no square tint (2026-12-12). Applies from the next launch
- [x] `ui`: Slint mode radio desync (owner report: Against engine
      shown selected but app stays in Analysis, Black never moves)
      — overriding `checked` on RadioButtons breaks group sync so
      clicks never reach Rust; replace mode/color RadioGroups with
      custom drawn radio options bound directly to state — done:
      Verified: test-instance screenshots show the filled dot
      following actual state both ways (Analysis at launch from
      persisted settings, Against engine + White after a mode
      switch); clicks now go through plain TouchArea handlers
      (2026-12-12). Applies from the next launch
- [x] `ui`: browsing back in history must return control to the
      user (owner report) — playing a move from a viewed-back
      position adopts it as live (truncate future, cancel pending
      searches) instead of locking input while browsing — done:
      Verified: `cargo test --release` (alt target dir) 172 passed
      incl. new `adopt_view_truncates_future` unit test; live
      startpos screenshot shows normal play unchanged with both
      history arrows disabled (2026-12-12). Applies from the
      next launch
- [x] `ui`: Slint transport buttons missing symbols (owner
      report) — Play/Pause/Stop in the top row are text-only;
      draw egui-style colored glyphs (green triangle, amber pause
      bars, red stop square, grayed when disabled) — done:
      Verified: test-instance screenshots show centered colored
      glyphs beside the labels with correct enabled/disabled
      rendering in idle and running states (2026-12-12). Applies
      from the next launch
- [x] `ui`: Slint board green arrows + numeric score in match
      (owner request) — Hint/last-match-move arrow like egui
      (`arrow_move` gating), pinned score line falls back to
      `match_eval` in EngineMatch mode — done: Verified: alt-
      target test-instance screenshots show the green Hint arrow
      (Cg1→f3, flipped geometry) and the pinned `+1.22 · Depth 1`
      numeric score during a match (2026-12-12). Applies from
      the next launch
- [x] `engines`: recover the single-core Qwen4 0.1.1 alongside the
      multi-core 0.2.0 (owner request) — new registry id `qwen4sc`
      from commit `3577c75`, mechanically adapted to current APIs
      if needed; `qwen4` (multi-core ⚡) unchanged; app minor bump
      for the added engine — done: Verified: `cargo test --release`
      (alt target dir) 170 passed incl. the recovered engine's own
      test suite + conformance loop; screenshot shows both
      `Qwen4 ⚡ 0.2.0` and `Qwen4 SC 0.1.1` in the Engines list
      (2026-12-12)
- [x] `ui`: move Play/Pause/Stop to the top command row (owner
      request) — always visible instead of buried in the panel
      scroll area during matches — done: Verified: test-instance
      screenshots show Play/Pause/Stop at the top-right of the
      command row in both states (idle: Play enabled,
      Pause/Stop disabled; running match: inverted), and no
      transport row left in the panel match section (2026-12-12).
      Applies from the next launch
- [x] `ui`: Slint eval chart trace does not start at centre (owner
      report) — prepend a zero origin point at the plot's left
      edge so the line always starts at =0 then follows values —
      done: Verified: `cargo test --release` (alt target dir) 152
      passed incl. updated eval-commands assert (origin segment);
      test-instance screenshot shows the trace starting on the
      zero line at the plot's left edge (2026-12-12). Applies from
      the next launch
- [x] `ui`: Slint history back/forward arrows (owner request) —
      ◀ ▶ in the Moves header step the board display through the
      played moves (view-only; live input resumes at the latest
      position), forward returns to live — done: Verified:
      `cargo test --release` (alt target dir) 171 passed incl. new
      `board_after_ply_replays_history` unit test; test-instance
      screenshot shows ◀ ▶ in the Moves header with correct
      enabled states while browsing (2026-12-12). Applies from
      the next launch
- [x] `ui`: budget type names simplified (owner request) — the
      Slint kind combo used missing l10n keys
      (`app.budget_depth`/`app.budget_time` showed raw key text);
      added with short names in all five languages (Depth/Time,
      Profondità/Tempo, …) — done: Verified: l10n parity tests +
      release gate OK (2026-12-12). Applies from the next launch
- [x] `ui`: match games presets gain 32 and 64 (owner request) —
      `MATCH_GAME_PRESETS` 2/4/8/16 → 2/4/8/16/32/64 in both UIs
      — done: Verified: `cargo test --release` (alt target dir)
      152 passed incl. updated presets assert (2026-12-12)
- [x] `ui`: mark multi-core engines in UI name lists (owner
      request) — EngineInfo gains `multicore` (qwen4/spark/orion
      verified in code: scoped workers; ember/deepseek/argon/
      random single-core), display names carry a ⚡ suffix in
      combos/menus/panels/about/labels; ids/PGN/settings untouched
      — done: Verified: `cargo test --release` (alt target dir)
      152 passed; test-instance screenshot shows ⚡ on Qwen4,
      Spark and Orion only in the panel Engines list (2026-12-12).
      Applies from the next launch
- [x] `ui`: Slint eval bar broken with Flip active (owner report,
      pixel-measured) — flipped branch sets black height to the
      white share so the bar collapses to ~84px with the white
      segment at top; swap segment order when flipped (white on
      White's side) with full heights — done: Verified: test
      instance pixel measures with a queen-up position (+10.88):
      flipped white run anchored at board top (~460px), default
      orientation white run anchored at board bottom (~434px)
      (2026-12-12). Applies from the next launch
- [x] `ui`: Slint score chart 0 line not at plot bottom, engine
      lines appear shifted (owner report, pixel-measured) —
      fixed-size 328px chart rects matching the Path viewbox so
      lines/gridlines/labels share exact element coordinates —
      done: Verified: test-instance screenshot shows gridlines
      with centered labels (0 at plot bottom, 1 clear of the
      legend); pixel analysis on the previous build had shown
      lines compressed/shifted vs labels by the per-path fit
      (2026-12-12). Applies from the next launch (live instance
      still runs the previous binary)
- [x] `ui`: Slint score chart missing horizontal gridlines and
      Y labels not aligned (owner report) — gridline per integer
      with labels centered on the lines, plot height matched to
      the 110px rect so lines/labels share element coordinates —
      done: Verified: same test-instance screenshot (gridlines
      at 0 and 1 with centered labels) (2026-12-12)
- [x] `ui`: Slint score chart lines offset at equal points and
      left axis marks total games (8) (owner report) — `Path`
      elements auto-scale per-path bounding boxes; pin both to a
      shared viewport and scale Y to current max points with
      integer axis labels like egui; eval chart line scale follows
      the same dynamic max_abs as its +/0/- labels (owner report:
      static +200 label vs fixed line scale) — done: Verified:
      `cargo test --release` (alt target dir) 152 passed; live
      test-instance screenshot shows the axis at 0–1 before any
      finish (not 8) with correct legend, and both score paths
      now share one `viewbox` coordinate system so equal-point
      segments coincide (2026-12-12)
- [x] `ui`: Slint right column scrolls incompletely, charts stay
      pinned/blocked (owner report) — move the match charts inside
      the panel ScrollView so the whole column scrolls as one —
      done: Verified: release match screenshot shows the labeled
      charts at the top of the scroll area under the pinned
      header, with the scrollbar on the column edge (2026-12-11)
- [x] `ui`: Slint window has no icon (owner report) — set the
      window icon from `assets/icon.png` on the main and dialog
      windows (egui sets it via the viewport icon) — done:
      Verified: title bar shows the app icon in release
      screenshots (2026-12-11)
- [x] `ui`: Slint chart labels + Language/Theme menu-only (owner
      request) — score-chart legend with final totals and y-axis
      labels, eval-chart +/0/- axis labels (egui parity); remove
      the Language/Theme combos from the command bar (View menu
      submenus already carry them with checkmarks) — done:
      Verified: match screenshot shows the Orion/Argon legend,
      score y labels (2/0) and eval labels (+100/0/-100), and no
      Language/Theme combos in the command bar (2026-12-11)
- [x] `ui`: Slint window cannot be resized by the user and the
      right column does not scroll (owner report) — explicit
      min/max window size properties so the OS resize handles
      work; bounded ScrollView height (`vertical-stretch` +
      `min-height: 0`) so the panel column actually scrolls —
      done: Verified: SetWindowPos captures at 1500x900 and
      1020x820 both took effect (previously fixed by width/
      height); match screenshot shows the scroll viewport
      bounding panel content (2026-12-11)
- [x] `ui`: Slint eval bar not aligned with the board (owner
      report) — moved into the board row under the top label so
      its top/bottom edges match the board; panel combos get a
      small min-width so they never overflow the column at
      narrow window widths — done: Verified: narrow screenshot
      shows the eval bar edges flush with the board and the
      Analysis combo fully inside the panel (2026-12-11)
- [x] `ui`: Slint right column tied to the window's right edge
      (owner request) — column/ScrollView `horizontal-stretch: 1`
      instead of fixed 340px, so the panel fills the remaining
      width instead of clipping when the window is narrower —
      done: Verified: 1020px-wide screenshot shows the panel
      filling to the right margin (FEN field, Engines text,
      Analysis combo all inside) (2026-12-11)
- [x] `ui`: Slint top rows stretch vertically (New game row ~85px
      tall after the bottom rows moved into the panel) and the
      panel Analysis-engine combo is clipped at the right edge —
      fixed heights + `vertical-stretch: 0` on the top command
      rows, `horizontal-stretch: 1` on panel ComboBoxes — done:
      Verified: release screenshot shows normal-height button/
      mode/language rows and the full Analysis-engine combo
      inside the panel (2026-12-11)
- [x] `ui`: Slint right column mirrors the egui panel disposition
      (owner report: column looks empty) — pinned header (title,
      turn, score, analysis-engine selector) + charts, scrollable
      sections (opening/material, coach, thinking, moves, match
      controls incl. speed presets and color labels, standings,
      FEN field, engines list); match/FEN controls move from the
      bottom rows into the panel; opponent selector back to
      menu-only like egui — done: Verified: `cargo test --release`
      152 passed 0 warnings; release screenshots in VsEngine mode
      (full panel: header/Material/Moves/FEN/Engines) and during a
      feedback-port match (pinned charts + opening/thinking in the
      scroll area) (2026-12-11)
- [x] `ui`: Slint command bar layout (owner request) — difficulty
      back to menu-only (remove the level radios from the bar; the
      Game ▸ Difficulty submenu stays), mode (and player color)
      radio groups horizontal like egui instead of vertical stacks
      — done: Verified: release screenshot shows one horizontal
      mode row (Against engine/Engine vs engine/Analysis/Two
      players + White/Black), no difficulty in the bar, default
      launch is Slint v0.9 (2026-12-11)
- [x] `ui`: Slint is now the default window (owner decision
      2026-12-11) — bare launches and `--console`/`--port` open
      Slint, `--egui` keeps the legacy window as explicit fallback,
      `--slint` still accepted; license deferred (local use only,
      see audit row below); app bumped to 0.9.0.0 (milestone-close)
      — done: Verified: `cargo test --release` 152 passed
      0 warnings, gate OK (0.9.0.178); no-flag launch screenshot
      shows the Slint window titled v0.9, `--egui` launch shows
      the legacy window and quits cleanly (2026-12-11)
- [x] `ui`: Slint drag-to-move (press selects, release on another
      square moves; click-click kept) — board-level overlay
      TouchArea feeding press/release square handlers — done:
      Verified: `cargo test --release` 152 passed (new
      `square_idx_at_bounds`), gate OK; live release screenshot
      shows a game played through the new handlers (1.e4 Nf6
      2.f4 Nxe4 with coach/analysis) (2026-12-11). Last declared
      parity gap closed; the default-UI flip awaits the owner's
      license decision
- [x] `ui`: Slint port increment 3 (final parity) — match charts
      (cumulative score + per-ply eval trace pinned above the panel,
      egui `pinned_score_chart`/`draw_eval_chart` semantics), keyboard
      shortcuts beyond the menus (Esc closes dialogs, F1 toggles
      About, via a `FocusScope` capture handler), window-bounds
      persistence (logical size/position in settings, Slint only),
      promotion picker replacing auto-queen, hanging-piece board
      markers — done: Verified: `cargo test --release` 151 passed
      0 warnings (new chart-commands + settings bounds roundtrip
      tests), gate OK; live match over the feedback port showed
      both chart frames building with the eval trace, the hanging
      marker on d5, and `WindowWidth/Height/X/Y` persisted in
      settings.json (2026-12-11). Drag-to-move remains open
- [x] `ui`: Slint port increment 2 — File/Game/View/Help menus +
      unified error dialogs (title/reason/hint/primary action, egui
      parity per AGENTS §Menus/§Error dialogs) with About, Log,
      PGN-export and Game-files windows as menu destinations;
      clipboard via `arboard` (cached crate, deviation recorded in
      AGENTS.md) — done: Verified: `cargo test --release` 150 passed
      0 warnings (new error-action label test), gate OK, release
      screenshots show the menu bar and the dark error dialog on an
      invalid FEN loaded via the feedback port (2026-12-11).
      Remaining after: charts, keyboard shortcuts beyond the menu
      accelerators, window bounds persistence
- [x] `ui`: Slint board clicks never reach the callback (white piece
      never highlights, live `--slint` window) — explicit TouchArea
      size inside each square Rectangle + cache the squares model
      (only reset it when board/selection/targets change, so a
      50 ms poll rebuild cannot cancel a press) — done: Verified:
      debug log showed click idx 52 = e2 pawn then idx 36 = e4,
      user confirmed highlights/moves work live; temporary click
      debug removed (2026-12-11)
- [x] `ui`: Slint window ignores the persisted theme (settings say
      dark, window renders light) — bind `Palette.color-scheme` to
      the theme setting (dark/light/unknown = follow system) and
      the window background to `Palette.background` — done:
      Verified: a `changed win-theme` callback assigns
      `Palette.color-scheme` (a direct global binding is a parse
      error in Slint 1.19); release screenshot shows dark widgets
      and background with settings theme=dark (2026-12-11)
- [x] `ui`: Slint fresh launch must not inherit persisted match mode
      (board frozen with no match running, clicks dead) — start in
      VsEngine instead; match mode is entered via the mode radio +
      Play, as in egui the persisted mode is only a preference — done:
      Verified: new `initial_mode` unit test, live `--slint` launch
      reports `mode: engine` via feedback state (2026-12-11)
- [x] `ui`: Slint port increment 1 (main binary, `--slint` flag, egui

- [x] `ui`: Slint port increment 1 (main binary, `--slint` flag, egui
      stays default) — Slint window with board/labels/eval bar,
      command rows (mode/level/color radios, engine combos), right
      panel (status/opening/material/coach/thinking/history), human
      modes with searches on threads + Timer drain, match mode via
      runner thread, FEN row — done: Verified: `cargo test --release`
      148 passed 0 warnings, release `--slint` window opens and stays
      up, feedback socket e2e (ping/fen/state/quit) green, gate OK
      (2026-12-11). Remaining parity: menus, error dialogs, charts,
      save/load games, keyboard shortcuts, window bounds
- [x] `audit`: Slint spike evaluation (`spikes/slint-board/`, separate

- [x] `audit`: Slint spike evaluation (`spikes/slint-board/`, separate
      crate, main binary untouched) — native-feel widgets (button,
      combo, dialog window), PNG board with click-to-move via shakmaty
      legality, EN/IT sample strings — done: spike built clean on
      Windows (Slint 1.19.1, software renderer, `compat-1-18`) and
      the port landed in the main binary with the default flipped
      at 0.9.0.0. macOS run + screenshots still pending owner check
      (2026-12-11)
- [x] `audit`: Slint license decision before distributing any binary
      containing Slint (GPLv3/commercial vs project MIT) — decided
      by the owner 2026-12-12: the whole program adopts Slint's
      GPLv3 terms (`LICENSE` = GPL-3.0-only, Cargo license field),
      replacing the previous MIT terms; distribution under GPLv3
      obligations — done: Verified: release gate OK, LICENSE text
      verified (header/tail/size) against the Slint-bundled
      GPL-3.0-only copy (2026-12-12)
- [x] `ui`: Iced migration abandoned (owner decision, 2026-12-11) —

- [x] `engines`: Orion engine by Orion (`src/engines/orion.rs`, engine
      v0.1.0) — parallel-root full-window search, material+PST eval.
      Integrator delivery fixes: root `is_draw()` early-return produced
      an empty ranking on drawn-but-legal positions (validator fault;
      now ranks normally, regression test added); `board.pieces()`
      corrected to the real `board.pieces_iter()` API; single-move
      play failure degrades to `None`. Registered after spark, l10n
      row added, app 0.7.0 → 0.8.0 — done: Verified:
      `cargo test --release` 148 passed 0 warnings (9 Orion tests +
      conformance loop), `--selfcheck` orion PASS, gate OK, `--diag`
      orion startpos 5530 nodes/3 ms b1c3 +0.30 / kiwipete 819011/342 ms
      e2a6 −0.41, `--match orion ember --games 2 --depth 2` → ember
      2–0 (Orion is weak at short depths; no strength target in spec)
      (2026-12-11)
- [x] `engines`: Qwen4 0.2.0 multi-core root search by the Qwen4 author
      (spec §3.11): deterministic parallel split over
      `min(cores, root moves, 16)` scoped workers, full-window root
      scores (depth-capped results identical to 0.1.x), shared
      deadline/cancel polling, aggregated nodes — done: Verified:
      `cargo test --release` 139 passed 0 warnings (3 new multi-core
      tests), `--selfcheck` qwen4 PASS, gate OK, `--diag` depth 3
      nodes identical to 0.1.1 (9850 startpos / 436586 kiwipete) at
      ~4× speed (234 ms kiwipete), `--match qwen4 ember --games 2
      --depth 3` → qwen4 1.5–0.5 (2026-12-11)

- [x] `engines`: Spark engine by Muse Spark — parallel multi-core
      tapered-evaluation engine (`src/engines/spark.rs`, engine v0.1.0):
      PeSTO-style MG/EG eval + pawn structure/king shelter/outposts/
      threats, PVS + LMR + futility quiescence, `std::thread::scope`
      root split across all CPUs with deterministic merge; app 0.6.0 →
      0.7.0, l10n row added, registered before `random` — done:
      Verified: `cargo test --release` 136 passed 0 warnings (10 new
      Spark tests + conformance loop), `--selfcheck` PASS (spark mate/
      queen/deadline ok), gate ALL CHECKS OK, `--diag` spark startpos
      10535 nodes/6 ms d2d4 +0.34 / kiwipete 218882/125 ms d5e6 +0.54,
      `--match spark ember --games 2 --depth 3` → spark 1.5–0.5
      (2026-12-11)
- [x] `ui`: remove the Best moves and Hanging pieces panel sections
      (owner request) — panel blocks and their l10n keys only; the
      board hanging markers stay (owner clarification), hanging data
      stays in the snapshot, coach/material/thinking unchanged — done:
      Verified: `cargo test --release` 126 passed, release build
      0 warnings (`try_move_uci` now test-only), gate OK, GUI smoke
      (2026-12-11)
- [x] `menus`: mode selection in the egui Game menu was a nested
      dropdown submenu — flattened to direct round radio rows in the
      menu itself (native macOS menu keeps its Mode submenu, muda has
      no radio item); AGENTS.md menu structure updated — done:
      Verified: `cargo test --release` 123 passed 0 warnings, gate OK,
      GUI smoke (2026-12-11)
- [x] `ui`: round radio indicators in the command bar — mode,
      difficulty and player-color selectors were square text buttons
      with a ✓ prefix (widget choice mirroring the menus); switched to
      egui native `radio_value` (circle + dot). Menus keep the ✓
      pattern (AGENTS.md standing decision) — done: Verified:
      `cargo test --release` 123 passed 0 warnings, gate OK, GUI
      smoke (2026-12-11)
- [x] `menus`: move language selection into the menu only — removed
      the language label + autonym buttons from the command bar (View ▸
      Language radio already exists in both the egui menu bar and the
      native macOS menu); the theme cycle button stays in the bar —
      done: Verified: `cargo test --release` 123 passed 0 warnings,
      gate OK, GUI smoke launches (2026-12-11)
- [x] `ui`: player labels above/below the board — engine name per side
      (or "Human" for the human side in VsEngine, both sides in
      Analysis/Two players), following the flip (top label = side
      sitting on top), in every mode — done: Verified:
      `cargo test --release` 123 passed 0 warnings (new
      `board_side_labels_follow_mode_color_and_flip` covering
      VsEngine both colors + flip, TwoPlayers, match pair/current
      assignment), gate OK, GUI smoke (2026-12-11)
- [x] `ui`: current best move + PV visible in the match Thinking
      panel — human modes already showed Best-so-far/PV from
      `candidates`, but match searches reported only depth/nodes
      (`SearchProgress` discarded the candidate list), so during matches
      the Thinking section showed no move at all; plumbed candidates
      runner → event → panel (and snapshot), per search phase — done:
      Verified: `cargo test --release` 122 passed 0 warnings (runner
      progress now asserts candidates; app test asserts
      `thinking_best` from match progress), spike feature still
      compiles, gate OK, GUI smoke (2026-12-11)
- [x] `ui`: app icon + professional accent color in the shipped egui
      UI — generated app/window icon (`assets/icon.png`, viewport icon,
      macOS bundle icon), deep-green accent on the primary command-bar
      actions (New game/Hint) and board selection/target marks; board
      square colors unchanged (PLAN §6.1) — done: Verified: icon
      generated by `tools/make_icon.py`, default release builds, GUI
      smoke stays open (viewport-icon path), selfcheck PASS, gate OK
      (2026-12-11)
- [x] `ui`: Iced migration abandoned (owner decision, 2026-12-11) —
      spike code (`src/iced_spike.rs`), the `iced-spike` feature, the
      `iced` dependency and the `--iced` flag removed; egui is the only
      UI. The earlier preparation (feedback repaint callback,
      pieces-as-bytes) stays as harmless boundary hygiene — done:
      Verified: `cargo test --release` green, default egui launch
      smoke, gate OK (2026-12-11)
- [x] `ui`: theme light/dark/system toggle — one cycling button in the
      command bar (mirrored by a View ▸ Theme radio submenu in both
      the egui and native macOS menus), persisted as `Theme` in
      settings (default `system`, egui `ThemePreference`), applied live
      — done: Verified: `cargo test --release` 122 passed 0 warnings
      (new `theme_cycle_and_set_validate_values` + settings roundtrip/
      bogus-theme fallback), gate OK, release GUI launch smoke on
      Windows (window stays open, startup logged) (2026-12-11)
- [x] `ui`: match thinking timer runs across mover/evaluator phases —
      with the evaluator outside the pair (analysis=Argon, Ember vs
      Argon, time 2s/move) Argon showed 4s: the runner's per-ply
      evaluation search inherited the mover's elapsed time because
      `thinking_started` was not reset when `MatchSearchProgress`
      switched engine — repro: live game 5 log cadence alternates
      4s/2s (Ember ply = mover 2s + Argon eval 2s). Fixed: timer
      restarts on engine switch in `MatchSearchProgress` (PLAN §6.6
      intent updated) — Verified: `cargo test --release` 121 passed
      0 warnings on Windows (new
      `match_thinking_timer_resets_on_engine_switch`), gate OK
      (2026-12-11)
- [x] `build`: Windows `run.bat` compatibility (macOS `run.sh`
      untouched) — auto-fallback to the gnu toolchain when MSVC Build
      Tools are absent, no-args GUI launch still works, errors pause
      instead of closing the window — done: Verified: `run.bat
      --selfcheck` PASS via real `cmd.exe` on Windows x86_64
      (`stable-x86_64-pc-windows-gnu`, all engines conformance ok) and
      no-args `run.bat` GUI launch stays open (startup logged, feedback
      port bound); fixed a batch parse bug (parentheses in an `echo`
      inside an `if` block) that made the launcher exit instantly;
      gate ALL CHECKS OK (2026-12-11)
- [x] `engines`: Qwen4 mis-evaluated the Caro-Kann book-end position
      (`rnbqkbnr/pp2pppp/2p5/8/3PN3/8/PPP2PPP/R1BQKBNR b KQkq - 0 4`):
      at depth 3 it picked `d8d4` scoring +8.55 for White while
      Ember/DeepSeek/Argon all pick `g8f6` at +0.30…+0.49 — root cause
      (found 2026-12-11): `rank_candidates` ordered by White value
      alone, so as Black Qwen4 played White's best move; live match
      evidence: `8...Qd6` −553cp, `10...e5` −585cp, `12...Kd8` −743cp
      (Argon depth-4 losses). Fixed by the Qwen4 author in `qwen4.rs`
      only (engine 0.1.0 → 0.1.1; ranking now best-first for the side
      to move; three Black regression tests added) — done: Verified:
      `cargo test --release` 126 passed 0 warnings, `--selfcheck`
      qwen4 PASS, gate OK, `--match ember qwen4 --games 2 --depth 2`
      → qwen4 1.5–0.5 (won game 1 as Black, checkmate in 52 plies)
      (2026-12-11)
- [ ] `build`: M5 final manual checks only — GUI click-through on a
      desktop session (board/menus/match panel), airplane-mode run
      (network physically off; selfcheck+match), first real Windows
      build/run. Tag `simplechess-v0.3.0.0` + `dist/` artifact already
      cut (see Done); gate script green.

## Done

- [x] `ui`: match searches report per-depth progress to the GUI
      (`SearchProgress` runner event → `MatchSearchProgress`), so the
      thinking line shows the depth actually reached even under a time
      budget instead of a bare “Depth …”; and the White/Black pair
      selectors follow the board orientation like the color labels
      (top side's selector first, swapping with Flip) — Verified:
      `cargo test --release` 121 passed 0 warnings (new runner progress
      test + GUI depth test), gate OK (2026-12-12)
- [x] `ui`: match evaluation always comes from the user-selected engine,
      even outside the pair — the runner now searches the position after
      every played move with the designated evaluator (shared
      `Arc<Mutex<EngineId>>`, switchable mid-match; mover's own score
      reused when it is the evaluator) and reports only its score;
      played moves are unaffected (runner test: external evaluator,
      identical moves) — Verified: `cargo test --release` 121 passed
      0 warnings, gate OK (2026-12-12)
- [x] `ui`: evaluation engine selectable in a pinned selector at the top
      of the side panel (drives the analysis-engine setting in every
      mode; in matches it becomes the designated evaluator when it is
      in the pair, with trace reset on change; panel combo and menus
      route through the same refresh) — Verified: `cargo test --release`
      121 passed 0 warnings (new
      `eval_engine_selection_drives_designation`), gate OK, GUI
      screenshot check (2026-12-12)
- [x] `ui`: colored transport icons for Play/Pause/Stop (painted shapes:
      green triangle, amber pause bars, red stop square; gray when
      disabled; localized hover tooltips; same enable logic as the text
      buttons they replace) — Verified: `cargo test --release` 117
      passed 0 warnings, gate OK, GUI screenshot check (2026-12-12)
- [x] `ui`: displayed evaluation always comes from one designated engine
      (analysis engine in human modes; in matches the analysis engine if
      in the pair, else the first match engine) — opponent-search results
      no longer overwrite candidates/score, and match bar/trace ignore
      the other engine's scores; coach still scores from the searches
      that actually ran — Verified: `cargo test --release` 121 passed
      0 warnings (updated eval-bar gating test +
      `displayed_evaluation_comes_from_eval_engine_only`), gate OK
      (2026-12-12)
- [x] `ui`: board Flip restored (orientation lock superseded by owner
      clarification) and the White/Black engine labels follow the board:
      top side's label first, swapping when flipped (eval bar's white
      segment also sits on White's side) — Verified: `cargo test
      --release` 121 passed 0 warnings (labels test covers both
      orientations), gate OK (2026-12-12)
- [x] `ui`: board orientation locked to the standard view (White at the
      bottom, Black at the top, as on a physical board) — Flip board
      removed from the toolbar, egui menu bar and native macOS Game
      menu (l10n key removed); rendering/input/arrow mapping is
      standard-only and a persisted `Flipped=true` is ignored on load
      (field kept always-false for settings/save-file compatibility) —
      Verified: `cargo test --release` 121 passed 0 warnings, gate OK,
      GUI screenshot check: no Flip button, White pieces at the bottom
      (2026-12-12)
- [x] `ui`: match transport controls are now Play/Pause/Stop (replacing
      the Start/Stop toggle) — Pause sets a shared flag the runner polls
      between moves (book plies included; a running search finishes its
      move first), Play starts or resumes, Stop cancels and clears the
      pause so the runner wakes to observe cancel — Verified: `cargo
      test --release` 121 passed 0 warnings (new
      `pause_freezes_runner_until_resumed` thread test +
      `match_pause_resume_stop_controls`), gate OK (2026-12-12)
- [x] `engines`: Argon engine reviewed and registered (own blind
      implementation v0.1.0) — no integrator edits to `argon.rs`
      (sha256 d1c26015… verified before/after; the author session
      revised the file once mid-review at 17:59, re-verified on the
      final bytes); static review: PST indices mirrored for Black,
      moves played unconditionally, deterministic, tick-polled aborts,
      complete rankings. App bumped to 0.6.0.0, l10n description added
      — Verified: `cargo test --release` 121 passed 0 warnings (7 Argon
      tests + conformance loop), `--selfcheck` PASS, `--diag` argon
      startpos 2237 nodes/3 ms d2d4 +0.52, kiwipete 74198/153 ms e2a6
      +0.67 (agrees with Ember/Qwen4), `--match ember argon --games 2
      --depth 2` 1.5-0.5, gate OK (2026-12-12)
- [x] `ui`: live centipawn eval mini-chart pinned under the match
      points chart — per-ply searched scores (White perspective,
      clamped ±1500) traced during the current game, updated every
      searched move; book plies excluded, trace resets each game
      (owner chose this over points-only after noting the points chart
      stays flat mid-game while centipawns move) — Verified: `cargo
      test --release` 121 passed 0 warnings (new
      `eval_trace_tracks_searched_moves_only`), gate OK, GUI screenshot
      check: green trace updating during game 2 under the points chart
      (2026-12-11)
- [x] `ui`: match score chart stays visible from match start — the
      pinned block now renders an empty chart frame (axes/grid/legend)
      while game 1 is still running instead of vanishing until the
      first result lands (`pinned_score_chart` returns an empty series
      when `match_total > 0` but no games have finished; live state
      confirmed the cause: game 1 of 16 in progress, zero records) —
      Verified: `cargo test --release` 121 passed 0 warnings, gate OK,
      GUI screenshot check after a 2-game match (2026-12-11)
- [x] `ui`: opening-book plies are labeled “Opening book” in the
      thinking line instead of a bare “Depth 0” — explicit `book` flag
      plumbed runner → `MatchMove` → GUI `book_active`; also no bare
      Depth 0 under time budgets before the first completed depth
      (`…` instead) — Verified: `cargo test --release` 121 passed
      0 warnings (new `book_moves_label_thinking_as_opening_book`),
      gate OK (2026-12-11)
- [x] `ui`: match score chart pinned above the panel scroll area
      (same treatment as the eval score, per owner clarification that
      "score" meant the chart) — moved from under the standings to the
      pinned block under the status/score lines, gated by
      `pinned_score_chart()` (match mode + ≥1 finished game); Moves
      history stays in the scroll area — Verified: `cargo test
      --release` 121 passed 0 warnings, gate OK, GUI screenshot check:
      chart visible at panel top after a 2-game match (Ember 2-0,
      green arrow on the final move) (2026-12-11)
- [x] `engines`: DeepSeek engine reviewed and registered (own blind
      implementation v0.1.0) — no integrator edits to `deepseek.rs`
      (sha256 verified before/after); static review: PST ranks mirrored
      for Black on all tables, moves played unconditionally (no
      release-profile `debug_assert!` trap), deterministic, tick-polled
      aborts, complete rankings incl. depth 0 / single move. App bumped
      to 0.5.0.0, l10n description added — Verified: `cargo test
      --release` 121 passed 0 warnings (10 DeepSeek tests + conformance
      loop), `--selfcheck` PASS, `--diag` deepseek startpos 7392 nodes/
      19 ms b1c3 +0.42, kiwipete 279817/1219 ms d5e6 -0.20 (differs from
      Ember/Qwen4 e2a6 — evaluation difference, not conformance),
      `--match ember deepseek --games 2 --depth 3` 1.5-0.5, gate OK
      (2026-12-11)
- [x] `ui`: score pinned above the side-panel scroll area (strong,
      larger "+1.06 · Depth 2" line under the status text) while the
      rest of the panel — Moves list included — scrolls in its own
      `ScrollArea` — Verified: `cargo test --release` 121 passed
      0 warnings (new `score_label_shows_best_score_and_depth`), gate
      OK, GUI screenshot check: pinned score visible with best moves
      and thinking populated (2026-12-11)
- [x] `ui`: match budget presets are now depth 1/2/4/8 and time
      1s/2s/4s/8s (was depth 1–4, time 250/500/1000 ms; defaults updated
      to depth 2 / 1 s so they are presets) via `MATCH_DEPTH_PRESETS` /
      `MATCH_TIME_PRESETS_MS` — Verified: `cargo test --release` 93
      passed 0 warnings (new `match_budget_presets_are_powers_of_two`),
      gate OK (2026-12-11)
- [x] `docs`: seeded opening-book note added to `ENGINE_SPEC.md` §3.10
      (book plies are runner-side; the engine simply searches the
      resulting position, either side to move; seed reproducibility and
      the genuine-best contract unchanged) — Verified: grep + release
      gate OK (2026-12-11)
- [x] `docs`: MIT `LICENSE` added (text downloaded from the choosealicense
      MIT template, © 2026 Francesco Ferrara), `README.md` rewritten
      (features, engines, DMG/source run, CLI, feedback interface,
      versioning) with a real captured GUI screenshot
      (`screenshots/main-window.png`, Kiwipete loaded via the feedback
      port) — Verified: gate OK, screenshot visually inspected
      (2026-12-11)
- [x] `build`: `dist/` keeps only the last 2 artifacts —
      `make_dist.sh` prunes older `SimpleChess-*` after each packaging
      run (git tags unaffected; only `simplechess-v0.3.0.0` exists) —
      Verified: packaging run pruned the 0.3.0.0 tarball, leaving
      0.4.0.5 + 0.4.0.4 dmg (2026-12-11)
- [x] `build`: version B now updates on every compilation — `build.rs`
      increments `build-counter.txt` and generates `BUILD`/`FULL`
      (0.4.0.N) at build time; `version.rs` keeps only X.Y.Z/DISPLAY
      literals, the release gate compares X.Y.Z only, and packaging
      stamps the artifact from X.Y.Z + counter — Verified: consecutive
      `--selfcheck` launches show 0.4.0.1 → 0.4.0.2 (+1 each, no loop),
      `cargo test --release` 121 passed 0 warnings, gate prints
      `version=0.4.0.N`, DMG named `...0.4.0.4...` matching the counter
      (2026-12-11)
- [x] `build`: macOS `dist/` artifact is now a `.dmg` —
      `packaging/make_dist.sh` stages a `SimpleChess.app` bundle (binary +
      Info.plist with versions from `src/version.rs`) and packs a
      compressed UDZO image; tarball fallback on other platforms —
      Verified: dmg checksum valid, mounts read-only with the bundle,
      bundled binary `--selfcheck` passed, gate OK (2026-12-11)
- [x] `ui`: cumulative score chart in the match panel under the
      standings — one line per engine over game numbers (origin before
      game 1, dots per game, legend with final totals), hand-drawn with
      the egui painter, fed by pure `match::score_series`; appears live
      as games complete and is final at match end (new l10n key
      `app.score_chart`) — Verified: `cargo test --release` 121 passed
      0 warnings (new `score_series_accumulates_per_game`), gate OK; GUI
      visual check pending owner relaunch (2026-12-11)
- [x] `match`: seeded opening book kills identical-game replays — match
      play itself stays deterministic/greedy-best (no per-move randomness;
      the per-move seed was unused), but each startpos game now begins
      from one of 8 book lines chosen by seeded permutation of the match
      seed (cycles reshuffle; custom start FENs skip the book) — Verified:
      `cargo test --release` 121 passed 0 warnings (book legality,
      selection variation, per-game book prefix integration test, updated
      forfeit expectation), CLI `--match ember qwen4 --games 4 --depth 2`
      shows 4 distinct openings (was game1 == game3), gate OK (2026-12-11)
- [x] `ui`: which engine has White/Black in the current match game is now
      written clearly — two prominent (strong, larger) lines in the match
      panel via `match_color_labels()`, updated every game — Verified:
      `cargo test --release` 121 passed 0 warnings (new
      `match_color_labels_follow_game_assignment`), gate OK (2026-12-11)
- [x] `build`: `--bench` CPU benchmark added (`src/bench.rs`): ~1 s
      single-threaded integer (xorshift), float (sqrt+sin) and 8 MiB
      memory-streaming workloads plus Kiwipete perft(4) rate, so `--diag`
      nps can be read against the machine — Verified: `cargo test
      --release` 121 passed 0 warnings (bench workload/report tests),
      `--bench` run on this machine (macos/aarch64, 8 logical cores):
      int ~0.33 Gops/s, float ~155-168 Mops/s, memory ~22-44 GB/s, perft
      19-46 Mnodes/s across two samples under GUI match load, gate OK
      (2026-12-11)
- [x] `docs`: `QWEN4_SPEC.md` renamed to `ENGINE_SPEC.md` and generalized
      into a reusable template (fill-in `<engine-id>`/`<Author>`/`<Name>`,
      zero qwen4 references inside) so the same blind assignment can be
      handed to other AIs; all doc references updated except the three
      header comments in `src/engines/qwen4.rs` (integrator does not edit
      Qwen4's engine file — left for Qwen4 to refresh) — Verified: grep
      shows no `QWEN4_SPEC` outside `qwen4.rs` + this row, gate OK
      (2026-12-11)
- [x] `match`: per-game White/Black assignment now visible in the match
      panel — verification showed the runner already swaps colors every
      game (`pair_colors` test + live match records alternating), but the
      panel only showed the fixed pair selectors, so the swap was
      invisible; the panel now labels the current game's White/Black
      engines under the match progress — Verified: `cargo test --release`
      121 passed 0 warnings (new `match_game_started_tracks_swapped_colors`),
      gate OK (2026-12-11)
- [x] `ui`: match length presets are now 2/4/8/16 (was 2/4/6/10) via
      `MATCH_GAME_PRESETS` in the Engine-vs-Engine panel — Verified:
      `cargo test --release` 121 passed 0 warnings (new
      `match_game_presets_are_even`), gate OK (2026-12-11)
- [x] `ui`: green arrow shows the last played move during
      engine-vs-engine matches (same drawing as the Hint arrow, gated by
      the Visual hints toggle; extracted as `arrow_move`) so a match can
      be followed ply by ply — Verified: `cargo test --release` 121 passed
      0 warnings (new `match_last_move_drives_arrow`), gate OK; GUI
      check in a live match pending owner relaunch (2026-12-11)
- [x] `ui`: evaluation bar fixed during engine-vs-engine matches — the
      match runner now reports the chosen move's search score with each
      `MovePlayed` (`match.rs` -> `EngineEvent::MatchMove.score`), the app
      keeps it in `match_eval` and the bar (`eval_white_share`) uses it in
      match mode, where no analysis search feeds `candidates` — Verified:
      `cargo test --release` 121 passed 0 warnings (new
      `match_move_score_feeds_eval_bar`), `--selfcheck` passed, CLI
      `--match ember qwen4` smoke ok; GUI check in a live match pending
      owner relaunch (2026-12-11)
- [x] `engines`: Qwen4 engine registered (own blind implementation
      v0.1.0) in `src/engines/mod.rs` — `qwen4.rs` delivered by Qwen4 and
      not modified by the integrator (sha256 verified before/after);
      two delivery bugs fixed by Qwen4 on integrator review (PST
      mirroring for Black; `play_trusted` hoisted out of `debug_assert!`,
      whose arguments release builds do not evaluate). App bumped to
      0.4.0.0 (new registered engine = new function set), l10n
      description finalized, registry-order test expectations updated
      (`settings.rs`/`app.rs` first-different engine `qwen4`) —
      Verified: `cargo test --release` 121 passed 0 warnings,
      `--selfcheck` passed (qwen4 conformance ok), `--diag` depth 3
      qwen4 startpos 9850 nodes/8 ms, kiwipete 436586/930 ms (same best
      moves as ember), `--match ember qwen4 --games 2 --depth 3` 1-1
      (2026-12-11)
- [x] `engine`: M4 study aids — `analysis.rs` (`cp_loss` + thresholds,
      hanging pieces, opening prefixes, material/captures), coach panel
      messages with capture/check facts, clickable hanging list + red
      dots, opening name and material lines in the side panel, Coach
      toggle restored (egui + native menus), snapshot gains
      coach_message/hanging — Verified: analysis test suite (cp_loss
      signs/mate swing, edge thresholds, hanging defended-safe, opening
      prefixes, material counts) green (2026-12-11)
- [x] `build`: M5 stamp — version bumped to 0.3.0.0 (milestone-close
      rule), `packaging/make_dist.sh` cuts
      `dist/SimpleChess-0.3.0.0-<platform>.tar.gz`, local git tag
      `simplechess-v0.3.0.0` created at the release commit — Verified:
      gate + artifact contents check (2026-12-11)
- [x] `build`: M0 scaffold — Cargo.toml (eframe 0.29, shakmaty 0.27),
      `version.rs`/`l10n.rs` (EFIGS + parity tests)/`settings.rs`/`log.rs`,
      `tools/check_release.py`, window with command bar + status panel —
      0.2.0.0 dev: Verified: `cargo test --release` 121 passed 0 warnings,
      `python3 tools/check_release.py` ALL CHECKS OK, `--selfcheck` passed
      (2026-12-11)
- [x] `ui`: M1 playable board (PLAN.md §8 M1 in `app.rs`: click→click
      and drag, highlights, promotion choices, local two-player, undo/flip,
      language buttons via l10n) — GUI compile-verified; manual click-through
      still pending on a desktop session (no display in the build agent)
- [x] `ui`: real menu bar — File/Game/View/Help dropdowns with Mode,
      Difficulty, Opponent/Analysis engine and Language submenus
      (checkmarks persisted), working shortcuts (Cmd/Ctrl+N/O/S/Z/Q, F1,
      Esc), FEN load field, About / Log-diagnostics / PGN-export dialogs
      (AGENTS.md §Menus) — Verified: menu-action integration tests green
      (new-as-Black engine reply, FEN load accept/reject, PGN headers),
      manual menu click-through pending on a desktop session (2026-12-11)
- [x] `ui`: unified explanatory error dialogs — every user-facing error
      opens one dialog with title, concrete reason, solution hint and a
      primary fix action (invalid FEN → Edit FEN focus; same-engine match
      → one-click Black repair; engine failure → New game reset + Show
      log), always also logged — Verified: dialog-state tests for all
      three sites green (2026-12-11)
- [x] `ui`: same-engine match trap fixed — diagnosed live via state.json/
      log (both match selectors persisted as `ember`, refusal only in the
      tiny status bar): settings load now repairs same-vs-same pairs,
      Start opens an explicit dialog with a one-click repair button,
      console gained `matchengines`/`startmatch`/`stopmatch` — Verified:
      settings repair + refusal/repair/start integration tests green
      (2026-12-11)
- [x] `engines`: Qwen4 engine deleted and replaced by a blind spec —
      previous variant-config implementation removed (`qwen4.rs` emptied
      to a placeholder comment, unregistered in `mod.rs`, preset removed
      from `engine.rs`); `ENGINE_SPEC.md` now carries the complete
      assignment contract (allowed API verbatim, behavioral contract,
      conformance positions) with the fundamental isolation rule: the
      Qwen4 session must not read any other engine's implementation
      (files, baseline search/eval, PLAN §5.3–5.5/5.9, or git history).
      Default match pair is Ember vs Random until delivery — Verified:
      registry no longer lists qwen4, suite green (2026-12-11)
- [x] `build`: TCP feedback command port on LAN — GUI launches bind
      `0.0.0.0:8765` by default (`src/feedback.rs`, line protocol with
      `SimpleChess> ` prompt, same commands as the stdin console,
      executed on the UI thread with repaint wakeup); `--port ADDR|off`
      and `SIMPLECHESS_BIND`/`SIMPLECHESS_PORT` override, localhost-only
      bind documented — Verified: live smoke against the real GUI
      (`fen`/`state`/`board`/`eval`/`quit` over TCP, clean exit 0,
      `state.json` written) and socket unit test on an ephemeral port
      (2026-12-11)
- [x] `build`: feedback port for behavior analysis — persistent log file
      mirror (`SIMPLECHESS_LOG`), atomic `state.json` snapshot of the live
      game (FEN/mode/candidates/pending/match), stdin `--console` command
      thread (`state/fen/board/moves/eval/log/new/undo/hint/mode/load/quit`),
      key events instrumented (startup, moves, engine choices, analysis,
      match results) — Verified: snapshot/console integration tests green,
      log file smoke via `--selfcheck` with `SIMPLECHESS_LOG` override
      (2026-12-11)
- [x] `ui`: native macOS menu bar via muda — NSApp main menu (app menu
      with Services/Hide/Quit, File/Game/View/Help, native accelerators
      shown as ⌘N/⌘O/⌘S/⌘Z/⌘Q/F1, check items rebuilt on state change);
      egui in-window bar kept only as non-macOS/failure fallback —
      Verified: builds 0 warnings, native-event mapping test green;
      visual check on the desktop still pending (2026-12-11)
- [x] `ui`: File menu save/load for the current game — one Game files
      dialog (name field + saved-games list with Load/Delete), saves are
      JSON in `<data-dir>/games/` (start FEN + UCI history + mode/settings,
      undo stack rebuilt on load), Cmd/Ctrl+Shift+S shortcut, broken
      files open the error dialog — Verified: save/load round-trip +
      broken-file test green (2026-12-11)
- [x] `ui`: game history + live engine thinking in the right panel —
      SAN move list (two columns, auto-scroll, last move bold) recorded
      per played move, and a thinking panel (engine name, depth/max,
      nodes, elapsed, best move+score+PV so far) fed by extended
      `Info`/`Done` events (nodes + engine id) — Verified: SAN recording
      and thinking-state tests green (2026-12-11)
- [x] `audit`: whole-repo audit fixes (2026-12-11) — localhost-default
      TCP port with line cap/read timeout and synchronous bind errors,
      stale-match/stale-search invalidation, match-thread panic catch,
      validator completeness, atomic settings/save writes with overwrite
      confirm, strict CLI parsing, PGN numbering from loaded FENs,
      language double-check fix, coach placebo removed, incremental
      repetition counts, hot-path allocation cuts (diag Kiwipete depth 3
      90 ms → 61 ms region), dead code deletions (nodes fields, console_tx,
      passed-pawn/shield branches, blanket dead_code allow), dialogue IO
      cached instead of per-frame — Verified: 60 tests green, 0 warnings
- [x] `engine`: illegal engine output forfeits the game, loudly —
      every search output is validated (legal/duplicate-free ranking,
      legal PVs, non-empty when moves exist; panics caught), match
      games end `IllegalMove` with fault engine+move in the record/PGN
      `[Fault]` header, human games send `EngineFault` and forfeit in
      the status panel; both open the error dialog naming engine,
      offending move and reason — Verified: validator tests + faulty/
      panicking engine forfeit tests + dialog-state tests green
      (2026-12-11)
- [x] `ui`: removed the on-board thinking overlay (floating badge +
      pulsing border) per owner feedback — thinking is now shown only
      by the spinners in the command/status bars outside the board,
      the progress cursor, and the side-panel thinking section
- [x] `ui`: match-mode thinking feedback — owner reported a live match
      "blocked": diagnosed via TCP port + log (match advancing ~3 s/ply
      at depth 3, FEN moved m26→m28 in 6 s) but no UI pending flags are
      ever set in EngineMatch mode, so no spinner/badge/thinking panel
      appeared. Match events now carry engine id + nodes and drive the
      same thinking UI (badge, status spinner, panel, per-move log,
      repaint while running) — Verified: match-event thinking-state
      test green (2026-12-11)
- [x] `ui`: trackpad board input fix — owner could not select/move pieces
      with the trackpad: per-square `interact(Sense::click())` replaced by
      raw pointer press/release mapped on board geometry (select on press,
      click→click and drag-release both move) — Verified: press/release
      integration test (drag e2→e4, click-click Nf3, black drag) green
      (2026-12-11)
- [x] `ui`: piece images — 12 embedded PNGs in `assets/pieces/` (256×256,
      generated by `tools/make_pieces.py` from system chess glyphs),
      textures via `src/pieces.rs` with letter fallback — Verified: PNG
      decode/dimension tests green, contact sheet visually audited,
      `cargo test --release` 65 passed (2026-12-11)
- [x] `engine`: M2 framework + baseline — trait `ChessEngine`,
      `AlphaBetaEngine` (negamax + quiescence + PST + iterative deepening),
      `choose_candidate` policy, perft spots in `--selfcheck` — Verified:
      mate-in-1/free-queen/promotion tests, perft 20/400/8902 + kiwipete 2039
      (2026-12-11)
- [x] `engines`: M2 registry + `ember`/`qwen4`/`random` modules behind the
      trait, conformance loop over all registered — Verified: registry +
      conformance tests green; `--diag` depth 3: ember startpos 2877 nodes
      6 ms, kiwipete 24129 nodes 90 ms; qwen4 startpos 3523 nodes 6 ms,
      kiwipete 31713 nodes 124 ms (release, 2026-12-11)
- [x] `ui`: M3 engine thread wired into the window — playing vs the
      selected engine (levels 1–5, opponent/analysis selectors), live
      evaluation bar + depth, clickable top-3, Hint arrow, mode/difficulty
      selectors, Engine-vs-Engine UI panel (selectors, budget, speed,
      live standings) — Verified: integration tests vs-engine reply +
      undo-to-start and UI match run green in `cargo test --release`
      (65 passed, 0 warnings); manual GUI click-through still pending
      on a desktop session (2026-12-11)
- [x] `match`: M5 engine-vs-engine core + CLI — `match.rs` runner
      (adjudication incl. repetition by position key, standings, PGN),
      `--match` headless; UI match mode still belongs to the M3 row —
      Verified: `--match ember qwen4 --games 2 --depth 2 --max-plies 60`
      → two draws at max plies, standings 1–1 pts, PGN headers correct
      (2026-12-11)
