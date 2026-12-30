# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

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
