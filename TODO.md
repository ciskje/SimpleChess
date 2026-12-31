# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

- [x] `audit`: README contents list + fresh 3D tournament screenshot as hero image (owner request 2026-12-31) — evidence: README top has no contents; caption admits older capture with a deregistered engine pairing — done docs-only post-0.16.0.414 (no version change): Verified: Contents 21/21 anchors resolve, PNG 1296x941 valid with no text metadata, `python tools/check_release.py` ALL CHECKS OK, `git diff --check` clean
- [ ] `build`: M5 final manual checks only — GUI click-through on a
      desktop session (board/menus/match panel), airplane-mode run
      (network physically off; selfcheck+match), first real Windows
      build/run. Tag `simplechess-v0.3.0.0` + `dist/` artifact already
      cut; gate script green.
