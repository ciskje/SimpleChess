# TODO.md — change tracker

Every requested change is classified **first** by scope, then appended
here before implementing (see `AGENTS.md` §Change workflow).

Scopes: `engine` / `engines` / `match` / `ui` / `menus` / `l10n` / `build` /
`release` / `audit`.

Row format: `- [ ] \`scope\`: intent — evidence/repro`. Done rows carry
version + `Verified:` evidence and are deleted at each release
(history lives in `CHANGELOG.md` and tags).

## Pending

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
