# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

- [x] `ui`: pinned header proportions changed by the scrollbar fix — owner
      report 2026-12-30: nested header wrapper stretches the status box and
      row spacing; restore direct header children (scrollbar gutter stays
      only in the scroll body) — done in 0.14.0.0 (in development): wrapper
      removed, header children direct children of the column again; the
      14px scrollbar gutter lives only in the ScrollView (padding-right),
      header spans the full column width — Verified: cargo test --release
      341 passed / 0 failed (0 warnings), --selfcheck passed, pixel-measured
      via debug port 8766 (2026-12-30): status box 92→28px @1240x798 and
      35→28px @900x618, Score→Depth gap 41→8px / 11→8px, header right edge
      +14px (= full column width; default window matches the pre-lot12
      baseline 889..1333, status 28px), header divider y 451→257px in both
      phases, 14px gutter strip has zero bright pixels (no overlap);
      tools/check_release.py ALL CHECKS OK
- [x] `menus`: Hint shortcut = H (owner decision 2026-12-30) — menu shows
      the H shortcut; bare h and shift+h (H) both trigger Hint except
      while the FEN text field has focus (Ctrl/Alt/Meta+H never trigger)
      — done in 0.14.0.0 (in development): single mechanism, Game > Hint
      MenuItem `shortcut: @keys(Shift? + H)` (a FocusScope capture branch
      was tried first and removed — it never fired without a focused
      item, while the menubar-shortcut path is focus-independent);
      Verified: GUI matrix via debug port 2026-12-30 — native menu
      enumeration shows `Hint\tH` (+ popup OCR); menu click, bare `h`
      and `shift+h` each fire exactly one hint search (one `analysis …`
      log line, `hint_move` set, no double-trigger); `ctrl+h` no-op
      (state fields unchanged, 0 lines); `h` ignored while the opponent
      thinks (16 s budget, opponent then answers); `h` typed into the
      FEN field reaches the field (pixel diff) but triggers nothing —
      the field lives in a separate window (structural exclusion);
      release cargo test 341 passed, 0 failed, 0 warnings (forced
      rebuild); --selfcheck PASS; tools/check_release.py ALL CHECKS OK
- [x] `ui`: right-column scrollbar overlaps labels/text — owner report
      2026-12-30: the right column's vertical scrollbar draws over the
      texts (fluent overlay bar, 14px wide, at the scroll viewport's
      right edge, over the flickable); reduce the label-chip width and
      reserve a scrollbar gutter so the bar never covers text, and set
      a minimum right-column width so the value column keeps its usable
      width at the window minimum — done in 0.14.0.0 (in development):
      Verified: release cargo test 341 passed, 0 failed, 0 warnings;
      --selfcheck PASS; tools/check_release.py ALL CHECKS OK
      (version=0.14.0.340); GUI screenshots P1-P6 at 900/1240px in
      tournament/analysis/vs (en/es/de), zero text pixels under the
      14px scrollbar strip, board 296px with 109px gap at minimum
      width, no chip truncation (2026-12-30)
- [x] `ui`: native menu ESC-close leaves the UI thread unresponsive until
      the next real OS input — evidence: debug-port ping times out after
      ESC (10 s), single click wakes instantly; reproduced on pre-revision
      HEAD 3159bc2 (2026-12-29). LOTTO 10 watchdog attempt REMOVED
      (2026-12-29, stop condition): heartbeat watchdog + synthetic-input
      wake probed — SendInput moves (absolute zero-delta ±VIRTUALDESK,
      ±1px relative roundtrip; 100+ shots, all delivered ret=1, cursor
      net-zero), F13 key, wheel, posted messages (WM_NULL), SetCursorPos
      warps (transient and persistent, both directions) and
      menubar-position buttons NEVER wake the stuck thread (probe A
      0/11 twice, ~77 bursts/episode logged); only a mouse button event
      landing in the main-window client area wakes it (0.01–0.03 s,
      11/11 + reconfirmed; foreground call and warp-alone proven
      irrelevant). Clicks are not authorized for an unattended watchdog
      (could select/move a piece) — owner decision needed: button-based
      wake at a provably inert client-area point, or fix the hang at the
      winit/muda level (blocked synchronous SendMessage in
      GUI_INMENUMODE, RIP stable at NtUserMessageCall)
      Closed by owner decision (2026-12-30) as an accepted limitation,
      not fixed: the freeze is visible and any real click outside recovers
      instantly; watchdog attempts (lots 9-11) were removed.
- [x] `ui`: uniform control heights (buttons/dropdowns/chips same row) —
      owner report 2026-12-29: buttons and dropdowns visibly different
      heights: one 32px standard control height everywhere — chips
      26→32, explicit heights on panel rows and dialogs, in-row
      measurement ±0px — done in 0.14.0.0 (in development): Verified:
      release `cargo test` 341 passed, 0 failed, 0 warnings;
      `--selfcheck` PASS; `tools/check_release.py` ALL CHECKS OK; GUI
      per-mode/menu/thinking screenshots (2026-12-29)
- [x] `audit`: aggressive UI cleanup — orphan l10n keys, dead parameter,
      stale egui comments, untracked profile file — evidence: scout grep
      2026-12-29: orphan l10n keys removed, dead parameter removed,
      stale egui comments removed, profile file gitignored — done in
      0.14.0.0 (in development): Verified: release `cargo test` 341
      passed, 0 failed, 0 warnings; `--selfcheck` PASS;
      `tools/check_release.py` ALL CHECKS OK; GUI per-mode/menu/thinking
      screenshots (2026-12-29)
- [x] `ui`: split slint_ui.rs (tests/refresh/wiring), signature-guard
      refresh texts/charts, EngineInfo cache in slint_ui.rs, right-panel
      logical reorder per PLAN.md section 6.3 — evidence: none
      (behavior-preserving refactor): modules `slint_ui/mod.rs` +
      `refresh.rs` + `wiring.rs` + `tests.rs`, signature guards on the
      refresh paths, EngineInfo cache, right-panel reorder per PLAN §6.3,
      thinking-text cache — done in 0.14.0.0 (in development): Verified:
      release `cargo test` 341 passed, 0 failed, 0 warnings;
      `--selfcheck` PASS; `tools/check_release.py` ALL CHECKS OK; GUI
      per-mode/menu/thinking screenshots (2026-12-29)
- [x] `engines`: ENGINE_SPEC clarifications from the mistral5nanopyroclast
      integration audit — owner question 2026-12-28 (whose fault was the
      ply-as-moves mate score?): §2.2/§3.2 define `Mate(n)` in moves but
      §3.2 only demands sign+ordering and §4 only tested mate-in-1 (ply 1 =
      move 1, so the bug class is invisible); progress "top candidates"
      count undefined (§3.8 vs §3.11 "merged ranking"); §2.3 board API
      stale (no `play_trusted`/`pieces_iter`/`attacked_count`/
      `is_terminal_draw`, so authors use the slow `play()` path the spec
      lists). Amended ENGINE_SPEC.md only: mate-in-moves definition +
      conversion formula (§2.2 note, §3.2), a verified mate-in-2
      conformance row (`3q2k1/4R3/5PP1/8/8/8/8/4R1K1 w`, e7e8, Mate(2);
      probe-verified on pyroclast twins + qwen4sc, temporary test
      removed after verification), progress = top `multipv` candidates
      (§3.8/§3.11 aligned), §2.3 additions (`play_trusted`,
      `pieces_iter`, `attacked_count`, `is_terminal_draw` + hot-path
      note) — docs-only: Verified: `engines::tests` 6 passed after the
      probe removal; gate ALL CHECKS OK (`version=0.14.0.316`);
      `git diff --check` clean (2026-12-28). Fault split recorded in
      the reply: the delivered mate conversion broke the §2.2
      definition, but §3.2/§4 as written could not catch it (only
      sign/ordering + mate-in-1), and the progress/`play()` items were
      spec gaps, not author errors
- [x] `engines`: register the delivered Mistral 5 Nano Pyroclast pair
      (`mistral5nanopyroclast` multicore + `mistral5nanopyroclastsc`
      single-core, both v0.3.0, files
      `src/engines/{multicore/mistral5nanopyroclast,singlecore/mistral5nanopyroclastsc}.rs`)
      — owner request 2026-12-28; integrator audit before registering:
      fix mate-score conversion to moves (ply distance via
      `to_white_score`, was ply labelled as moves), truncate the
      progress callback to the top MultiPV candidates, and use
      `Board::play_trusted` in the search hot path (same moves,
      no behavior change); modules + registry + `feature_keys` +
      l10n desc rows (5 languages) + twin/normalization tests +
      README/PLAN/AGENTS lists; rides unreleased 0.14.0.0 (no app
      version change) — done in 0.14.0.0 (in development): Verified:
      release `cargo test` 331 passed, 0 failed (14 new module tests);
      forced-rebuild `cargo build --release` 0 warnings; `--selfcheck`
      PASS (both twins: mate in 1, free queen, 1 ms deadline complete
      ranking); `--diag` depth 3 twins identical node-for-node
      (startpos 9231 nodes best b1c3 +0.44, mc 5 ms / sc 20 ms;
      kiwipete 178917 nodes best e2a6 +2.17, mc 206 ms / sc 893 ms);
      `--match mistral5nanopyroclastsc random --games 1 --depth 2`
      clean 1-0 checkmate in 31 plies, PGN cites `0.3.0`; gate ALL
      CHECKS OK (`version=0.14.0.316`); `git diff --check` clean;
      audit clean (no unsafe, no I/O/process/network in engine files)
      (2026-12-28)
- [x] `ui`: remove the dead Level setting entirely — owner request
      2026-12-28 (audit: `settings.level` was persisted, clamped,
      snapshotted and carried in saved games but never read by play;
      the Slint layout declares `level`/`level-labels`/
      `level-changed` with no widget invoking them, and
      `start_opponent` always sends `Opponent{level: 5}`): remove
      the settings field + `Level` JSON key, the Slint property/
      callback/labels and handler, the `app.level1..5` l10n rows,
      the snapshot and saved-game level fields, the log-diagnostics
      level line and the selfcheck mention; PLAN/AGENTS/README
      current-state claims updated; the internal
      `SearchPurpose::Opponent{level}` contract stays (always 5,
      opponent strength is the header Budget); unknown `Level`
      keys in existing settings/saved-game files are ignored by
      the tolerant loaders — Windows platform — done in 0.14.0.0
      (in development): Verified: release `cargo test` 317 passed,
      0 failed; `cargo build --release` 0 warnings; `--selfcheck`
      PASS; gate ALL CHECKS OK (`version=0.14.0.315`); grep audit
      clean (only the legacy-key tolerance test still mentions
      Level); `git diff --check` clean (2026-12-28)
