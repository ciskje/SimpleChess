# QUESTIONS — SimpleChess

Open design questions and recorded investigations. Owner decisions are
marked **decided** with the date; the code follows the decision, this
file keeps the reasoning (MandelF habit: deviations are documented,
never silent).

- **Hint shortcut (menu claim must exist before M3 ships).**
  Candidates: `S` key while the board has focus (single-key, like
  MandelF linux-c shortcuts) vs `Cmd/Ctrl+H`. `H` risks clashing with
  Hide conventions on some platforms; single `S` is discoverable but
  types into the FEN field — must be ignored while the FEN text field
  has focus. **Pending owner decision.** Until decided, the Game menu
  shows "Hint" *without* a shortcut suffix.

- **Localized SAN piece letters?** Italian SAN uses C/A/T/D/R, French
  C/F/T/D/R, German S/L/T/D… v1 keeps universal English SAN + board
  letters (`PNBRQK`) in every UI language (recorded in AGENTS.md
  deviations). Revisit only if the owner plays in a non-Italian UI and
  asks. **Decided for v1** (2026-12-11, AGENTS.md adoption).

- **Iced migration: open decisions for the spike.** Owner request
  2026-12-11; phases and gate in PLAN.md §12. Still to decide at spike
  time: (a) pin which Iced version (latest compatible at spike start,
  then frozen like the other deps); (b) keep the muda native macOS menu
  (toolkit-independent, current plan) vs an Iced-native menu widget;
  (c) fallback rendering on machines without a usable GPU/wgpu driver
  (Iced software path vs staying on egui there). Spike (2026-12-11)
  builds with the tiny-skia CPU renderer only (`iced-spike` feature);
  wgpu remains undecided for the real port. **Pending the macOS gate;
  egui remains the shipped UI until the board-only gate
  passes on macOS arm64 + Windows.**

- **Window bounds persistence?** v1 opens at a fixed 1150×760 and does
  not restore bounds/maximized state (egui plumbing deferred;
  macos-swift made the same call). Add a `TODO.md` row if the owner
  asks. **Pending owner interest, default: no.**

- **How do AI-authored engines land in the tree?** Purpose (2026-12-11):
  engines written by different AIs (e.g. Ember vs Qwen4) must be
  swappable and playable against each other. Architecture decided:
  compile-time registry, `src/engines/<id>.rs` per author, `ChessEngine`
  trait contract, per-engine versions (PLAN.md §5.9, AGENTS.md
  §Engine modules). Still open: (a) process — sequential sessions on
  the same working tree (integrator registers) vs one git branch per
  engine vs parallel worktrees when sessions would collide;
  (b) `qwen4` was first landed as a baseline *config variant*; by
  owner decision (2026-12-11) that implementation was **deleted**
  (source emptied, unregistered) so the engine is genuinely
  Qwen4-authored: Qwen writes it from scratch, blind, per
  `ENGINE_SPEC.md` (isolation rule: no reading other engines'
  implementations), replacing only `qwen4.rs`, keeping id `qwen4`,
  bumping its engine version on changes. **Proposed default: sequential
  sessions, integrator registers; branches only if sessions run in
  parallel. Pending owner confirmation.** Working practice so far
  (2026-12-11): `ember`/`random` (and the since-removed `qwen4`
  variant) landed exactly this way —
  one session per engine file on the same tree, registered centrally —
  with no collisions; formalize or change only if parallel AI sessions
  actually start colliding.
