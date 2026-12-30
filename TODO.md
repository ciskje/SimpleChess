# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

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