- [x] `match`: budget change pauses a live runner and applies
      immediately on resume — owner request 2026-12-28 ("voglio la
      pausa per cambio budget, e voglio che valga immediatamente";
      speed/delay stays pause-free and launch-scoped): the header
      Budget kind/value handlers now go through
      `budget_kind_changed`/`budget_value_changed` +
      `on_budget_changed`: a real change publishes the new budget
      into the runner's shared live budget (`Arc<Mutex<MatchBudget>>`
      in `MatchRequest`, re-read before every ply like the
      eval-engine Arc) and pauses the runner at the next move
      boundary, so Play resumes with the new budget from the next
      move — no series restart; without a runner, a VsEngine budget
      change on the opponent's turn restarts the pending opponent
      search with the new budget; re-selecting the current
      kind/value is a no-op (no spurious pause from combo
      refreshes); PLAN §6.6 intent + types listing updated — done
      in 0.14.0.0 (in development): Verified: release `cargo test`
      317 passed, 0 failed (new
      `live_budget_update_applies_from_next_ply_after_resume`,
      `budget_change_pauses_live_runner_and_publishes_live_budget`,
      `budget_change_restarts_pending_opponent_search_in_vs_engine`);
      `--selfcheck` PASS; CLI `--match mistral5nanosc random
      --games 1 --depth 2` clean 1-0 in 37 plies with the budget
      PGN header; gate ALL CHECKS OK; `git diff --check` clean;
      GUI click-through not obtained (covered by the UiState/runner
      unit tests) (2026-12-28)
- [x] `engines`: Mistral 5 Nano quiescence must not stand pat under
      check — repro: code audit 2026-12-27 (owner report: centipawn
      score oscillation while watching mistral5nano play; color-swap/
      mirror antisymmetry checks clean and a tempo-zeroed probe
      confirmed the opening oscillation is horizon parity, but
      `quiescence` returned the stand-pat score also under check,
      with non-capture evasions unexplored); both twins now search
      every legal evasion under check, bounded by the qdepth cap
      (qdepth 0 remains the static horizon fallback), new
      `quiescence_resolves_checks_and_honors_cap` test in both twins;
      integrator adds `feat.checkq` to the mistral feature list —
      done in 0.14.0.0 (in development), engine v0.1.2: Verified:
      release `cargo test` 314 passed, 0 failed; `--selfcheck` PASS;
      `--diag` depth 3 twins identical node-for-node (startpos 7500
      nodes b1c3 +0.10; kiwipete 416272 nodes e2a6 +1.20; node counts
      moved from 6784/451632 at v0.1.1, best moves/scores unchanged);
      gate ALL CHECKS OK (`version=0.14.0.314`); `git diff --check`
      clean; audit clean (no unsafe, no I/O/process/network in engine
      files) (2026-12-27)
- [x] `engines`: Mistral 5 Nano mobility must not depend on the side to
      move — repro `b1c3 b8c6 g1f3 g8f6 d2d4 d7d5`: legal-move mobility
      generated only the current side's moves, adding an unintended
      tempo-like term; both twins now use the two-color attacked-square
      differential and retain the explicit tempo term — done in 0.14.0.0
      (in development), engine v0.1.1: Verified: release `cargo test`
      312 passed, 0 failed; `--selfcheck` PASS; `--diag` depth 3 twins
      identical node-for-node (startpos 6784 nodes b1c3 +0.10; kiwipete
      451632 nodes e2a6 +1.20; mc 3/343 ms, sc 12/1351 ms); turn-only
      regression tests pass; `git diff --check` clean (2026-12-27)
- [x] `ui`: About window is not resizable (owner report 2026-12-27,
      after the engine technique tags landed) — `AboutWindow` in
      `src/ui/simplechess.slint` set only fixed `width`/`height`;
      now the `AppWindow` pattern (`preferred-width/height` 620x520
      initial, min 420x300, max 10000px; Slint rejects width+min/max
      together), so it drags bigger/smaller and the ScrollView +
      word-wrap text reflows — done in 0.14.0.0 (in development):
      Verified: release `cargo test` 310 passed, 0 failed;
      forced-rebuild `cargo build --release` 0 warnings; gate ALL
      CHECKS OK; `git diff --check` clean; pattern identical to the
      resizable main window; GUI drag check not obtained (synthetic
      debug-port clicks kept landing on the toolbar under window
      focus limits, same limitation as the About screenshot attempt)
      — manual drag is a two-second check (2026-12-27)
- [x] `ui`: About dialog lists every engine's implemented techniques
      (owner request 2026-12-27: "l'elenco degli engine, e tutte le
      cose che implementano ognuno (ad esempio PVS)") — central
      per-engine feature table `engines::feature_keys` in
      `src/engines/mod.rs` (l10n `feat.*` tags in 5 languages; twins
      share the base list, multi-core adds `feat.parallel`), audited
      against each engine's header/search code (PVS only where a
      null-window probe + re-search exists: basalt, deepseek, argon;
      TT only basalt; random gets no tags); `about_text` appends the
      translated tags under each Multi-core/Single-core bullet;
      PLAN/AGENTS About lines updated — done in 0.14.0.0 (in
      development): Verified: release `cargo test` 310 passed, 0
      failed (new `feature_keys_cover_every_engine_and_match_twins`
      + strengthened about test: basalt shows PVS/TT, mistral shows
      alpha-beta and not PVS); forced-rebuild `cargo build --release`
      0 warnings; `--selfcheck` not affected (no engine change);
      gate ALL CHECKS OK; `git diff --check` clean; layout by source
      (`wrap: word-wrap` Text in the About ScrollView, 620px dialog);
      GUI screenshot attempted via the debug port (several launches):
      synthetic focus/menu input never reliably opened the dialog
      under the covering Explorer window, so no pixel check —
      content is covered by the about_text unit test (2026-12-27)
- [x] `engines`: re-integrate the redone Mistral 5 Nano pair (owner
      request 2026-12-27; fresh redo, engine v0.1.0 in both `info()`,
      files `src/engines/{multicore/mistral5nano,singlecore/mistral5nanosc}.rs`
      modified 2026-12-27) — modules + registry + l10n desc rows (5
      languages) + twin/normalization tests restored, README/PLAN/
      AGENTS lists and ENGINE_SPEC example restored; supersedes the
      same-day removal (never shipped: 0.14.0.0 still unreleased, no
      app version change; `Board::king_square` stays removed, unused
      by the redo; one unused-import warning in the single-core twin
      fixed at landing); Windows platform — done in 0.14.0.0 (in
      development): Verified: release `cargo test` 309 passed, 0
      failed; forced-rebuild `cargo build --release` 0 warnings;
      `--selfcheck` PASS (both twins: mate in 1, free queen, 1 ms
      deadline complete ranking); `--diag` depth 3 twins identical
      node-for-node (startpos 6312 nodes b1c3 −0.28 / kiwipete 271408
      nodes e2a6 +0.68; mc 3/164 ms, sc 11/722 ms); `--match
      mistral5nanosc random --games 1 --depth 2` clean 1-0 checkmate
      in 27 plies, PGN cites `0.1.0`; gate ALL CHECKS OK; `git diff
      --check` clean; audit clean (no unsafe, no I/O/process/network
      in engine files) (2026-12-27)
