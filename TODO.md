# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

- [ ] `build`: M5 final manual checks only — GUI click-through on a
      desktop session (board/menus/match panel), airplane-mode run
      (network physically off; selfcheck+match), first real Windows
      build/run. Tag `simplechess-v0.3.0.0` + `dist/` artifact already
      cut; gate script green.
- [x] `release`: macOS DMG for v0.17.0.416 uploaded to the existing
      GitHub release (was Windows exe only) — done 2026-12-31:
      Verified: `packaging/make_dist.sh` DMG
      `SimpleChess-0.17.0.416-macos-arm64.dmg` (11,581,181 bytes),
      binary FULL=0.17.0.416 and `--selfcheck` PASS run from inside
      the DMG, `hdiutil verify` VALID, `tools/check_release.py`
      ALL CHECKS OK (`version=0.17.0.416`); macOS `cargo test`
      324 passed, 2 failed (see audit row below).
- [x] `build`: macOS DMG `/Applications` link (drag-to-install) —
      done 2026-12-31: Verified: `packaging/make_dist.sh` stages
      `Applications -> /Applications`; rebuilt DMG mounted
      read-only shows the symlink at the root, binary FULL=0.17.0.416,
      `--selfcheck` PASS from inside the DMG, `hdiutil verify`
      VALID, `tools/check_release.py` ALL CHECKS OK
      (`version=0.17.0.416`); asset replaced on the v0.17.0.416
      GitHub release (`--clobber`, 11,581,323 bytes).
- [ ] `audit`: macOS `cargo test` failures (suite verified green on
      Windows) — `height_capped_board_group_is_left_aligned` panics
      in winit (`EventLoop` off the main thread, test harness only)
      and `live_budget_update_applies_from_next_ply_after_resume`
      fails in debug only (passes `--release`) — repro 2026-12-31:
      macos-arm64 `cargo test` 324 passed, 2 failed, 1 ignored.
