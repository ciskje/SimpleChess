# QUESTIONS — SimpleChess

Open design questions only. Decided questions live in AGENTS.md
§Deliberate deviations (with rationale); shipped history lives in
CHANGELOG.md and git. This file keeps what is still open (MandelF
habit: documented, never silent).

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