- [x] `engines`: qwen4basalt/qwen4basaltsc search-defect batch 3 (owner
      work list, priority order) — (1) CRITICAL quiescence must explore
      all legal evasions when in check (today it stand-pats under check and
      only detects check via `moves.is_empty()`; add check-aware quiescence
      with a qply cap like Argon's MAX_QPLY=16 to bound perpetual chains);
      (2) HIGH draw recognition: `is_terminal_draw()` (insufficient material
      + 50-move) in negamax and quiescence of both twins (stalemate/mate
      already covered by `moves.is_empty()`; full `is_draw()` only where
      cheap); (3) HIGH search efficiency: share move-ordering heuristics
      across ID iterations without breaking §3.11 PV-identity (iteration-
      seeded shared heuristics merged in base UCI order + relaxed TT stamps
      for cross-iteration/sibling reuse); (4) MEDIUM eval closer to Argon's
      pawn structure (per-file doubling/isolation, chains, passed-pawn rank
      table) and king safety (shields); (5) MEDIUM time control: node counter
      aggregated across root moves and deadline checked between root moves so
      an expired deadline cannot start a new root-move subtree — version
      0.2.0 → 0.3.0 in both `info()` (playing behavior changes); Windows
      platform, A/B node counts vs 0.2.0 baseline from `--diag` —
      done in 0.14.0.0 (in development): Verified: release `cargo test`
      318 passed, 0 failed, 0 warnings (forced rebuild check clean);
      `--selfcheck` PASS (both twins in the conformance loop); shipped
      (1) check-aware quiescence (all legal evasions while in check, no
      stand-pat under check, MAX_QPLY=16 cap), (2) `is_terminal_draw()`
      at negamax/quiescence entry after the move-list test (mate still
      scores as mate), (3) iteration-seeded shared Heuristics — read-only
      snapshot per root move, local updates merged in base UCI order after
      each completed iteration (relaxed TT stamps DROPPED: unvalidated
      against §3.11 worker-count PV identity; stamp filter unchanged),
      (4) eval tuned to Argon (per-file doubled −12/−18 per extra pawn,
      isolated −14/−16 per pawn, passed-pawn rank tables MG [0,6,12,22,38,
      65,110,0] / EG [0,12,22,40,68,110,175,0], castled-only shield +10/
      pawn), (5) one node accumulator per worker across root moves +
      deadline/cancel checked between root moves. A/B `--diag` depth 3
      (same machine, same toolchain): startpos 3537→3689 nodes (+4%),
      kiwipete 219815→606790 (+176% — the intended cost of (1): full
      check-evasion chains in a check-heavy position), wall mc kiwipete
      70→239 ms / sc 396→1046 ms, best moves unchanged (b1c3 −0.02 /
      e2a6, score +0.57→+0.60 from (4)); twins still identical node-for-
      node; worker-count determinism test green with the new shared
      heuristics (2026-12-24)
- [x] `engines`: register the delivered Qwen4 Basalt pair
      (`qwen4basalt` multicore + `qwen4basaltsc` single-core, both
      v0.2.0, files `src/engines/{multicore/qwen4basalt,singlecore/qwen4basaltsc}.rs`,
      PVS + quiescence + transposition table + tapered eval) —
      modules + registry + l10n desc rows (5 languages) + twin/
      normalization tests + docs (PLAN/README/AGENTS lists);
      app bump 0.13.0.0 → 0.14.0.0 (adding an engine changes the
      user-visible function set, AGENTS §Versioning) — done in
      0.14.0.0 (in development): Verified: debug `cargo test` 323
      passed, release `cargo test --release` 318 passed, 0 failed/
      0 warnings; `--selfcheck` PASS (both Basalt twins: mate in 1,
      free queen, 1 ms deadline complete ranking); `--diag` depth 3
      twins identical (startpos 3537 nodes best b1c3 −0.02 /
      kiwipete 219815 nodes best e2a6 +0.57; mc 4/158 ms, sc 5/602 ms);
      `--match qwen4basaltsc random --games 1 --depth 2` clean PGN;
      gate OK (`version=0.14.0.304`), `git diff --check` clean,
      audit clean (no unsafe, no I/O/process/network in engine files)
      (2026-12-23)
- [x] `engines`: qwen4basalt/qwen4basaltsc efficiency batch 2 —
      transposition table (owner: "è fondamentale l'efficienza, perchè le
      partite vengono fatte a budget di tempo", batch 2 approved): Zobrist
      keys tracked incrementally (fixed-seed splitmix64 tables built once
      per `search()`, no unmake — the board API is play-only), per-worker
      `Tt` (1<<16 entries, ~1.5 MB each, mc) + single slot (sc), persisted
      across ID iterations, probe cutoff on stamp+depth (EXACT/LOWER/UPPER,
      aborted iterations break the ID loop), TT move first in move ordering
      (+200 000), fail-soft store after the node; mate scores ply-adjusted
      on store/restore; no TT in quiescence (v1); version 0.1.0 → 0.2.0 in
      both `info()` (TT changes playing behavior under time pressure) —
      done 2026-12-23: Verified: cargo test --release qwen4basalt 23/23,
      0 warnings; worker-count determinism test green (fresh empty TTs both
      paths); same-machine scratch A/B (median of 3 alternating runs,
      before = batch-1 deliverable + scratch bench): node counts mc
      33 956→24 896 / 592 000→434 150 / 222 596→175 433 and sc
      33 956→24 899 / 592 000→438 302 / 222 596→175 427 (−21…−27%);
      wall time mc 13→9 / 329→231 / 99→83 ms and sc 35→26 / 1399→1018 /
      396→320 ms (−13…−30%); audit clean (no unsafe, no new deps, no
      I/O, English-only); `python3 tools/check_release.py` ALL CHECKS OK;
      deliverables src/engines/multicore/qwen4basalt.rs +
      src/engines/singlecore/qwen4basaltsc.rs (0.2.0) only — bench
      scaffolding stayed in $TMPDIR/simplechess-q4b-test; registration
      into src/engines/mod.rs + l10n engine rows pending integrator step
- [x] `engines`: qwen4basalt/qwen4basaltsc efficiency batch 1 (owner:
      "è fondamentale l'efficienza, perchè le partite vengono fatte a budget
      di tempo") — allocation-free `evaluate()` (three per-leaf heap `Vec`s →
      fixed-capacity stacks with overflow guards) and deadline clock re-read
      only every 1024 nodes (cancel flag still polled per node; aborts are
      only noticed at iteration boundaries, so determinism is preserved) —
      done 2026-12-23: Verified: cargo test --release qwen4basalt 23/23,
      0 warnings, node counts identical to baseline (startpos 33 956 /
      kiwipete 592 000 / ply79 222 596 → eval value-identical); same-machine
      A/B (2 alternating cycles, baseline variant rebuilt from the same
      edits): neutral-to-positive, no regression — mc startpos +5–10%,
      sc ply79 +3–4%, big positions noise-dominated (mc bimodal from
      P/E-core thread placement). Absolute kN/s this session are ~2× lower
      than the baseline session for the SAME baseline code (machine load
      ~2.8: iTerm/WindowServer/coreaudiod) → cross-session numbers not
      comparable; official numbers come from --diag at integrator time.
      Deliverables stay unregistered until the integrator step
- [x] `ui`: remove the Stop transport button completely in every mode (owner decision 2026-12-23 "Rimuoverlo del tutto") — deleted the Tournament-only Stop rectangle, root properties/callback (`stop-enabled`, `tip-stop`, `match-stop-label`, `match-stop`), `on_match_stop` wiring, `set_stop_enabled`/label/tip refresh, `stop_enabled()` helper and UI stop assertions (test renamed `pause_stays_active_for_background_match`), and l10n keys `app.stop_match` / `tip.stop`; Play/Pause remain. App-level `stop_match_internal` kept for console `stopmatch`, New game / Load FEN and internal mode-switch stops; PLAN §6.3/§6.6/§9 aligned (no AGENTS Stop-button text existed) — done in 0.13.0.0: Verified: debug `cargo test` 300 passed, release 295 passed, 0 failed/0 warnings; builds 0 warnings; `--selfcheck` PASS; gate OK (`version=0.13.0.301`); isolated live screenshots v6_tournament4.png (Tournament idle: Play+Pause only), v6_tournament_running3.png (Tournament running: Play+Pause only, no Stop), v6_match_running.png (Engine vs engine running: no Stop), v6_vs.png (VsEngine: no Stop) (2026-12-23)
- [x] `ui`: show the right-panel Standings section only in Tournament (`root.mode == 4`), not in Engine vs engine (`root.mode == 1`) — owner feedback "in engine vs engine non ha molto senso la sezione standings"; guard changed to `root.mode == 4`, Rust standings-text composition untouched; PLAN §6.3/6.4 wording updated — done in 0.13.0.0: Verified: debug `cargo test` 300 passed, release 295 passed; isolated screenshots v6_tournament4.png / v6_tournament_running3.png (Standings present; populated run shows Glimmer 1 / Qwen4 1), v6_match_running.png (no Standings section; Opening follows Score/Depth), v6_light_tournament.png (2026-12-23)
- [x] `ui`: LabelChip background follows the theme with a clearly distinct dark/light surface (owner feedback "vorrei che le label avessero uno sfondo scuro/chiaro in tema con la label") — `Palette.color-scheme == ColorScheme.dark ? #333a42 : Palette.color-scheme == ColorScheme.light ? #d3dae2 : Palette.alternate-background` (unknown falls back to palette alternate); only LabelChip changed (InfoRows + combo chips inherit), border/radius/clip kept, SectionTitle and status panel keep alternate-background; PLAN §6.3 sentence added — done in 0.13.0.0: Verified: debug `cargo test` 300 passed, release 295 passed, 0 warnings; screenshots v6_tournament_running3.png (dark chips clearly lighter than panel, white text readable), v6_light_tournament.png (light chips clearly darker than panel, dark text readable), v6_vs.png (2026-12-23)
- [x] `engine`: deadline/timeout aborts must never yield `None`/empty ranked moves while legal moves exist — owner Tournament game 31 forfeit: deepseekv41flash1214sc vs qwen4mxfp8sc, BudgetTimeMs=250, ply 79 log line `15:11:28 match forfeit game 31: deepseekv41flash1214sc fault (engine returned no output) move ''` (log simplechess-2026-12-23.log line 5764, game result 0-1 IllegalMove plies=78, empty-move dialog). Root cause: engines returned None when a fixed-time deadline expired before depth 1 completed. Fix: every registered single/multi engine (deepseekv41flash1214/sc, qwen4 0.2.1/qwen4sc, qwen4mxfp8sc, argon, glimmer/glimmersc, museember11/sc, random) returns a complete valid ranking on deadline expiry (last completed depth, else deterministic depth-0 static ranking of all legal moves); cancellation (`ctx.cancel`) still returns `None`; baseline AlphaBetaEngine aligned; ENGINE_SPEC §3.4/§3.5/§3.9 + PLAN §5 updated; `validate_ranked` empty-ranked path unreachable after fix (validated before selection; match adjudicates terminal before searching). Reconstructed ply-79 FEN from log moves 1-78: `2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40` (48 legal moves); deterministic past-deadline repro previously returned None, now returns Some complete ranking for every engine and None on cancel. Depth-1 wall time measurement for deepseekv41flash1214sc at ply79 (release, unloaded): 280 ms / 197,252 nodes (just over the 250 ms budget — separate observation, no search rewrite). Versions bumped: deepseekv41flash1214/sc 0.1.1, qwen4 0.2.1, qwen4sc 0.1.2, qwen4mxfp8sc 0.1.1, argon 0.1.1, glimmer/glimmersc 0.1.3, museember11/sc 0.1.1, random 0.1.1 — done in 0.13.0.0: Verified: new tests `past_deadline_returns_complete_ranking_and_cancel_returns_none_at_ply79` (all registered engines) and `baseline_past_deadline_returns_complete_ranking_and_cancel_returns_none`, conformance tiny-deadline and `--selfcheck` now assert a complete valid `Some` ranking (selfcheck gates promptness + `validate_ranked`), ply-79 test also asserts cancel beats an expired deadline, and completed-depth arms in glimmer/glimmersc, qwen4/qwen4sc and qwen4mxfp8sc return `None` on cancel after depth>=1 (no version bumps: callers discard cancelled output, so game behavior is unchanged); debug `cargo test` 300 passed, release `cargo test --release` 295 passed, 0 failed/0 warnings; `cargo build` and `cargo build --release` 0 warnings; `--selfcheck` PASS (isolated temp env); gate ALL CHECKS OK (`version=0.13.0.298`); `git diff --check` clean (2026-12-23)
- [x] `ui`: delineate the right info column with a shared horizontal alignment grid — full-width `SectionTitle` bars with turquoise accent, fixed-width label chips ("button-like" `InfoRow`/combo labels), right-aligned value column edge across the whole column; structured InfoRows for Header Score/Depth, Material (captures as body text), Engine thinking (Engine/Depth/Nodes/Elapsed/Best/PV), and chip labels on White/Black/Budget/Games combo rows; status/opening/standings/coach/match progress remain delineated paragraphs; preserve callbacks/conditions/l10n, add l10n keys for the new labels — owner request; done in 0.13.0.0: design: shared 6px left/right inset on the right column (header + scroll), one 100px chip width for every chip/label, right-aligned value column, SectionTitle bars with Palette alternate-background + 1px border + turquoise 3px accent; new l10n keys `app.score`, `app.engine`, `app.opening`, `app.best`, `app.pv`; Rust exposes structured header score/depth, material value/captures and thinking engine/depth/nodes/elapsed/best/PV; status/opening/standings/coach/match text stay paragraphs. Verified: debug `cargo test` 298 passed, release `cargo test --release` 293 passed, 0 failed/0 warnings; `cargo build` and `cargo build --release` 0 warnings; `--selfcheck` PASS (isolated temp env); gate ALL CHECKS OK (`version=0.13.0.298`); `git diff --check` clean; review follow-up fixes: thinking throttle signature empty again at idle (`thinking_engine.is_none()` -> `String::new()`, immediate publish on restart), duplicate Material chip removed (right-aligned Material value + captures body text), `LabelChip` clip + ScrollView block indentation; live screenshots on isolated profile: v5_vs_material.png (loaded capture-rich FEN: Material bar + right-aligned +1.0 + captures `P/` row in VsEngine), v5_analysis_thinking.png (Analysis thinking rows Engine/Depth/Nodes/Elapsed/Best/PV populated with no blank-first-publish glitch), plus v4_a_vs_default.png, v4_b_match.png, v4_c_analysis.png, v4_d_german.png, v4_e_light.png, v4_long_engine.png (2026-12-23)
- [x] `ui`: stale native (muda/Win32) menu checkmarks accumulated after mode/selection changes — root cause: Slint 1.19 `MenuFromItemTree::activate` toggles `checked` via a property set that removes plain one-way bindings, and Muda's cached menu tree skips a native update when the new entry looks the same (so re-clicking the current item also stays unchecked). Fix: fresh model Rc identities for every one-way repeater-driven checkable group (`mode-labels`, `engines`, `analysis-choices` (Auto + engines, dedicated menu-only model), `languages`, `themes`) rebuilt on selection-signature change; menu-selection callbacks start a non-bypassable two-refresh-tick countdown (always wait both ticks, even when the signature changed, so Muda observes the activation toggle before the fresh model reapplies the check; non-menu changes with zero ticks rebuild immediately); only the four direct View toggles use two-way `checked <=> root.<flag>` with their bool root properties promoted to `in-out` (Slint rejects two-way links to `in` properties); analysis-auto stays `in` and Auto is a one-way repeater item (a two-way Auto lost its checkmark on re-click because refresh restored true before Muda rebuilt); root-cause note recorded in AGENTS Deliberate deviations — done in 0.13.0.0: Verified: debug `cargo test` 298 passed, release `cargo test --release` 293 passed, 0 failed/0 warnings (plain runs); `cargo build` and `cargo build --release` 0 warnings; `--selfcheck` PASS (isolated env); gate ALL CHECKS OK (`version=0.13.0.289`); `git diff --check` clean; unit test `menu_models_sig_tracks_selection_inputs`; live GUI verified on isolated profile: a-h matrix on the fix series (mode chain/toolbar/console keep single checks, White engine change, View Coach, Theme shift) and after the final Auto/countdown correction critical re-tests: Auto re-click with Game menu held open >1s shows single check on Auto (`v3_auto_reclick.png`), Analysis Argon single check then Auto single check (`v3_analysis_argon.png`, `v3_analysis_auto.png`), mode re-click still single check (`v3_mode_reclick.png`), Language Italiano single check moves and UI switches live to Italian (`v3_language_it.png`) — screenshots v2_a1_match_final.png, v2_a2_analysis_final.png, v2_a3_tourn_final.png, v2_a4_two_final.png, v2_a5_vs_final.png, v2_b_toolbar_final.png, v2_c1_analysis_final.png, v2_c2_match_final.png, v2_d_reclick_final.png, v2_e_white_argon.png, v2_f_analysis_argon.png, v2_f_analysis_auto.png, v2_g_coach_off.png, v2_g_coach_on.png, v2_h_theme_light.png plus v3_auto_reclick.png, v3_analysis_argon.png, v3_analysis_auto.png, v3_mode_reclick.png, v3_language_it.png (2026-12-23)
- [x] `ui`: debug-build-only local UI command port for driving the real GUI and taking screenshots — new `src/debug_ui.rs` (Windows GDI full-window `shot`, Win32 `SetCursorPos`/`mouse_event`/`keybd_event` for `click`/`move`/`key`; non-Windows Slint snapshot fallback and unsupported input errors) plus `#[cfg(debug_assertions)]` listener in `src/feedback.rs` (default `127.0.0.1:8766`, `SIMPLECHESS_DEBUG_PORT=off|N|ADDR`, distinct debug banner), `debug_rx` drained in `slint_ui::poll` for console fallbacks and direct handling of `shot`/`click`/`move`/`key`/`help` on the Windows debug-port client thread so native open menus do not block them (console fallbacks still run on the UI thread and wait for a modal native menu); no release behavior/version bump — implemented: Verified: debug `cargo test` 297 passed, release `cargo test --release` 292 passed, both 0 failed/0 warnings (plain runs, no profile overrides); `cargo build` and `cargo build --release` 0 warnings; `--selfcheck` PASS (isolated temp env); gate ALL CHECKS OK (`version=0.13.0.285`); `git diff --check` clean (2026-12-23); live GUI verified 2026-12-23 on isolated profile: help/state/settings/ping/mode/startmatch via debug port; shot captured normal window and open File/Game native menus (dbg_shot1.png 137527B, dbg_menu_vs.png 23795B, v_menu_file.png 139192B, v_menu_game_vs.png 140268B, v_menu_game_analysis.png 216751B); click opened menus and selected Argon as opponent (e1_white_before.png 133346B, e2_white_after.png 132806B); distinct debug banner and SIMPLECHESS_DEBUG_PORT override exercised
- [x] `ui`: changing engines mid-game applies immediately — in Engine vs Engine / Tournament a White/Black engine change while the match owns the current mode restarts a fresh single game / fresh series from startpos with the new pair (old runner cancelled, stale events discarded, standings/records reset, unpaused; background-paused Tournament in another mode left alone); Multi-core normalization maps to each engine's single/multi-core twin when available (else first pool engine) so the normalized pair stays distinct; in VsEngine changing Opponent engine while the opponent is to move cancels the pending search and starts a new one with the new engine; changing Analysis engine (or Multicore pool) updates the live match runner's evaluator Arc and the next evaluated move uses the new engine, with `auto` following the runner's actual Black engine even while a background-paused Tournament is frozen; same-selection Analysis engine change is a no-op; test builds use `Settings::default()` and a no-op `save_settings` so plain `cargo test` never touches the user profile — owner report; done in 0.13.0.0: Verified: new tests `match_engine_change_restarts_running_single_game` (includes stale-event discard), `match_engine_change_restarts_running_tournament`, `match_engine_change_leaves_background_frozen_tournament_alone`, `opponent_engine_change_restarts_pending_search_only_on_opponent_turn`, `analysis_engine_change_updates_live_match_evaluator`, `multicore_toggle_restarts_running_match_and_syncs_evaluator`, `background_paused_tournament_evaluator_stays_on_runner_black_engine`, twin normalization assertions in `core_mode_lists_and_normalization`; suite green (292 passed, 0 failed, release, 0 warnings, plain `cargo test` without profile overrides), `--selfcheck` SelfCheck passed, gate ALL CHECKS OK (`version=0.13.0.284`), `git diff --check` clean (2026-12-23); live GUI verified 2026-12-23 on isolated profile: startmatch qwen4sc vs glimmersc then White engine > Argon via real Game menu within ~1.3s -> log `match restarted: engine selection changed`, new pairing argon vs glimmersc, `MatchWhite: "argon"` persisted (gui_after_engine_change.png 41510B, gui_menu_check1.png 35755B, gui_menu_check2.png 35900B, gui_submenu_white.png 57331B)
- [x] `menus`: mode-aware Game menu engine selectors — show `Opponent engine ▸` only in Against engine (`mode == 0`), add `White engine ▸` / `Black engine ▸` radio submenus in Engine vs engine (`mode == 1`) and Tournament (`mode == 4`) mirroring the panel White/Black combos (`match-white-changed` / `match-black-changed`), and keep `Analysis engine ▸` (Auto + engines) in every mode; add l10n keys `app.white_engine` / `app.black_engine` (5 languages) and clean separators; docs `PLAN.md` §6.4/§6.6 and `AGENTS.md` menu structure aligned — done in 0.13.0.0: Verified: suite green (285 passed, 0 failed, release, 0 warnings), `--selfcheck` SelfCheck passed, gate ALL CHECKS OK (`version=0.13.0.284`), `git diff --check` clean (2026-12-23); live GUI verified 2026-12-23 on isolated profile: per-mode Game menu screenshots confirmed Opponent only in Vs and White/Black only in Match+Tournament with Analysis engine everywhere (v_menu_game_vs.png 140268B, v_menu_game_match.png 127410B, v_menu_game_analysis.png 216751B, v_menu_game_tournament.png 149437B, crops v_menu_game_*_crop.png); submenu check on Qwen4->Argon persisted (e1_white_before.png 133346B, e2_white_after.png 132806B, gui_submenu_white.png 57331B)
- [x] `ui`: stop the single-game Engine vs Engine runner when leaving
      EngineMatch so background freeze never locks human modes without
      a Stop button — leaving Engine vs Engine stops the single-game
      runner at the current position (board/history/fen_stack kept,
      `can_user_move()` true, Undo works immediately); only a running
      Tournament series pauses in the background and stays frozen until
      resumed/stopped; `set_mode` checks `match_owner_mode ==
      Mode::EngineMatch && mode != Mode::EngineMatch` and calls
      `stop_match_internal()`, docs PLAN §6.4/§6.6 aligned with
      `play_enabled()` — done in 0.13.0.0: Verified: new test
      `leaving_engine_match_stops_single_game_and_keeps_undoable_board`;
      background-runner tests switched to the Tournament owner; suite
      green (285 passed, release, 0 warnings, three consecutive runs),
      `--selfcheck` PASS, gate ALL CHECKS OK (2026-12-23)
- [x] `match`: review-round fixes for match/continuation state and
      runner cancel hygiene — every UI `MovePlayed` pushes its pre-move
      FEN onto `fen_stack` so `fen_stack.len() == history.len()` always
      holds (Undo stays disabled in match-like modes; after switching to
      a human mode it matches `history.len() - 1`); stale match
      records/progress/traces/handover clear on `reset_board`,
      `load_fen`, `load_named_inner` and at the top of
      `start_single_or_continue`; continuation provenance
      `match_handover` emits `[Event "SimpleChess handover"]` and manual
      PGN emits `[SetUp "1"]`/`[FEN "..."]` for custom `game_start_fen`;
      the runner stops book plies and ignores post-cancel faults/output
      without forfeiting; resolves the `Tournament` vs continuation
      separation row; update PLAN §6.6 — done in 0.13.0.0: Verified:
      new tests `undo_after_continuation_matches_history`,
      `reset_and_load_clear_stale_match_records`,
      `pgn_emits_setup_and_fen_for_custom_start`,
      `pgn_labels_continuation_as_handover`,
      `cancel_during_game_started_aborts_without_moves`; suite green
      (284 passed, release, 0 warnings, three consecutive runs),
      `--selfcheck` PASS, gate OK `version=0.13.0.280` (2026-12-23)
- [x] `engine`: tagged engine-thread failure events and console
      transport — `EngineEvent::SearchFailed { request_id, message }`
      and `EngineEvent::MatchFailed { match_id, message }` replace
      `Failed(String)` (stale/cancelled failures never pop error
      dialogs; the UI clears only the matching pending slot or stops
      only the current runner); console `play` / `startmatch` /
      `starttournament` clean semantics (`play` = Play transport,
      `startmatch` = fresh single game from startpos, `starttournament`
      = fresh Tournament series) in `ConsoleHost` + `app.rs`; docs
      `PLAN.md` §4.2/§5.1 and `AGENTS.md` §Error dialogs/§Feedback port
      — done in 0.13.0.0: Verified: new tests
      `stale_match_failed_does_not_stop_new_match`,
      `stale_search_failure_is_ignored_without_dialog`,
      `search_failure_is_tagged_and_stale_failure_suppressed`;
      `EngineEvent::Failed` references gone from src/PLAN/AGENTS; suite
      green (284 passed, release, 0 warnings, three consecutive runs),
      `--selfcheck` PASS, gate OK `version=0.13.0.280` (2026-12-23)
- [x] `engine`: review-fix pass for cancellation concurrency, en
      passant destination tint, square cache and CHANGELOG structure:
      per-command write-once cancel tokens (`EngineCmd::Search(SearchRequest,
      Arc<AtomicBool>)`, `StartMatch(MatchRequest, Arc<AtomicBool>)`)
      replace the shared `engine_cancel` flag; `EngineEvent::EngineFault`
      carries `request_id` and the UI ignores stale faults while
      clearing only the matching pending slot; `Failed` cancels tokens
      and stops any runner; cancelled/superseded searches emit no
      `Done`/`EngineFault`; en passant captures of a double-pushed pawn
      turn its destination yellow (safe when the capturer is pinned);
      `squares`/destination tints rebuild only when the signature
      changes (FEN, raw EP target, selection, targets, last move, flip,
      view ply, `move_colors`, `show_hints`, hanging squares);
      restored the `## v0.12.0.0 — 2026-12-22` heading above released
      entries; updated PLAN §4.2/§5.1/§6.4 — done in 0.13.0.0:
      Verified: new tests
      `cancelled_queued_search_is_skipped_and_thread_moves_on`,
      `pre_cancelled_match_does_not_run_or_block_following_search`,
      `search_cancel_tokens_are_per_request_not_shared`,
      `stale_engine_fault_ignores_newer_pending_and_other_kind`,
      `double_pushed_pawn_is_yellow_when_en_passant_can_capture_it`,
      `destination_tints_partition_legal_and_pseudo_legal`,
      `square_bg_tints_and_legacy_target`, and board queenside/black
      castling, castling-in-check and black double-push tests; suite
      green (276 passed, release, 0 warnings, three consecutive runs),
      `--selfcheck` PASS, gate OK (2026-12-23)
- [x] `match`: Tournament mode + Play continuation (owner-approved
      2026-12-23): new `Tournament` mode (radio/menu index 4 after the
      existing four modes, settings code `"tournament"`, fresh launch
      starts in VsEngine) is the multi-game series mode (Games selector,
      alternating colors, standings, cumulative score-by-game chart,
      Speed buttons, Budget controls, White/Black engine selectors, Play
      starts a fresh series from startpos or resumes a paused one, Pause,
      and the Stop button only here); `Engine vs Engine` becomes the
      single-game mode on the shared board: Play when idle starts one
      fresh game from startpos at startpos or a terminal position, or
      continues the current game from the current board/turn preserving
      the existing move list when a continuable position exists (engines
      come from the White/Black match selectors, `GameStarted` keeps the
      history on continuation), resuming a paused live runner when
      paused; Stop is removed from every non-Tournament mode
      (`stop_enabled` only in Tournament, slint renders it only for
      mode 4); Play is enabled in every mode unless a background-frozen
      runner owns the board or a match runs unpaused, and pressing Play
      from VsEngine/Analysis/TwoPlayers switches to Engine vs Engine and
      runs the single-game/continue logic; console `mode tournament`
      added; `match_pgn` emits `[SetUp "1"]` /
      `[FEN "..."]` and correct move numbers for non-startpos records
      — done in 0.13.0.0: Verified: `Mode::Tournament` + `is_match_like`,
      settings `Mode: "tournament"` whitelist + test, `app.mode_tournament`
      l10n row/KEYS + `tip.play` in five languages, `UiState` runner
      launch helpers (`send_match_request`/`start_tournament`/
      `start_single_or_continue`/`trigger_play`) with `match_owner_mode`
      and `preserve_history_for_next_game`, `GameStarted` continuation
      keeps board/history, slint Stop only at `mode == 4` plus
      Tournament Games/standings/score-chart/selector blocks, mode index
      4; new tests `play_is_enabled_when_idle_and_no_background_runner`,
      `play_in_engine_match_continues_current_game_preserving_history`,
      `play_in_engine_match_at_startpos_starts_one_fresh_game`,
      `play_on_terminal_board_starts_fresh_single_game`,
      `play_from_human_modes_switches_to_engine_match_and_continues`,
      `play_in_tournament_starts_fresh_series_from_startpos`,
      `tournament_mode_index_is_4_and_old_indices_unchanged`,
      `pgn_numbers_moves_from_custom_start_fen`; suite green
      (266 passed, release, 0 warnings, run twice), `--selfcheck` PASS,
      gate OK `version=0.13.0.280` (2026-12-23), GUI check 2026-12-23
      (isolated profile, Italian UI, SimpleChess v0.13): human moves
      e4 e5 Nf3 d6 in Two players -> play (same trigger as Play button)
      switched to Engine vs Engine and continued from that exact
      position (`games=1`, move list kept the human plies and appended
      engine moves `b1c3 b8c6 d2d4`); switching back to Two players
      stopped the single-game runner (board not frozen) and Undo popped
      the last engine move restoring the exact prior board FEN and side
      to move; clicking the on-screen Play icon in Engine vs Engine
      started a single game and its command bar showed Play + Pause
      with no Stop button; Tournament mode showed Games=4 series
      controls, standings, score-by-game chart and the red Stop button
      ("Ferma"), and clicking Stop on screen stopped the running series
      immediately (`running=false`, board no longer advancing);
      Destination colors also live-checked earlier (pinned rook e2: e8
      green, e3-e7 yellow, rank-2 sideways squares red, View menu
      checkmark persisted MoveColors false and restored legacy target
      tint when toggled off).
- [x] `ui`: Destination colors option in the View menu (owner-approved
      2026-12-23): when a human selects a piece of the side to move,
      legal destinations are tinted green (safe) or yellow (a legal
      opponent reply can capture the moved piece there), and
      pseudo-legal squares excluded only because own king would remain
      or land in check are tinted red (pins, check evasion, king into
      attack, castling through/out of check, illegal en passant pin);
      all other squares keep the normal background and the last-move
      highlight; `View -> Destination colors` is checkable, default on,
      persisted as `MoveColors`; off restores the previous plain target
      tint exactly — done in 0.13.0.0: Verified:
      `Board::pseudo_legal_from` + 8 board tests,
      `analysis::destination_tints`/`DestTint` + 3 tests, `MoveColors`
      settings roundtrip/default tests, `view.move_colors` in all five
      languages and About sentence, Slint View menu item + handler;
      suite green
      (259 passed, release, 0 warnings), `--selfcheck` PASS, gate OK
      (2026-12-23)
- [x] `ui`: Analysis mode always runs analysis regardless of
      `View -> Automatic analysis`, and stale `Engine thinking` state
      clears whenever a mode/position change or disabling automatic
      analysis leaves no active search for the current position
      (owner-approved fix 2026-12-22) — done: Verified:
      `after_position_change` starts analysis in Analysis mode
      unconditionally, `clear_thinking` resets engine/nodes/max
      depth/timer/book flag from `cancel_searches`/`reset_board`,
      `set_mode`/`apply_user_move` discard leftovers, `start_search`
      resets counters, toggle-off and finished-search refresh updated,
      `src/main.rs` selfcheck default-engine assert aligned to
      `qwen4sc`; new tests
      `analysis_mode_always_searches_regardless_of_analysis_toggle`,
      `mode_and_position_changes_clear_stale_thinking_state`; suite
      green (248 passed, release, 0 warnings), `--selfcheck` PASS,
      gate OK (2026-12-22)
- [x] `ui`: green/yellow arrow shafts misaligned with arrowhead
      centers on horizontal moves (owner report 2026-12-22) — root
      cause: Slint Path fit subtracts stroke-width from the target box
      and offsets by half, so stroked shafts mapped differently from
      fill-only heads; fixed by growing stroked Paths by one stroke
      width and offsetting x/y by -half stroke (heads stroke-width:
      0px) in `src/ui/simplechess.slint`; done: Verified: live
      horizontal hint pixel check shaft/head centers aligned (854.0 vs
      854.5), suite green (246 passed, release, 0 warnings), gate OK
      (2026-12-22)
- [x] `ui`: review and reorganize the About dialog (owner request
      2026-12-22: too confusing) — done: Verified: AboutWindow header
      (SimpleChess vX.Y, tagline, build/GPL/offline line, turquoise
      rule) + scroll body with Controls and Engines grouped by
      Multi-core / Single-core headings, one bullet line per engine
      (`Name version [id] — description`); l10n keys about.tagline,
      about.version, about.controls, about.singlecore added, shortcuts
      text expanded; test `about_text_groups_controls_and_engines_by_core_mode`;
      suite green (246 passed, release, 0 warnings), gate OK (2026-12-22)
- [x] `ui`: remove the legacy egui/eframe fallback window (owner
      request 2026-12-22: Slint only) — done: Verified: deleted
      `--egui`/`run_gui`/`window_icon` from `main.rs` and the egui
      `App` + rendering/tests from `src/app.rs` (now UI-free shared
      helpers only); removed `eframe` and `muda` direct deps from
      `Cargo.toml` and pruned `Cargo.lock`; removed `pieces::decode_rgba`
      and unused `EngineEvent::{Info,Done}.engine_id`; docs updated;
      suite green (244 passed, release, 0 warnings), `--selfcheck`
      PASS, gate OK (2026-12-22)
- [x] `ui`: separate the right-column sections with a turquoise
      horizontal rule (owner request 2026-12-22) — done: Verified:
      Slint `TurquoiseDivider` component (#2ec6b6, 2px) between header
      controls (score, analysis/multicore, match/budget) and trailing
      after every scroll section (standings/opening/material/coach/
      thinking/match); egui `turquoise_divider()` helper mirrors the
      same lines in the side panel; suite green (278 passed, release,
      0 warnings), gate OK (2026-12-22)
- [x] `ui`: board arrows were stubby and stopped short of square centers
      (owner report 2026-12-22: head did not look like a point,
      alignment to squares off) — done: Verified: Slint and egui
      `arrow_commands`/`draw_arrow` now anchor tail and head tip exactly
      on the two square centers, stop the shaft at the base of a
      sharper 0.36x0.28-cell head (no stroke blunting the point), and
      Slint arrow Paths use `fit: ImageFit.fill`; unit test
      `arrows_anchor_square_centers_and_end_shaft_at_head_base` covers
      normal/flipped; suite green (278 passed, release, 0 warnings),
      live screenshot check OK (2026-12-22)
- [x] `audit`: rewrite README around the repo purpose (environment to
      compare AIs), explain how to do it, refresh screenshot with a
      mid-game Engine vs Engine capture (owner request 2026-12-22) —
      done: Verified: README sections purpose / how to compare /
      engines / build / CLI / feedback updated; new screenshot
      `screenshots/main-window.png` (1320x1120, Game 2 of 2 in
      progress with standings, thinking, moves list, multi-core
      filter); docs-only (2026-12-22)
- [x] `ui`: move the match standings first in Engine vs Engine mode
      (owner request 2026-12-22: they change little between games) —
      done: Verified: Slint scroll panel and egui side panel render the
      standings block at the top before opening/material/coach/thinking
      (old block removed from the match section); suite green (277
      passed, release, 0 warnings), gate OK (2026-12-22)
- [x] `engines`: remove `orion`, `deepseek1214`, `deepseek1214sc` and
      all Spark engines (`spark`, `sparksc`) (owner request
      2026-12-22) — done: Verified: five module files deleted,
      `multicore/`/`singlecore/` mod entries and registry
      `all_engines()`/`create_engine()`/twin test updated, four l10n
      `desc` rows removed, README/PLAN/AGENTS lists updated; suite
      green (277 passed, release, 0 warnings), `--selfcheck` PASS,
      gate OK (2026-12-22)
- [x] `engines`: check and register the delivered new engine
      DeepSeek V4.1 Flash 1214 pair (`deepseekv41flash1214` multicore +
      `deepseekv41flash1214sc` single-core, v0.1.0) — done: Verified:
      naming/metadata follow the spec, modules registered +
      `all_engines()`/`create_engine()` + twin-name test, l10n rows
      added, docs updated; suite green (326 passed, release, 0
      warnings), `--selfcheck` PASS, `--diag` matches between variants
      (startpos 5706 nodes +0.42, kiwipete 863813 nodes +0.20), 2-game
      depth-1 match completed cleanly, gate OK (2026-12-22). Rides
      unreleased 0.12.0.0
- [x] `engines`: remove the old `deepseek` single-core engine (owner
      request 2026-12-22, to be reimplemented) — done: Verified:
      `src/engines/singlecore/deepseek.rs` deleted, module/registry
      entries removed, `engine.deepseek.desc` removed from `l10n.rs`,
      README/PLAN/AGENTS engine lists updated (DeepSeek 1214 pair
      untouched); suite green (298 passed, release, 0 warnings),
      `--selfcheck` PASS, gate OK (2026-12-22)
- [x] `ui`: multi-core filter checkbox (dropdowns/menus list only
      engines of the chosen core mode), move the moves/history section
      to the bottom of the right panel, remove the engine catalogue
      section (owner request 2026-12-22) — done: Verified:
      `Settings.multicore` persisted as `Multicore` (default true),
      `engines::engines_for_mode`/`normalize_engine_id`,
      `App::set_multicore`/`UiState::set_multicore` normalize selections
      to qwen4/qwen4sc; default match pair now qwen4 vs glimmer (both
      multi-core); Slint `CheckOption` + egui checkbox with tooltip;
      history moved after match/FEN in both UIs, engines panel and
      `engines-text`/heading removed; l10n `app.multicore` +
      `tip.multicore`; tests added; suite green (308 passed, release,
      0 warnings), gate OK (2026-12-22)
- [x] `engines`: register the delivered Muse Ember 1.1 engine pair
      (`museember11` multicore + `museember11sc` single-core, both
      v0.1.0, files `src/engines/{multicore/museember11,singlecore/museember11sc}.rs`)
      — done: Verified: modules + `all_engines()`/`create_engine()`
      entries, l10n `engine.museember11.desc` and
      `engine.museember11sc.desc` (5 languages), twin-name test covers
      the pair, docs updated; suite green (306 passed, release, 0
      warnings), `--selfcheck` PASS, `--diag` depth 3 museember11
      startpos 6190 nodes 3 ms +0.58 / kiwipete 637812 nodes 528 ms
      +1.07, museember11sc startpos 6 ms / kiwipete 1587 ms, gate OK
      (2026-12-22). Rides unreleased 0.12.0.0
- [x] `engines`: remove the Ember engine (owner request 2026-12-22) —
      done: Verified: `src/engines/singlecore/ember.rs` deleted,
      `singlecore/mod.rs` + `engines/mod.rs` entries removed,
      `engine.ember.desc` removed from `l10n.rs`, default engine and
      fallbacks switched to `qwen4` (settings/app/slint_ui/main),
      `AlphaBetaEngine`/`EngineConfig` baseline gated `cfg(test)`,
      tests/docs updated; suite green (282 passed, release, 0
      warnings), `--selfcheck` PASS, `--diag` has no ember, gate OK
      (2026-12-22)
- [x] `engines`: engine name/id/author/struct/file names must be
      derived from the name of the AI model writing the engine (owner
      request 2026-12-22) — done: Verified: `ENGINE_SPEC.md` header
      derivation table + §2.1/§6, `AGENTS.md` engine rule and
      `PLAN.md` §5.9 aligned (examples: Qwen4 Basalt →
      `qwen4basalt` / `Qwen4 Basalt` / `Qwen4Basalt`); docs-only
      change, no code touched (2026-12-22)
- [x] `engines`: specs require two versions per engine, one
      single-core and one multi-core (owner request 2026-12-22) —
      done: Verified: `ENGINE_SPEC.md` header/§0/§1/§2.1/§3.11/§4/§5/
      §6/§7 now name both mandatory deliverables
      (`multicore/<id>.rs` + `singlecore/<id>sc.rs`) with identical
      rankings and two l10n/registry entries; `AGENTS.md` and
      `PLAN.md` engine rules/checklists aligned; docs-only change, no
      code touched (2026-12-22)
- [x] `engines`: glimmer/glimmersc deadline handling (owner report
      2026-12-20: 250 ms budget not respected; CLI matches hung on
      the first searched ply) — root causes: the depth-1 fallback
      redid a full quiescence search with a far-future deadline,
      and `AbortCheck::tick` was not sticky (after the deadline it
      still returned `false` 1023 times out of 1024, so negamax
      kept searching nearly unchecked); both fixed (bounded
      static-eval fallback, deadline-aware depth-0, sticky abort),
      engines bumped to 0.1.2; sub-second budgets render as
      fractional seconds (`250` → `0.25s`) — done: Verified:
      `budget_250ms_measurement` passes in 0.5 s (was hanging
      >27 min), CLI `--match glimmersc random --time-ms 250`
      finishes 12 plies in ~1 s with `[Budget "time 0.25s per
      move"]`, suite green (265 passed, release, 0 warnings),
      gate OK (2026-12-20)
- [x] `audit`: unify the duplicated egui/Slint app logic (follow-up
      from the 2026-12-20 audit fixes) — done: Verified: single
      shared copies now live in `src/app.rs` (`games_dir`,
      `snapshot_path`, `list_game_files`, `static_engine_id`,
      `fmt_half`, plus the earlier `feedback` port-spec/stdin
      helpers, `board::ascii`, `saved_plies` and
      `settings::write_atomic`); console dispatch unified behind
      the `ConsoleHost` trait (`execute_console_shared`, both UIs
      delegate — Slint's match-running guard on the `startmatch`
      reply now applies to egui too) and snapshot rendering unified
      (`SnapshotData` + `build_snapshot_json` +
      `state_signature_of`, each UI only sources data from its own
      state) and Slint now searches/matches on the shared engine
      thread (`run_engine_thread` + `EngineCmd`/`EngineEvent`
      translation in `poll`, `blocking_search` and the ad-hoc
      search/match threads deleted; engine faults surface through
      the same dialog/forfeit path as egui); suite green (264
      passed, release, 0 warnings;
      `budget_250ms_measurement` skipped as before), gate OK
      (2026-12-20). The App/UiState structs themselves stay per-UI
      (toolkit-specific fields and caches); merging them into one
      shared state struct remains possible future work — the
      pending-search models also differ (egui booleans + last
      request ids vs Slint `PendingSearch` slots with progress
      snapshots), so a merge means picking one pending model and
      reworking both UIs' event handling
- [x] `audit`: fix whole-repo audit findings (owner request
      2026-12-20) — done: Verified: intermediate tests inserted and
      passing (`overlong_line_is_discarded_not_split`,
      `port_spec_bare_number_binds_localhost_only`,
      `cleanup_tmp_files_removes_only_tmp_leftovers`,
      `literal_tr_keys_exist_in_table`, `saved_plies_counts_history_moves`,
      `none_evaluator_skips_evaluation_searches`,
      `match_cli_ranges_reject_huge_values`, conformance loop now
      calls `validate_ranked`), full suite 264 passed 0 failed
      (release, 0 warnings; `budget_250ms_measurement` skipped — a
      pre-existing test from another session spinning >27 min at
      100% CPU), `tools/check_release.py` ALL CHECKS OK
      (2026-12-20). Shared helpers extracted to `feedback.rs`
      (port spec, stdin console), `board::ascii`, `saved_plies`,
      `settings::write_atomic`; full UI unification remains as the
      follow-up row above
- [x] `engines`: single-core variant of Glimmer (`glimmersc`,
      `src/engines/singlecore/glimmer.rs`, owner request 2026-12-20:
      "implementa anche l'engine single core") — sequential root search
      polling deadline/cancel, same search/eval as `glimmer` 0.1.1
      (incl. stale-PV fix), registered next to `glimmer` with its own
      `engine.glimmersc.desc`; no version bump (rides unreleased
      0.12.0.0) — done: Verified: 11 in-module tests, suite 256 passed
      (release, 0 warnings; 1 pre-existing unrelated failure
      `app::tests::board_side_labels_follow_mode_color_and_flip`),
      `--selfcheck` PASS (glimmersc mate/free queen/1 ms deadline),
      gate OK (2026-12-20)
- [x] `audit`: remove obsolete or useless documentation (owner request
      2026-12-20) — done: Verified: `TODO.md` 1427→371 lines (77
      released-history blocks + the `## Done` section pruned; history
      lives in `CHANGELOG.md`/git, 0.12-cycle rows kept), `PLAN.md`
      1680→1522 lines (§0 prompt, §2 dependency snapshot, §5.9 engine
      table, §8 milestone lists, §10 rules trimmed; section numbering
      kept), `AGENTS.md` stale `analysis.rs`/window-bounds items and
      the per-version stamp history trimmed, `QUESTIONS.md` 55→25
      lines (open questions only), `README.md` stale facts fixed and
      engine table completed in registry order; suite green (246
      passed, release, 0 warnings), `tools/check_release.py` ALL
      CHECKS OK (2026-12-20)
- [x] `ui`: add 128 to the match length presets (owner request
      2026-12-20: "aggiunti 128 partite per il torneo") —
      `MATCH_GAME_PRESETS` 2/4/8/16/32/64 → 2/4/8/16/32/64/128 in both
      UIs (shared const), update the preset test — done: Verified:
      preset test updated, suite green (246 passed, release, 0
      warnings), gate OK (2026-12-20). Applies from the next launch
- [x] `engines`: glimmer illegal PV on stalemate child (owner report
      2026-12-20, match qwen4mxfp8sc vs glimmer game 1: "illegal PV
      move 'd6e6' after 'b3f7'") — root cause: `Worker::pv` was not
      cleared at negamax/quiescence entry, so a terminal/stalemate
      child kept the previous root line's reply in its PV (reproduced
      at FEN `8/1p6/3K4/p3n3/P2kP1p1/1q6/8/8 b - - 3 51`, rank 36
      b3f7 PV `[b3f7, d6e6]`); fixed by clearing `pv[ply]` on entry,
      regression test `stalemate_child_has_no_stale_pv`, engine bumped
      to 0.1.1 — done: Verified: suite green (246 passed, release,
      0 warnings), `--selfcheck` PASS, gate OK, repro PV now `[b3f7]`
      (2026-12-20). Applies from the next launch
- [x] `engines`: register the delivered multi-core engine `glimmer`
      (Glimmer 0.1.0, `src/engines/multicore/glimmer.rs`) — done:
      Verified: `multicore::glimmer` module + `all_engines()`/
      `create_engine()` entries, l10n `engine.glimmer.desc` (5
      languages), docs tables updated; suite green (245 passed,
      release, 0 warnings), `--selfcheck` PASS (glimmer mate/free
      queen/1 ms deadline), `--diag` depth 3 startpos 5156 nodes 3 ms
      best b1c3 +0.54 / kiwipete 1002509 nodes 1412 ms best e2a6
      +0.79, gate OK (2026-12-20). Rides unreleased 0.12.0.0
- [x] `engines`: `ENGINE_SPEC.md` makes a careful positional
      evaluation fundamental and requires web research by the author
      AI (owner request 2026-12-20) — §0 allows and mandates research
      outside the repo, §1 evaluation quality is first-class, §5 says
      a material-only evaluation does not conform and that the spec
      deliberately lists no techniques (finding and implementing them
      is the studied work), §7 session prompt asks for the report of
      what was found and how it was implemented/tested — done:
      Verified: doc-only change, `tools/check_release.py` OK
      (2026-12-20)
- [x] `ui`: 250 ms time budget preset (owner request 2026-12-20) —
      `MATCH_TIME_PRESETS_MS` gains 250 (250ms/0.5s/1s/2s/4s/8s/16s),
      shared by the Slint header/match combos and the egui panels via
      `format_time_budget` (250 is not a whole tenth, so it labels as
      `250ms`); no version bump (rides unreleased 0.12.0.0) — done:
      Verified: presets assert extended to 7 values + existing 250ms
      label assert, suite green (235 passed, release, 0 warnings with
      `LANG=C`; under the shell's `it_IT.UTF-8` one unrelated l10n test
      expects English and fails), `--selfcheck` PASS (2026-12-20).
      Applies from the next launch
- [x] `engines`: new single-core engine `qwen4mxfp8sc` — display name
      "Qwen4-MXFP8" (owner request 2026-12-18), independent blind
      implementation from `ENGINE_SPEC.md`: single-threaded iterative
      deepening negamax + quiescence + killer/history ordering +
      late-move reduction, rich tapered positional evaluation (PSTs,
      pawn structure, passed pawns, bishop pair/bad bishop, rook
      files/7th, knight outposts, king shelter, mobility, space,
      pawn threats, tempo); registered in `engines/mod.rs` + l10n
      (5 languages) — done in 0.12.0.0 (in development): Verified:
      10 in-module §4 conformance tests, suite green (234 passed,
      release, 0 warnings), `--selfcheck` PASS (engine PASSes mate,
      free queen, deadline), `--diag` depth 3: startpos 6856 nodes
      14 ms, kiwipete 175742 nodes 767 ms best e2a6 +0.57, gate OK
      (2026-12-18). Note: `singlecore/qwen4.rs` was missing from the
      working tree (folder untracked mid-rename); restored byte-for-
      byte from `git show HEAD:src/engines/qwen4sc.rs` and finished
      the in-flight rename there (display name `Qwen4 SC` → `Qwen4`
      + its info test), per the completed drop-`sc` row below.
- [x] `engines`: drop `sc` from single-core file names (owner
      request 2026-12-18) — `singlecore/qwen4sc.rs` → `qwen4.rs`,
      `sparksc.rs` → `spark.rs`, `deepseek1214sc.rs` →
      `deepseek1214.rs` (same base names as their multi-core twins,
      folders/modules tell them apart: `singlecore::qwen4` vs
      `multicore::qwen4`); registry ids stay `…sc` — done:
      Verified: suite green (224 passed, release gnu alt target,
      0 warnings), `--selfcheck` PASS on the rebuilt release
      binary, gate OK (2026-12-18). Applies from the next launch
- [x] `engines`: folder split by core mode + SC suffix dropped from
      UI names (owner request 2026-12-18) — engines moved from flat
      `src/engines/<id>.rs` to `src/engines/multicore/` (qwen4,
      deepseek1214, spark, orion) and `src/engines/singlecore/`
      (ember, qwen4sc, deepseek, deepseek1214sc, argon, sparksc,
      random), each subfolder with its own `mod.rs`; the registry
      in `engines/mod.rs` re-exports both. Single-core twin names
      lose the ` SC` suffix (`Qwen4`, `Spark`, `DeepSeek 1214`) so
      the ⚡ marker alone tells them apart; registry ids unchanged
      (`qwen4sc`/`sparksc`/`deepseek1214sc` stable for
      settings/CLI/PGN). Intent recorded first in PLAN.md/AGENTS.md
      layout + ENGINE_SPEC.md delivery path; README row updated.
      No version bump (rides unreleased 0.12.0.0) — done: Verified:
      new `display_names_mark_only_multicore` registry test (no
      name keeps ` SC`, ⚡ iff `multicore`, twin base names equal),
      suite green (224 passed, release gnu alt target, 0 warnings —
      one stray `mut` in deepseek1214's tmp debug test removed),
      `--selfcheck` PASS on the rebuilt release binary, gate OK,
      `--diag` nodes/scores unchanged per id; test-instance
      screenshot shows `Qwen4 ⚡ 0.2.0` beside plain `Qwen4 0.1.1`,
      same for DeepSeek 1214 and Spark, no `SC` anywhere
      (2026-12-18). Applies from the next launch
- [x] `ui`: fixed bottom charts bar, resizable board row
      (owner request 2026-12-16) — Slint bottom-row charts grew
      with extra window height while the board row stayed
      fixed around the 512px board; now the bottom charts bar is
      a constant 134px (20px title + 4px + 110px plot) and the
      board row takes the remaining window height with the board
      scaling square to fit (`board_size_for` in Rust from the
      live client size, clamped 250px..window width minus the
      320px panel minimum, 60px reserved while the promotion
      picker is shown; labels, eval bar, squares, pieces,
      coordinates, arrow strokes and click mapping via the
      TouchArea width scale along; panel scroll content
      top-aligned so the taller row doesn't stretch widgets)
      — done: Verified: new `board_size_tracks_window_and_fixed_charts`
      and extended `square_idx_at_bounds` tests, suite green
      (222 passed, alt target, 0 warnings), `--selfcheck` PASS,
      gate OK; test-instance screenshots pixel-measured: client
      1240x798 -> 476px board, client 1240x1238 -> 824px board
      (panel-minimum cap), chart boxes stay 110px high (rows
      1169..1278) at 1216 and min window 900x640 -> 318px board
      with both charts fixed (2026-12-16). Applies from the next
      launch
- [x] `engines`: DeepSeek 1214 positional engines — multi-core
      `deepseek1214` and single-core `deepseek1214sc` (owner request
      2026-12-16), independent implementation from `ENGINE_SPEC.md`:
      tapered positional evaluation (piece-square tables, pawn
      structure, bishop pair/bad bishop, rook files, knight outposts,
      king safety, mobility, space, tempo), negamax alpha-beta +
      quiescence + killer/history ordering; deterministic full-window
      root split with fresh per-root state (identical ranking and PVs
      for any worker count) and a sequential SC derivation — done in
      0.12.0.0: Verified: 19 module tests (all §4 conformance
      positions, legal complete ranking and PVs, worker-count
      determinism, 50 ms depth-1 and 1 ms promptness), full suite 221
      passed debug + release, 0 warnings, `--selfcheck` PASS, gate OK,
      `--diag` depth 3: deepseek1214 startpos 6608 nodes 3 ms /
      kiwipete 368365 nodes 150 ms, deepseek1214sc startpos 6608
      nodes 4 ms / kiwipete 368365 nodes 641 ms (2026-12-16)
- [x] `match`: tournament mode stays distinct from continuing
      a game in which one side was human (owner statement
      2026-12-15) — a tournament series (engines only, clean
      start positions, its own mode/entry point) must never be
      conflated with handing over to the engines mid-game a
      position/history where one side was played by a human:
      different provenance, start FEN, move history and
      labelling, to be kept separate in mode selection, runner
      and PGN/event records — done in 0.13.0.0 (owner-approved
      2026-12-23): the dedicated `Tournament` series mode is engines
      only with its own fresh startpos series, Games selector,
      standings, cumulative score chart, Stop UI and
      `start_tournament` runner entry, separated from `Engine vs
      Engine` single-game handover/continuation
      (`start_single_or_continue` with `games = 1`, keeps the
      position and prior history, `match_handover` provenance);
      the manual PGN labels a continuation
      `[Event "SimpleChess handover"]` and emits `[SetUp "1"]` /
      `[FEN "..."]` for non-startpos games; Verified: tests
      `play_in_tournament_starts_fresh_series_from_startpos`,
      `play_in_engine_match_continues_current_game_preserving_history`,
      `pgn_labels_continuation_as_handover`,
      `pgn_emits_setup_and_fen_for_custom_start`,
      `reset_and_load_clear_stale_match_records`,
      `pgn_numbers_moves_from_custom_start_fen` (2026-12-23)
- [x] `ui`: 0.5s budget preset (owner request 2026-12-14) —
      `MATCH_TIME_PRESETS_MS` gains 500 (0.5s/1s/2s/4s/8s/16s);
      new shared `format_time_budget` (whole seconds `2s`,
      tenths `0.5s`/`1.5s`, other values exact ms) now used by
      the Slint combo, the egui panel buttons and
      `MatchBudget::label()` — done: Verified: presets assert
      extended (6 values) + label asserts for 0.5s/1.5s/250ms,
      suite green (202 passed, alt target, 0 warnings),
      `--selfcheck` PASS, gate OK (2026-12-14). Applies from
      the next launch
- [x] `match`: report the move before the evaluation search
      (owner request 2026-12-14: "non aspettare di analizzare
      la posizione, fai prima la mossa e aggiorna la
      scacchiera") — `run_match` ran the designated evaluator
      search on the post-move position BEFORE emitting
      `MovePlayed`, so the board lagged by a full evaluation
      search every ply (seconds at Time budgets); now
      `MovePlayed` is emitted first (mover's score,
      provisional), then the evaluator search, then
      `MatchProgress::MoveEvaluated` carries the designated
      score: UI plays the move immediately, eval bar/chart/
      material trace update on the evaluated event (both UIs);
      played moves and book plies unchanged — done: Verified:
      new `move_reported_before_its_evaluation` runner test
      (played-before-evaluated ordering + 1:1 pairing with an
      outside evaluator), trace tests updated to the new event
      flow, suite green (202 passed, alt target, 0 warnings),
      `--selfcheck` PASS, gate OK; live state polling during a
      match with outside evaluator spark shows history already
      advanced while the evaluator is still thinking
      (2026-12-14). Applies from the next launch
- [x] `ui`: yellow arrow vanishes around the opponent's move
      (owner report 2026-12-14, third round: "continua a sparire,
      ma solo poco prima della mossa"; owner hypothesis:
      analysis engine interference — checked live with
      timestamped state polling: the analysis search does NOT
      clear the opponent arrow (arrow-off coincides with the
      move being played), but a ~140 ms arrow-less gap follows
      every opponent move until the next analysis publishes
      depth 1, and sub-10 ms Depth-2 thinks never render at all)
      — persist the opponent's just-played move as the dashed
      arrow until the next ranking supersedes it (live opponent
      top > current analysis ranking > just-played, legality
      not required for the just-played squares), cleared on
      opponent relaunch / position resets; in matches it sits
      under the solid green last-move arrow (invisible overlap)
      — done: Verified: just-played cases added to both arrow
      predicate tests, suite green (201 passed, alt target,
      0 warnings), `--selfcheck` PASS, gate OK; live: snapshot
      `arrow: "b4-c3"` after the opponent move with no search
      pending + screenshot shows the dashed arrow persisting
      on the just-played move (2026-12-14). Applies from the
      next launch
- [x] `ui`: yellow thinking arrow still sometimes missing
      (owner report 2026-12-14, after the finished-search fix)
      — remaining gap was sampling: the Slint Timer polled
      every 50 ms (egui repaint_after likewise), so
      opponent/match searches shorter than that (Depth-2
      opening thinks are a few ms; castling decisions included)
      started and finished between polls and the arrow was
      never rendered. Both pollers now run at 10 ms while
      searching — done: Verified: suite green (201 passed, alt
      target, 0 warnings), `--selfcheck` PASS, gate OK; live
      measurement (qwen4 Depth-2 Kiwipete opponent think ≈100 ms
      load→played, previously sub-sample at 50 ms for faster
      engines) and test-instance frames showing the yellow
      dashed analysis arrow (Bxc3) (2026-12-14). Note: thinks
      shorter than ~10 ms (Depth-2 opening moves) still last
      only that long — the arrow exists for the think's
      duration only; Time budgets/deeper settings show it
      throughout. Applies from the next launch
- [x] `ui`: yellow thinking arrow missing when the search
      finishes fast — castling repro (owner report 2026-12-14:
      "ogni tanto la linea gialla non appare, controlla
      l'arrocco") — root cause found live: on a mate-in-1
      castling position (analysis rank-1 `e1g1`) the yellow
      arrow was absent because the analysis branch required
      `analysis_pending`, and the search had already finished
      (mate early-exit clears the pending slot); fast opening
      searches (castling decisions) hit the same gate. Fix:
      the arrow follows the latest ranking for the shown
      position (pending or just finished; candidates are
      cleared on position changes and the legality guard hides
      stale leftovers), opponent live-progress branch unchanged
      — done: Verified: finished-search + `e1g1` castling cases
      added to both arrow predicate tests, suite green (201
      passed, alt target, 0 warnings), `--selfcheck` PASS, gate
      OK; live repro before fix (spark analysis, castling mate
      FEN: rank-1 `e1g1`, running=false, arrow absent) and after
      fix (same position/state: dashed yellow e1→g1 visible)
      (2026-12-14). Applies from the next launch
- [x] `ui`: time budgets in seconds + 16s preset (owner request
      2026-12-14) — `MATCH_TIME_PRESETS_MS` gains 16000
      (1s/2s/4s/8s/16s, shared by both UIs); Slint header budget
      combo now formats whole seconds (`1s`…, mirroring the egui
      panel's existing seconds labels) and `MatchBudget::label()`
      reads `time 16s per move` (non-whole-second `--time-ms`
      values keep exact ms in PGN/log text) — done: Verified:
      presets test extended to the 5 values + label asserts
      (2s/16s whole, 1500ms fractional), suite green (201 passed,
      alt target, 0 warnings), `--selfcheck` PASS, gate OK;
      dropdown click-through not run (mail app foreground on the
      owner's screen during the check — formatting is the same
      mapping the egui panel already ships) (2026-12-14).
      Applies from the next launch
- [x] `ui`: evaluation chart always visible (owner request
      2026-12-14) — Slint chart was gated by
      `show-eval-chart = !trace.is_empty()`, so it popped in only
      after the first recorded evaluation (and never in
      TwoPlayers / analysis-off games); bottom-row evaluation
      chart is now unconditional in every mode from launch (the
      `show-eval-chart` property and its setter are gone; empty
      traces render the axes frame: ±100 labels, zero line, no
      curves/ticks); egui fallback unchanged (its match chart
      frame already shows from match start, human modes keep the
      eval bar only) — done: Verified: new
      `eval_chart_frame_exists_before_first_evaluation` test,
      suite green (201 passed, alt target, 0 warnings),
      `--selfcheck` PASS, gate OK; test-instance screenshot at
      startpos with analysis off (no moves, empty trace) shows
      the titled chart frame with +100/0/-100 axes present
      (2026-12-14). Applies from the next launch
- [x] `ui`: yellow dashed arrow for the thinking engine's first
      move (owner request 2026-12-14) — while a search is pending,
      dashed yellow arrow on the thinking engine's rank-1
      candidate (Slint: opponent live progress top, else analysis
      best, else match progress; egui: opponent Info best stored
      separately from the displayed evaluation, same fallback
      chain), drawn under the solid green Hint/last-move arrow,
      gated by Visual hints + history browsing (Slint), legality
      checked in the shown position — done: Verified: new
      `thinking_arrow_follows_pending_search` (Slint) +
      `thinking_arrow_shows_pending_best_move` (egui) tests,
      suite green (200 passed, alt target, 0 warnings),
      `--selfcheck` PASS, gate OK; test-instance screenshots
      (PrintWindow): Slint Analysis shows dashed Nb1-c3 while
      thinking, Slint match shows green last move + yellow dashed
      thinking arrow together, egui Kiwipete shows dashed
      Bf2-a6 during the search (2026-12-14). Applies from the
      next launch
- [x] `ui`: red material line on the evaluation chart + detailed
      horizontal scale (owner request 2026-12-14) — material
      traces stored point-parallel to the evaluation traces
      (Slint human via replay-padded ply indices, Slint/egui match
      pushed at the same searched moves, cleared/truncated at the
      same sites), one shared cp scale (combined max), red Paths
      with `fit: ImageFit.fill` (default `contain` centered the
      curves in wide charts, misaligning lines/gridlines — same
      fix on the score chart), red `Material ±x.x` legend beside
      the chart title (true unclamped value; geometry clamps),
      numbered x ticks (1-based, nice steps, first/last always)
      with faint vertical gridlines in both UIs — done: Verified:
      new tests `eval_x_ticks_are_nice_and_bounded`,
      `human_material_trace_tracks_eval_plies` (exd4 → -100,
      replay padding), `match_material_trace_tracks_searched_moves_only`,
      egui `eval_trace_tracks_searched_moves_only` extended;
      `cargo test --release` (alt target, gnu) 198 passed
      0 warnings, `--selfcheck` PASS, `tools/check_release.py`
      OK; test-instance screenshots (PrintWindow): match game
      shows red steps at captures vs green eval plunge with tick
      labels 1/6/11/16/21/22 under aligned gridlines, three-queen
      position legend reads `Material +27.0` matching the panel
      (2026-12-14). Applies from the next launch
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
- [ ] `build`: M5 final manual checks only — GUI click-through on a
      desktop session (board/menus/match panel), airplane-mode run
      (network physically off; selfcheck+match), first real Windows
      build/run. Tag `simplechess-v0.3.0.0` + `dist/` artifact already
      cut; gate script green.
- [x] `match`: skip the designated-evaluator re-search when the
      evaluator is one of the two playing engines (owner decision
      2026-12-24: with Analysis engine `auto` or explicitly set to a
      match engine, reuse the mover's score for `MoveEvaluated`; only
      an explicitly selected outside engine still triggers full-budget
      evaluation searches) — evidence: Tournament qwen4 vs
      deepseekv41flash1214 at BudgetTimeMs=8000, log 2026-12-24 g1
      ply11-22: every qwen4 move is followed by an 8 s `evaluated`
      line and the next deepseek move lands 16 s after its previous
      move (8 s eval search + 8 s move search), while deepseek moves
      are followed instantly by `evaluated`; root cause is
      `live_match_eval_engine_id` (auto -> match Black) plus
      `eval_score_after` re-searching at full `time_ms` in
      `src/match.rs`; Windows platform — done in 0.14.0.0 (in
      development): Verified: new test
      `player_eval_engine_skips_evaluation_searches` (zero Analysis
      searches with a player evaluator, searches retained with an
      outside evaluator, identical moves); release `cargo test`
      319 passed, 0 failed; `--selfcheck` PASS (separate scratch
      build; the running GUI binary is untouched until restart)
      (2026-12-24)

