# QUESTIONS — SimpleChess

Open design questions only. Decided questions live in AGENTS.md
§Deliberate deviations (with rationale); shipped history lives in
CHANGELOG.md and git. This file keeps what is still open (MandelF
habit: documented, never silent).

- **Hint shortcut.** Candidates: `S` key while the board has focus
  (single-key, like MandelF linux-c shortcuts) vs `Cmd/Ctrl+H`.
  `H` risks clashing with Hide conventions on some platforms;
  single `S` is discoverable but types into the FEN field — must be
  ignored while the FEN text field has focus. **Pending owner
  decision.** Until decided, the Game menu shows "Hint" *without*
  a shortcut suffix in both UIs (no keyboard shortcut is bound).

- **How do AI-authored engines land in the tree?** Architecture
  decided: compile-time registry, one module per author under
  `src/engines/multicore/` or `src/engines/singlecore/` (matching
  its `multicore` flag), `ChessEngine` trait contract, per-engine
  versions (PLAN.md §5.9, AGENTS.md §Engine modules). Still open:
  the process when sessions run in parallel on the same tree —
  sequential sessions with the integrator registering (current
  practice, no collisions so far) vs one git branch or worktree
  per engine. **Pending owner confirmation**; formalize only if
  parallel AI sessions actually start colliding.
