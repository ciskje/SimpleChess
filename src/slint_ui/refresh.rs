use super::*;
use slint::Model as _;

/// LOT 27 perf: drag render throttle decision (pure). While an
/// orbit drag is in flight (`dragging`), 3D frames render at most
/// one per 16 ms (`elapsed_ms` since the last render); the first
/// frame (`None`) always renders, and anything outside a drag
/// always renders. The frame signature stays pending while
/// throttled, so the 10 ms poll (or the release refresh) renders
/// the settled frame — no final frame is lost.
pub(super) fn drag_throttle_allows(elapsed_ms: Option<u64>, dragging: bool) -> bool {
    match elapsed_ms {
        None => true,
        Some(elapsed) => !dragging || elapsed >= 16,
    }
}

/// LOT 29 perf: drag refresh routing decision (pure). A pointer
/// move while the orbit drag is pressed (kind 1) changes only the
/// 3D camera, so it refreshes the board branch alone
/// ([`refresh_board`]) instead of the full `refresh()` (status,
/// charts, panel texts, match controls...) that ran on every
/// pointer-move event before. Press/release/cancel (kinds 0/2/3)
/// and moves without a press keep the full refresh: they can
/// pick squares or end the drag. The deferred full refresh
/// lands on the release event (and the 10 ms poll keeps its
/// normal full path throughout).
pub(super) fn drag_refresh_board_only(kind: i32, pressed: bool) -> bool {
    kind == 1 && pressed
}

/// LOT 29 perf: wheel refresh routing decision (pure), the same
/// reasoning as [`drag_refresh_board_only`]: a wheel tick on the
/// 3D board with the 3D view on changes only the camera zoom, so
/// the board branch alone refreshes; anything else keeps the
/// full refresh exactly as before.
pub(super) fn wheel_refresh_board_only(board3d: bool, delta: f32) -> bool {
    board3d && delta != 0.0
}

/// LOT 27 perf: cache key for the 3D destination tints. The tint
/// list depends only on the displayed position (its FEN carries
/// the side to move), the selected square and the move-colors
/// setting; keying on those lets `refresh_board` reuse the list
/// across the 10 ms poll and every orbit-drag tick instead of
/// recomputing candidate destinations per tick.
#[derive(PartialEq, Eq)]
pub(super) struct DestTintKey {
    fen: String,
    selected: Option<AppSquare>,
    move_colors: bool,
}

pub(super) fn dest_tints_key(
    fen: &str,
    selected: Option<AppSquare>,
    move_colors: bool,
) -> DestTintKey {
    DestTintKey {
        fen: fen.to_string(),
        selected,
        move_colors,
    }
}

/// LOT 27 perf: one-entry cache for the 3D destination tints
/// (`Vec<(square, renderer tint code)>`), recomputed only when
/// the [`DestTintKey`] changes. `computes` counts recomputations
/// (test evidence; production code never reads it).
pub(super) struct DestTintsCache {
    key: Option<DestTintKey>,
    tints: Vec<(AppSquare, u8)>,
    computes: u32,
}

impl DestTintsCache {
    pub(super) fn new() -> DestTintsCache {
        DestTintsCache {
            key: None,
            tints: Vec::new(),
            computes: 0,
        }
    }

    // Test evidence only (production code never reads the counter).
    #[allow(dead_code)]
    pub(super) fn computes(&self) -> u32 {
        self.computes
    }

    pub(super) fn get<F: FnOnce() -> Vec<(AppSquare, u8)>>(
        &mut self,
        key: DestTintKey,
        compute: F,
    ) -> &Vec<(AppSquare, u8)> {
        if self.key.as_ref() != Some(&key) {
            self.tints = compute();
            self.computes += 1;
            self.key = Some(key);
        }
        &self.tints
    }
}

/// Refresh every UI property from the current state. Pure sequence of
/// block refreshes, kept in the original execution order (lot 2a:
/// extraction of the former single-method refresh body).
pub(super) fn refresh(ui: &AppWindow, state: &UiState) {
    refresh_board(ui, state);
    refresh_status_and_labels(ui, state);
    refresh_mode_and_indices(ui, state);
    refresh_charts(ui, state);
    refresh_promotion(ui, state);
    refresh_match_indices(ui, state);
    refresh_score_and_arrows(ui, state);
    refresh_panel_texts(ui, state);
    refresh_match_controls(ui, state);
}

pub(super) fn refresh_board(ui: &AppWindow, state: &UiState) {
    // Board scales with the resizable board row: recomputed from the
    // live client area on every refresh. The bottom charts bar keeps
    // its fixed 134px height, so resizing the window resizes the board
    // row above it (owner decision 2026-12-31: restored after the
    // board-enlarge experiment).
    let (client_w, client_h) = {
        let win = ui.window();
        let scale = win.scale_factor().max(0.25) as f32;
        let size = win.size();
        (size.width as f32 / scale, size.height as f32 / scale)
    };
    // LOT 30: publish the live splitter width alongside the board
    // size (the right column binds its width to `panel-width`), so
    // every refresh — including a splitter drag move's board-only
    // refresh — keeps column and board in step.
    ui.set_panel_width(state.panel_width);
    // LOT 30: the board column takes the rest of the client width
    // (padding 24 + gap/splitter 12), so panel + splitter +
    // board column always fill the window exactly and the panel
    // edge tracks the splitter at every height (see the
    // board-column-width property in the .slint).
    ui.set_board_column_width((client_w - state.panel_width - 36.0).max(0.0));
    ui.set_board_size(board_size_for(
        client_w,
        client_h,
        state.pending_promotion.is_some(),
        state.panel_width,
    ));
    // 2026-12-31 fix: the rectangular 3D viewport size, published
    // alongside the square 2D size (the .slint binds the 3D Image/
    // TouchArea and, in 3D, the board container, labels and eval
    // strip heights to these; the 2D board keeps `board-size`).
    let (view3d_w, view3d_h) = board_3d_viewport_for(
        client_w,
        client_h,
        state.pending_promotion.is_some(),
        state.panel_width,
    );
    ui.set_board_3d_width(view3d_w);
    ui.set_board_3d_height(view3d_h);
    // Squares in display order (row 0 = top of the window). The
    // signature covers every input of `squares`, and the square model
    // is rebuilt only when it changes: rebuilding on every 10 ms poll
    // would recreate the square elements under the mouse and cancel
    // TouchArea clicks. One `display_board()` read serves both the
    // signature and the rebuild (step 12.2): it is a pure read and
    // nothing between the two sites mutates the board.
    let disp_board = state.display_board();
    let sig = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        disp_board.to_fen(),
        disp_board
            .raw_ep_square()
            .map(|s| s.to_uci())
            .unwrap_or_default(),
        state.selected.map(|s| s.to_uci()).unwrap_or_default(),
        state
            .targets
            .iter()
            .map(|m| m.uci.as_str())
            .collect::<Vec<_>>()
            .join(","),
        state
            .display_last_move()
            .map(|(f, t)| format!("{}-{}", f.to_uci(), t.to_uci()))
            .unwrap_or_default(),
        state.settings.flipped,
        state.view_ply.unwrap_or(usize::MAX),
        state.settings.move_colors,
        state.settings.show_hints,
        state
            .hanging
            .iter()
            .map(|h| h.square.to_uci())
            .collect::<Vec<_>>()
            .join(","),
    );
    {
        let mut cached = state.squares_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            // Destination colors are computed once per rebuild from
            // the shown position (never per square in square_bg).
            let dest_tints: HashMap<AppSquare, analysis::DestTint> =
                if state.settings.move_colors {
                    match state.selected {
                        Some(from)
                            if disp_board
                                .piece_at(from)
                                .map(|(c, _)| c == disp_board.turn())
                                .unwrap_or(false)
                                && !disp_board.is_checkmate()
                                && !disp_board.is_stalemate()
                                && !disp_board.is_draw() =>
                        {
                            analysis::destination_tints(disp_board, from)
                                .into_iter()
                                .collect()
                        }
                        _ => HashMap::new(),
                    }
                } else {
                    HashMap::new()
                };
            let mut squares = Vec::with_capacity(64);
            for row in 0..8u8 {
                for col in 0..8u8 {
                    let file = if state.settings.flipped { 7 - col } else { col };
                    let rank = if state.settings.flipped { row } else { 7 - row };
                    let sq = AppSquare::from_coords(file, rank);
                    let img = disp_board
                        .piece_at(sq)
                        .and_then(|(color, kind)| {
                            let scolor = match color {
                                PieceColor::White => Color::White,
                                PieceColor::Black => Color::Black,
                            };
                            let role = match kind {
                                PieceKind::King => Role::King,
                                PieceKind::Queen => Role::Queen,
                                PieceKind::Rook => Role::Rook,
                                PieceKind::Bishop => Role::Bishop,
                                PieceKind::Knight => Role::Knight,
                                PieceKind::Pawn => Role::Pawn,
                            };
                            state.images.get(&(scolor, role)).cloned()
                        })
                        .unwrap_or_default();
                    squares.push(SquareData {
                        bg: square_bg(state, sq, dest_tints.get(&sq).copied()),
                        img,
                        sel: state.selected == Some(sq),
                        hangdot: state.view_ply.is_none()
                            && state.settings.show_hints
                            && state.hanging.iter().any(|h| h.square == sq),
                        coord: square_coord(file, rank, col == 0, row == 7).into(),
                        // a1 is a dark square: (file+rank) even == dark.
                        coord_dark: (file + rank) % 2 == 0,
                    });
                }
            }
            ui.set_squares(slint::ModelRc::new(slint::VecModel::from(squares)));
        }
    }
    // LOT 17B — 3D branch (View > 3D board): render the software frame
    // only while the toggle is on, and only when the signature changes
    // (the 10 ms poll must not re-render a static board). Mirrors the
    // 2D inputs exactly: the display board (history browsing included),
    // the selection highlight, the last-move tint, the destination
    // tints behind the same gating as the 2D rebuild above, the king in
    // check and the hint/thinking arrows. The camera is quantized to
    // 0.5 deg and the wheel zoom to 0.01 in the signature so orbit
    // drags and wheel ticks do not re-render more than those steps.
    // The frame is rendered at the integer-
    // rounded rectangular 3D viewport size; the drag handler scales
    // pointer coordinates back per axis to that size for
    // `pick_square`.
    if state.settings.board3d {
        let width_px = (ui.get_board_3d_width().round() as u32).max(1);
        let height_px = (ui.get_board_3d_height().round() as u32).max(1);
        let camera = *state.camera3d.borrow();
        let selected = state.selected;
        let last = state.display_last_move();
        // Destination tints (LOT 27 perf): cached by (display FEN,
        // selected, move_colors) — recomputed only when that key
        // changes, not on every poll/drag tick with a selection
        // active. Same gating as the 2D rebuild (move_colors +
        // selected owned by the side to move + game not over),
        // mapped to the renderer codes (0 safe / 1 capturable /
        // 2 illegal).
        let fen3d = disp_board.to_fen();
        let tint_key = dest_tints_key(&fen3d, selected, state.settings.move_colors);
        let tints: Vec<(AppSquare, u8)> = state
            .dest_tints3d_cache
            .borrow_mut()
            .get(tint_key, || {
                if state.settings.move_colors {
                    match selected {
                        Some(from)
                            if disp_board
                                .piece_at(from)
                                .map(|(c, _)| c == disp_board.turn())
                                .unwrap_or(false)
                                && !disp_board.is_checkmate()
                                && !disp_board.is_stalemate()
                                && !disp_board.is_draw() =>
                        {
                            analysis::destination_tints(disp_board, from)
                                .into_iter()
                                .map(|(sq, tint)| {
                                    let code = match tint {
                                        analysis::DestTint::Safe => 0,
                                        analysis::DestTint::Attacked => 1,
                                        analysis::DestTint::Illegal => 2,
                                    };
                                    (sq, code)
                                })
                                .collect()
                        }
                        _ => Vec::new(),
                    }
                } else {
                    Vec::new()
                }
            })
            .clone();
        // King in check (side to move of the display board): scan the
        // piece list — board.rs has no king-position helper.
        let check_square = if disp_board.is_check() {
            disp_board
                .pieces_iter()
                .find(|(_, c, k)| *k == PieceKind::King && *c == disp_board.turn())
                .map(|(sq, _, _)| sq)
        } else {
            None
        };
        // Arrows: hint/match arrow + thinking arrow, with the same
        // internal gating as the 2D paths (visual hints and arrows
        // on, not browsing history); an empty list when off.
        let mut arrows: Vec<render3d::Arrow> = Vec::new();
        if let Some((from, to)) = state.arrow_move() {
            arrows.push(render3d::Arrow {
                from,
                to,
                kind: render3d::ArrowKind::Hint,
            });
        }
        if let Some((from, to)) = state.thinking_arrow_move() {
            arrows.push(render3d::Arrow {
                from,
                to,
                kind: render3d::ArrowKind::Thinking,
            });
        }
        // LOT 27 perf: while the pointer drags (pressed and
        // travelling >= 6 px, the click threshold), frames render
        // in preview quality (no reflection pass, 1-tap shadows)
        // and at most one per 16 ms (see the throttle gate below);
        // the signature carries the preview flag, so the settled
        // frame after release always re-renders full quality.
        let (dragging, preview) = {
            let d = state.drag3d.borrow();
            (d.pressed, d.pressed && d.total >= 6.0)
        };
        let cam_az = (camera.azimuth_deg * 2.0).round() / 2.0;
        let cam_el = (camera.elevation_deg * 2.0).round() / 2.0;
        let cam_zoom = (camera.zoom * 100.0).round() / 100.0;
        let sig = format!(
            "{}|{cam_az}|{cam_el}|{cam_zoom}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            fen3d,
            selected.map(|s| s.to_uci()).unwrap_or_default(),
            last
                .map(|(f, t)| format!("{}-{}", f.to_uci(), t.to_uci()))
                .unwrap_or_default(),
            tints
                .iter()
                .map(|(s, c)| format!("{}:{}", s.to_uci(), c))
                .collect::<Vec<_>>()
                .join(","),
            check_square.map(|s| s.to_uci()).unwrap_or_default(),
            arrows
                .iter()
                .map(|a| format!("{}-{}", a.from.to_uci(), a.to.to_uci()))
                .collect::<Vec<_>>()
                .join(","),
            width_px,
            height_px,
            // LOT 21: backend + effect flags force a re-render.
            // LOT 27: the preview flag too (release -> full quality).
            state.settings.board3d_renderer,
            state.settings.board3d_shadows,
            state.settings.board3d_reflections,
            preview,
        );
        let mut cached = state.board3d_sig.borrow_mut();
        if *cached != sig {
            // LOT 27 perf throttle: while dragging, render at most
            // one frame per 16 ms; the pending signature is kept
            // (not consumed) so the 10 ms poll renders as soon as
            // the interval elapses, and the release refresh always
            // produces the final full-quality frame.
            let elapsed_ms = state
                .last_board3d_render
                .borrow()
                .map(|t| t.elapsed().as_millis() as u64);
            if !drag_throttle_allows(elapsed_ms, dragging) {
                return;
            }
            *cached = sig;
            // Renderer keyed by pixel size: `render_into` re-sizes the
            // z-buffer but not the stride, so a size change gets a fresh
            // Renderer (same-size frames keep the mesh cache).
            let mut rc = state.renderer3d.borrow_mut();
            if rc.as_ref().map(|(wh, _, _)| *wh) != Some((width_px, height_px)) {
                *rc = Some((
                    (width_px, height_px),
                    render3d::Renderer::new_rect(width_px, height_px),
                    slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width_px, height_px),
                ));
            }
            let (_, renderer, framebuf) = rc.as_mut().expect("renderer set above");
            // LOT 21: publish the persisted backend preference on
            // every frame (a size change creates a fresh Renderer
            // with the Auto default, so this also covers that path).
            renderer.set_backend_pref(board3d_backend_pref(
                &state.settings.board3d_renderer,
            ));
            let params = render3d::SceneParams {
                board: disp_board,
                width_px,
                height_px,
                camera,
                selected,
                last_move: last,
                dest_tints: &tints,
                check_square,
                arrows: &arrows,
                shadows: state.settings.board3d_shadows,
                reflections: state.settings.board3d_reflections,
                preview,
            };
            // LOT 29 perf: render straight into the persistent
            // frame buffer (no per-frame Vec + SharedPixelBuffer
            // allocation/copy). Drop the UI image's clone first
            // so `make_mut_bytes` reuses the storage in place
            // instead of copy-on-writing; both sets happen in
            // this synchronous handler, so no empty frame is
            // ever painted.
            ui.set_board_3d_image(slint::Image::default());
            renderer.render_into(&params, framebuf.make_mut_bytes());
            *state.last_board3d_render.borrow_mut() = Some(Instant::now());
            let image = slint::Image::from_rgba8(framebuf.clone());
            drop(rc);
            ui.set_board_3d_image(image);
        }
    }
}

fn refresh_status_and_labels(ui: &AppWindow, state: &UiState) {
    // LOT 23: Turn is its own chip+value row, driven by the
    // displayed board (history browsing included — the same board
    // the yellow turn highlight follows); the plain turn sentence
    // no longer lives in `status`. `status_text()` is unchanged
    // (snapshot/state surface) and now feeds `status` only for the
    // special states below.
    {
        // LOT 25: the single header row's Turn value is the colour
        // only; a check paints the Turn chip red (`turn-check`)
        // instead of appending the localized suffix (which made
        // the row overflow at every language in LOT 24's measure).
        // `status_text()` keeps its sentence for the snapshot and
        // the special-state message row below.
        let display = state.display_board();
        ui.set_turn_label(state.tr("app.turn", &[]).into());
        ui.set_turn_value(state.color_name(display.turn()).into());
        ui.set_turn_check(display.is_check());
    }
    // Conditional message row (empty in ordinary play): history
    // browsing first (preserved precedence), then the special
    // status_text states (forfeit / mate / stalemate / draw, with
    // the engine-error parenthetical kept as before), then a lone
    // engine-error text.
    let special = if state.forfeited.is_some()
        || state.board.is_checkmate()
        || state.board.is_stalemate()
        || state.board.is_draw()
    {
        Some(state.status_text())
    } else {
        None
    };
    let status = if let Some(n) = state.view_ply {
        format!(
            "{}: {}/{}",
            state.tr("app.history", &[]),
            n,
            state.history.len()
        )
    } else if let Some(s) = special {
        if state.forfeited.is_none() && !state.engine_status.is_empty() {
            format!("{}  ({})", s, state.engine_status)
        } else {
            s
        }
    } else if !state.engine_status.is_empty() {
        state.engine_status.clone()
    } else {
        String::new()
    };
    {
        let mut published = state.status_published.borrow_mut();
        if *published != status {
            *published = status.clone();
            drop(published);
            ui.set_status(status.into());
        }
    }

    let labels = state.board_side_labels();
    {
        let sig = labels_signature_of(state);
        let mut cached = state.labels_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_top_label(
                format!("{}: {}", state.color_name(labels[0].0), labels[0].1).into(),
            );
            ui.set_bottom_label(
                format!("{}: {}", state.color_name(labels[1].0), labels[1].1).into(),
            );
        }
    }
    ui.set_top_turn(state.turn_highlight(labels[0].0));
    ui.set_bottom_turn(state.turn_highlight(labels[1].0));
    ui.set_top_spinner(state.cpu_thinking(labels[0].0));
    ui.set_bottom_spinner(state.cpu_thinking(labels[1].0));
    ui.set_spinner_step(state.spinner_step());

    // Segment heights are color shares of the (scalable) board
    // height; the .slint layout anchors the white segment to
    // White's side (swapping with Flip), and the LOT 25 graduated
    // ticks use the same fractions from the same pure map.
    let share = state.eval_white_share().clamp(0.01, 0.99) as f32;
    ui.set_eval_white_share(share);
    // The tick list is a compile-time constant: publish it once
    // (the row-count guard keeps the repeater from rebuilding on
    // every refresh poll).
    if ui.get_eval_ticks().row_count() == 0 {
        ui.set_eval_ticks(slint::ModelRc::new(slint::VecModel::from(
            eval_ticks(),
        )));
    }
}

fn refresh_mode_and_indices(ui: &AppWindow, state: &UiState) {
    ui.set_mode(mode_index(state.mode));
    ui.set_opp_budget_kind_index(if state.opp_budget_time { 1 } else { 0 });
    ui.set_opp_budget_value_index(state.opp_budget_value_index());
    {
        let sig = if state.opp_budget_time { "time" } else { "depth" }.to_string();
        let mut cached = state.opp_budget_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            refresh_opp_budget_values(ui, state);
        }
    }
    ui.set_player_color(if state.player_color == PieceColor::White { 0 } else { 1 });
    ui.set_multicore(state.settings.multicore);
    let multicore = state.settings.multicore;
    ui.set_opponent_index(engine_index(&state.settings.opponent_engine, multicore));
    ui.set_analysis_auto(state.settings.analysis_engine == "auto");
    let analysis_id = if state.settings.analysis_engine == "auto" {
        state.analysis_engine_id()
    } else {
        state.settings.analysis_engine.as_str()
    };
    ui.set_analysis_index(engine_index(analysis_id, multicore));
    // LOT 24: panel combo index into `analysis-choices` (0 = Auto,
    // i > 0 = engine i-1) — the same offset the menu items use, so
    // menu checkmark and combo selection always agree.
    ui.set_analysis_combo_index(if state.settings.analysis_engine == "auto" {
        0
    } else {
        engine_index(analysis_id, multicore) + 1
    });
    ui.set_language_index(language_index(&state.settings.language));
    ui.set_theme_index(theme_index(&state.settings.theme));
    ui.set_win_theme(state.settings.theme.as_str().into());
    ui.set_analysis_on(state.settings.analysis_on);
    ui.set_coach_on(state.settings.coach_on);
    ui.set_show_hints(state.settings.show_hints);
    ui.set_show_arrows(state.settings.show_arrows);
    ui.set_move_colors(state.settings.move_colors);
    ui.set_board_3d(state.settings.board3d);
    ui.set_board_3d_shadows(state.settings.board3d_shadows);
    ui.set_board_3d_reflections(state.settings.board3d_reflections);
    ui.set_board_3d_renderer_index(board3d_renderer_index(
        &state.settings.board3d_renderer,
    ));
    let menu_sig = menu_models_sig(state);
    let menu_models_stale = {
        let cached = state.menu_models_sig.borrow();
        *cached != menu_sig
    };
    let menu_ticks = state.menu_models_refresh_ticks.get();
    if menu_ticks > 0 {
        let remaining = menu_ticks - 1;
        state.menu_models_refresh_ticks.set(remaining);
        if remaining == 0 {
            set_menu_models(ui, state);
        }
    } else if menu_models_stale {
        set_menu_models(ui, state);
    }
    ui.set_can_hint(state.can_hint());
}

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over the bytes of `s`, chained from `seed`.
fn fnv1a_bytes(seed: u64, s: &[u8]) -> u64 {
    let mut h = seed;
    for &b in s {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

/// FNV-1a over a numeric slice: length plus every value (little-endian
/// bytes), so appends, pops, truncates and in-place rewrites all change
/// the digest (a len+last summary would miss in-place ply rewrites).
macro_rules! fnv1a_num_slice {
    ($seed:expr, $slice:expr) => {{
        let mut h = fnv1a_bytes($seed, &($slice.len() as u64).to_le_bytes());
        for &x in $slice {
            h = fnv1a_bytes(h, &x.to_le_bytes());
        }
        h
    }};
}

/// Signature of every input `refresh_charts` reads: the scalars first
/// (resolved lang, mode index, match total, show_charts, pinned eval),
/// then full-content FNV-1a hashes of both eval traces and both material
/// traces (the match/human pair selected by mode) and of the pinned
/// score series (engine ids plus every point value). Everything else
/// the body reads is a pure function of these inputs (`engine_name_of`,
/// `fmt_half`, `eval_x_ticks`, `eval_x_frac`, `eval_chart_max`,
/// `eval_commands`, `score_commands`) or already covered by a component
/// (`tr` depends on `lang` only; no settings are read by the body).
pub(super) fn charts_signature_of(state: &UiState) -> String {
    let show_charts = state.mode == Mode::Tournament && state.match_total > 0;
    let mut h = FNV_OFFSET_BASIS;
    h = fnv1a_num_slice!(h, &state.eval_trace);
    h = fnv1a_num_slice!(h, &state.human_eval);
    h = fnv1a_num_slice!(h, &state.material_trace);
    h = fnv1a_num_slice!(h, &state.human_material);
    let series = match state.pinned_score_series() {
        Some(s) => {
            let mut sh = FNV_OFFSET_BASIS;
            // Length-prefixed so ("ab", "c") and ("a", "bc") cannot
            // collide.
            sh = fnv1a_bytes(sh, &(s.engine_a.len() as u64).to_le_bytes());
            sh = fnv1a_bytes(sh, s.engine_a.as_bytes());
            sh = fnv1a_bytes(sh, &(s.engine_b.len() as u64).to_le_bytes());
            sh = fnv1a_bytes(sh, s.engine_b.as_bytes());
            sh = fnv1a_num_slice!(sh, &s.points_a);
            sh = fnv1a_num_slice!(sh, &s.points_b);
            sh.to_string()
        }
        None => "none".to_string(),
    };
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        state.lang,
        mode_index(state.mode),
        state.match_total,
        show_charts as u8,
        state.pinned_eval_cp().unwrap_or_default(),
        h,
        series,
    )
}

/// FNV-1a over a list of strings: the list length, then each string's
/// length plus its bytes, so pushes, pops, truncates and in-place
/// rewrites all change the digest.
fn fnv1a_str_list(seed: u64, list: &[String]) -> u64 {
    let mut h = fnv1a_bytes(seed, &(list.len() as u64).to_le_bytes());
    for s in list {
        h = fnv1a_bytes(h, &(s.len() as u64).to_le_bytes());
        h = fnv1a_bytes(h, s.as_bytes());
    }
    h
}

/// Signature of every input the opening sub-block reads: the resolved
/// language (the opening name is localized through `tr`) and the full
/// UCI move history (hashed with lengths). `analysis::opening_key` is a
/// pure function of the history, so these two cover the whole body.
pub(super) fn opening_signature_of(state: &UiState) -> String {
    let h = fnv1a_str_list(FNV_OFFSET_BASIS, &state.history);
    format!("{}|{}", state.lang, h)
}

/// Signature of the material sub-block: the live board FEN. `material_info`
/// only reads piece placement (`board.pieces_iter`), which the FEN covers
/// (turn/castling/en-passant are extra, harmless coverage).
pub(super) fn material_signature_of(state: &UiState) -> String {
    state.board.to_fen()
}

/// Signature of every input the history-text sub-block reads: the resolved
/// lang (`app.none`), the SAN list, the start FEN and the start fullmove
/// number (both feed the move numbering); the SAN list and the start FEN
/// are hashed with lengths so appends, rewrites and boundary shifts all
/// change it (the fullmove is fixed-width u32 LE, unambiguous as is).
pub(super) fn history_text_signature_of(state: &UiState) -> String {
    let mut h = fnv1a_str_list(FNV_OFFSET_BASIS, &state.san_history);
    h = fnv1a_bytes(h, &(state.game_start_fen.len() as u64).to_le_bytes());
    h = fnv1a_bytes(h, state.game_start_fen.as_bytes());
    h = fnv1a_bytes(h, &state.game_start_fullmove.to_le_bytes());
    format!("{}|{}", state.lang, h)
}

/// Signature of every input the match progress/colors sub-block reads:
/// the mode (selects the progress branch and `is_match_like`), the match
/// counters, both engine ids (their display names are a pure function of
/// the id via the static registry) and the flipped/board orientation.
pub(super) fn match_texts_signature_of(state: &UiState) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        mode_index(state.mode),
        state.match_total,
        state.match_current,
        state.match_white_id,
        state.match_black_id,
        state.settings.flipped,
        state.lang,
    )
}

/// Signature of every input the two board side labels read: the mode
/// (selects the label branch), the match counters and engine ids (their
/// display names are a pure function of the id via the static registry),
/// the match-engine settings (used while the match counters are zero),
/// the player color, the opponent engine, the board orientation and the
/// resolved language (`tr`/`color_name` depend on it only).
pub(super) fn labels_signature_of(state: &UiState) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}",
        mode_index(state.mode),
        state.match_total,
        state.match_white_id,
        state.match_black_id,
        state.settings.match_white,
        state.settings.match_black,
        state.player_color,
        state.settings.opponent_engine,
        state.settings.flipped,
        state.lang,
    )
}

/// Signature of the speed sub-block inputs: the match delay (selects
/// which speed label carries the check mark), the resolved language
/// (label texts and the pause/resume tooltip) and the paused flag
/// (tooltip text).
pub(super) fn speed_signature_of(state: &UiState) -> String {
    format!("{}|{}|{}", state.match_delay_ms, state.lang, state.match_paused)
}

/// Signature of the four published arrow path strings, composed from
/// their real inputs (the board-arrow move, the thinking-arrow move and
/// the board orientation) through the very `arrow_commands` that produce
/// the published paths: identical inputs yield identical paths, so the
/// four `set_` calls are skipped only when nothing below changed.
/// `arrow_commands` never emits `|`, so the composition is unambiguous.
pub(super) fn arrows_signature_of(
    arrow: Option<(AppSquare, AppSquare)>,
    think: Option<(AppSquare, AppSquare)>,
    flipped: bool,
) -> String {
    let path = |m: Option<(AppSquare, AppSquare)>| match m {
        Some((from, to)) => arrow_commands(from, to, flipped),
        None => (String::new(), String::new()),
    };
    let (arrow_line, arrow_head) = path(arrow);
    let (think_line, think_head) = path(think);
    format!("{}|{}|{}|{}", arrow_line, arrow_head, think_line, think_head)
}

fn refresh_charts(ui: &AppWindow, state: &UiState) {
    // Signature guard: every property below is rebuilt only when one of
    // its inputs changed; an unchanged signature skips the whole body
    // (identical output, less work per tick). The score-chart properties
    // stay inside the existing `show_charts` branch, so that branch's
    // behavior is unchanged.
    let sig = charts_signature_of(state);
    {
        let mut cached = state.charts_sig.borrow_mut();
        if *cached == sig {
            return;
        }
        *cached = sig;
    }
    // Match charts (bottom charts bar under the board/panel row):
    // score series + per-ply eval trace.
    // Charts: score-by-game in match mode; the eval trace shows in
    // every mode (match trace in EngineMatch, per-ply analysis
    // values in human modes).
    let show_charts = state.mode == Mode::Tournament && state.match_total > 0;
    let eval_trace = state.current_eval_trace();
    // The evaluation chart itself is always rendered (owner
    // request 2026-12-14): empty traces draw just the axes frame
    // (commands are empty strings, max_abs falls back to 100).
    if show_charts {
        ui.set_score_chart_label(state.tr("app.score_chart", &[]).into());
        let (a_cmd, b_cmd) = state.score_chart_commands();
        ui.set_score_chart_a(a_cmd.into());
        ui.set_score_chart_b(b_cmd.into());
        if let Some(series) = state.pinned_score_series() {
            let fin = |v: &[f64]| v.last().copied().unwrap_or(0.0);
            ui.set_score_chart_legend_a(
                format!(
                    "{} {}",
                    engine_name_of(series.engine_a),
                    crate::app::fmt_half(fin(&series.points_a))
                )
                .into(),
            );
            ui.set_score_chart_legend_b(
                format!(
                    "{} {}",
                    engine_name_of(series.engine_b),
                    crate::app::fmt_half(fin(&series.points_b))
                )
                .into(),
            );
            let max_pts = series
                .points_a
                .iter()
                .chain(series.points_b.iter())
                .cloned()
                .fold(1.0f64, f64::max)
                .ceil() as i32;
            ui.set_score_chart_max(max_pts);
            ui.set_score_chart_y_labels(slint::ModelRc::new(slint::VecModel::from(
                (0..=max_pts)
                    .map(|v| slint::SharedString::from(v.to_string()))
                    .collect::<Vec<_>>(),
            )));
        }
    }
    ui.set_eval_chart_label(
        match state.pinned_eval_cp() {
            Some(cp) => format!("{} ({cp})", state.tr("app.eval_chart", &[])),
            None => state.tr("app.eval_chart", &[]).to_string(),
        }
        .into(),
    );
    ui.set_eval_chart_commands(state.eval_chart_commands().into());
    ui.set_eval_chart_material_commands(state.material_chart_commands().into());
    ui.set_eval_chart_material_legend(
        match state.current_material_trace().last() {
            Some(cp) => format!("{} {:+.1}", state.tr("app.material", &[]), *cp as f64 / 100.0),
            None => String::new(),
        }
        .into(),
    );
    ui.set_eval_chart_x_labels(slint::ModelRc::new(slint::VecModel::from(
        eval_x_ticks(eval_trace.len())
            .into_iter()
            .map(|i| EvalXTick {
                text: (i + 1).to_string().into(),
                frac: eval_x_frac(i, eval_trace.len()),
            })
            .collect::<Vec<_>>(),
    )));
    let max_abs = eval_chart_max(eval_trace, state.current_material_trace());
    ui.set_eval_chart_top_label(format!("+{max_abs}").into());
    ui.set_eval_chart_bottom_label(format!("-{max_abs}").into());
}

fn refresh_promotion(ui: &AppWindow, state: &UiState) {
    // Promotion picker options, rebuilt only when the pending
    // promotion changes (same mid-press rebuild hazard as squares).
    let promo_sig = match &state.pending_promotion {
        Some(moves) => moves
            .iter()
            .map(|m| m.uci.as_str())
            .collect::<Vec<_>>()
            .join(","),
        None => String::new(),
    };
    {
        let mut cached = state.promo_sig.borrow_mut();
        if *cached != promo_sig {
            *cached = promo_sig;
            ui.set_show_promotion(state.pending_promotion.is_some());
            let rows: Vec<PromotionOption> = match &state.pending_promotion {
                Some(moves) => {
                    let color = state.board.turn();
                    moves
                        .iter()
                        .map(|m| {
                            let kind = m.promotion.unwrap_or(PieceKind::Queen);
                            let scolor = match color {
                                PieceColor::White => Color::White,
                                PieceColor::Black => Color::Black,
                            };
                            let role = match kind {
                                PieceKind::King => Role::King,
                                PieceKind::Queen => Role::Queen,
                                PieceKind::Rook => Role::Rook,
                                PieceKind::Bishop => Role::Bishop,
                                PieceKind::Knight => Role::Knight,
                                PieceKind::Pawn => Role::Pawn,
                            };
                            PromotionOption {
                                img: state
                                    .images
                                    .get(&(scolor, role))
                                    .cloned()
                                    .unwrap_or_default(),
                                label: kind.letter().to_string().into(),
                            }
                        })
                        .collect()
                }
                None => Vec::new(),
            };
            ui.set_promotion_options(slint::ModelRc::new(slint::VecModel::from(rows)));
        }
    }
}

/// Match engine / game-count indices. Kept as its own block at the
/// original execution position (between the promotion picker and
/// the side-panel score); the trailing match controls (speed
/// labels, play/pause, nav, flip) live in refresh_match_controls.
fn refresh_match_indices(ui: &AppWindow, state: &UiState) {
    let multicore = state.settings.multicore;
    ui.set_match_white_index(engine_index(&state.settings.match_white, multicore));
    ui.set_match_black_index(engine_index(&state.settings.match_black, multicore));
    ui.set_match_games_index(
        MATCH_GAME_PRESETS
            .iter()
            .position(|g| *g == state.match_games)
            .unwrap_or(0) as i32,
    );
}

fn refresh_score_and_arrows(ui: &AppWindow, state: &UiState) {
    // Side-panel sections: pinned score above,
    // scrollable opening/material/coach/thinking/history/match/
    // FEN/engines sections below.
    let score_parts = state
        .candidates
        .first()
        .map(|best| (best.score, state.search_depth))
        .or_else(|| {
            if state.mode.is_match_like() {
                state.match_eval.map(|s| (s, state.search_depth))
            } else {
                None
            }
        })
        .map(|(score, depth)| (score.format(), depth.to_string()));
    let show_score = score_parts.is_some();
    let (score_value, depth_value) = score_parts
        .unwrap_or_else(|| (String::new(), String::new()));
    {
        // Score guard: compare the published texts themselves (the
        // output), so no input enumeration can ever be incomplete.
        let sig = format!("{}|{}|{}", show_score, score_value, depth_value);
        let mut cached = state.score_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_show_score(show_score);
            ui.set_score_value(score_value.into());
            ui.set_depth_value(depth_value.into());
        }
    }
    // Board arrows (64px cells on the 512 viewbox, square-center
    // anchored, 0.36 x 0.28 cell sharp head): solid green for the
    // Hint or last match move; dashed yellow (drawn under it in the
    // .slint) for the thinking engine's first move.
    let arrow = state.arrow_move();
    let think = state.thinking_arrow_move();
    {
        let sig = arrows_signature_of(arrow, think, state.settings.flipped);
        let mut cached = state.arrows_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let (arrow_line, arrow_head) = match arrow {
                Some((from, to)) => arrow_commands(from, to, state.settings.flipped),
                None => (String::new(), String::new()),
            };
            ui.set_board_arrow(arrow_line.into());
            ui.set_board_arrow_head(arrow_head.into());
            let (think_line, think_head) = match think {
                Some((from, to)) => arrow_commands(from, to, state.settings.flipped),
                None => (String::new(), String::new()),
            };
            ui.set_thinking_arrow(think_line.into());
            ui.set_thinking_arrow_head(think_head.into());
        }
    }
}

fn refresh_panel_texts(ui: &AppWindow, state: &UiState) {
    // Per-sub-block signature guards (step 7.2): each text group below is
    // recomputed and published only when one of its real inputs changed.
    // Each guard skips only its own group's set_/rebuild — never an early
    // return of this function — so the thinking block keeps running on
    // every tick exactly as before.
    {
        let sig = opening_signature_of(state);
        let mut cached = state.opening_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_opening_text(
                analysis::opening_key(&state.history)
                    .map(|key| state.tr(key, &[]))
                    .unwrap_or_default()
                    .into(),
            );
        }
    }
    {
        let sig = material_signature_of(state);
        let mut cached = state.material_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let mat = analysis::material_info(&state.board);
            let caps = |v: &[PieceKind]| -> String {
                v.iter().map(|k| k.letter().to_string()).collect::<Vec<_>>().join("")
            };
            let captures = if mat.captured_by_white.is_empty() && mat.captured_by_black.is_empty()
            {
                String::new()
            } else {
                format!("{}/{}", caps(&mat.captured_by_white), caps(&mat.captured_by_black))
            };
            ui.set_material_value(format!("{:+.1}", mat.diff_cp as f64 / 100.0).into());
            ui.set_material_captures(captures.into());
        }
    }
    {
        let current = state.coach_message.clone();
        let mut published = state.coach_published.borrow_mut();
        if *published != current {
            *published = current;
            drop(published);
            ui.set_show_coach(state.coach_message.is_some());
            ui.set_coach_text(state.coach_message.clone().unwrap_or_default().into());
        }
    }
    let mut t_engine = String::new();
    let mut t_depth = String::new();
    let mut t_nodes = String::new();
    let mut t_elapsed = String::new();
    // The best/PV SAN conversion (legal_moves + san_of + pv_san_line)
    // is the expensive part of this block — pv_san_line clones the
    // board per PV ply — so it runs only when the cheap key below
    // changes (step 12.1). The key carries every input of the two
    // strings, so a stale cache can never publish wrong text.
    let mut best_key: Option<ThinkingTextKey> = None;
    if let Some(eid) = state.thinking_engine {
        t_engine = engine_name_of(eid);
        t_depth = if state.search_depth == 0 && state.thinking_max_depth > 0 {
            format!("<={}", state.thinking_max_depth)
        } else if state.thinking_max_depth > 0 {
            format!("{}/{}", state.search_depth, state.thinking_max_depth)
        } else if state.search_depth > 0 {
            state.search_depth.to_string()
        } else {
            "…".to_string()
        };
        let elapsed = state
            .thinking_started
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        t_nodes = crate::app::format_nodes(state.thinking_nodes);
        t_elapsed = format!("{:.1}s", elapsed);
        if let Some(best) = state.thinking_best() {
            best_key = Some(ThinkingTextKey {
                move_uci: best.move_uci.clone(),
                score: best.score,
                pv: best.pv.clone(),
                board_fen: state.board.to_fen(),
            });
        }
        let mut cache = state.thinking_texts.borrow_mut();
        if best_key != cache.key {
            match state.thinking_best() {
                Some(best) => {
                    let san = state
                        .board
                        .legal_moves()
                        .into_iter()
                        .find(|m| m.uci == best.move_uci)
                        .map(|m| state.board.san_of(&m))
                        .unwrap_or_else(|| best.move_uci.clone());
                    cache.best = format!("{} {}", san, best.score.format());
                    cache.pv = pv_san_line(&state.board, &best.pv);
                }
                None => {
                    cache.best = String::new();
                    cache.pv = String::new();
                }
            }
            cache.key = best_key.clone();
        }
    }
    ui.set_show_thinking(state.thinking_engine.is_some());
    // Publish the thinking fields at intervals (owner request):
    // at most every 400ms, but immediately on a depth change or
    // when the search ends, so the PV line stays readable
    // instead of being rewritten on every 50ms poll.
    // The finished-search check (step 12.1) compares the published
    // cheap fields plus the best/PV key — it never rebuilds the full
    // text: equal key ⇒ equal best/PV strings, and the cheap fields
    // cover engine/depth/nodes/elapsed.
    let mut pub_ = state.thinking_pub.borrow_mut();
    let mut at = state.thinking_at.borrow_mut();
    let mut last_depth = state.thinking_depth.borrow_mut();
    let due = state.thinking_engine.is_none()
        || pub_.is_none()
        || *last_depth != state.search_depth
        || (state.thinking_started.is_none()
            && pub_.as_ref().is_some_and(|p| {
                p.engine != t_engine
                    || p.depth != t_depth
                    || p.nodes != t_nodes
                    || p.elapsed != t_elapsed
                    || p.best_key != best_key
            }))
        || at.map_or(true, |t| {
            t.elapsed() >= std::time::Duration::from_millis(400)
        });
    let publish = if due {
        *at = Some(Instant::now());
        *last_depth = state.search_depth;
        // Idle publishes store the structural sentinel (`None`), so
        // the first tick of the next live search fires immediately
        // (clause 2) instead of waiting for the 400 ms interval.
        *pub_ = if state.thinking_engine.is_some() {
            Some(ThinkingPublished {
                engine: t_engine.clone(),
                depth: t_depth.clone(),
                nodes: t_nodes.clone(),
                elapsed: t_elapsed.clone(),
                best_key: best_key.clone(),
            })
        } else {
            None
        };
        let (best, pv) = if state.thinking_engine.is_some() {
            let cache = state.thinking_texts.borrow();
            (cache.best.clone(), cache.pv.clone())
        } else {
            (String::new(), String::new())
        };
        Some((t_engine, t_depth, t_nodes, t_elapsed, best, pv))
    } else {
        None
    };
    drop(pub_);
    drop(at);
    drop(last_depth);
    if let Some((engine, depth, nodes, elapsed, best, pv)) = publish {
        ui.set_thinking_engine(engine.into());
        ui.set_thinking_depth(depth.into());
        ui.set_thinking_nodes(nodes.into());
        ui.set_thinking_elapsed(elapsed.into());
        ui.set_thinking_best(best.into());
        ui.set_thinking_pv(pv.into());
    }
    {
        let sig = history_text_signature_of(state);
        let mut cached = state.history_text_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let history_text = if state.san_history.is_empty() {
                state.tr("app.none", &[])
            } else {
                let mut out = String::new();
                let start_black = AppBoard::from_fen(&state.game_start_fen)
                    .map(|b| b.turn() == PieceColor::Black)
                    .unwrap_or(false);
                let mut i = 0;
                while i < state.san_history.len() {
                    let is_white = (i % 2 == 0) == !start_black;
                    let move_no = state.game_start_fullmove + ((i + start_black as usize) / 2) as u32;
                    if is_white || i == 0 {
                        out.push_str(&format!("{}. {}", move_no, state.san_history[i]));
                    } else {
                        out.push_str(&state.san_history[i]);
                    }
                    out.push_str(if i + 1 < state.san_history.len() { "  " } else { "\n" });
                    i += 1;
                }
                out
            };
            ui.set_history_text(history_text.into());
        }
    }
    {
        let sig = match_texts_signature_of(state);
        let mut cached = state.match_texts_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let in_match = state.mode.is_match_like();
            ui.set_match_progress_text(
                if state.mode == Mode::Tournament && state.match_total > 0 {
                    state
                        .tr(
                            "app.match_progress",
                            &[&state.match_current.to_string(), &state.match_total.to_string()],
                        )
                        .into()
                } else {
                    "".into()
                },
            );
            let colors_text = if in_match && state.match_total > 0 {
                let white_line = format!(
                    "{}: {}",
                    state.color_name(PieceColor::White),
                    engine_name_of(state.match_white_id)
                );
                let black_line = format!(
                    "{}: {}",
                    state.color_name(PieceColor::Black),
                    engine_name_of(state.match_black_id)
                );
                if state.settings.flipped {
                    format!("{white_line}\n{black_line}")
                } else {
                    format!("{black_line}\n{white_line}")
                }
            } else {
                String::new()
            };
            ui.set_match_colors_text(colors_text.into());
        }
    }
    let in_match = state.mode.is_match_like();
    let standings_text = if in_match {
        match_mod::standings(&state.match_records)
            .iter()
            .map(|s| {
                let pts = crate::app::fmt_half(s.points_x2 as f64 / 2.0);
                format!(
                    "{}: {pts} ({}W {}D {}L)",
                    engine_name_of(s.engine_id),
                    s.wins,
                    s.draws,
                    s.losses
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    {
        let mut published = state.standings_published.borrow_mut();
        if *published != standings_text {
            *published = standings_text.clone();
            drop(published);
            ui.set_standings_text(standings_text.into());
        }
    }
}

fn refresh_match_controls(ui: &AppWindow, state: &UiState) {
    let mark = |active: bool, label: String| {
        if active {
            format!("✓ {label}")
        } else {
            label
        }
    };
    {
        // Speed guard: the three speed labels and the pause/resume
        // tooltip depend only on the match delay, the resolved language
        // and the paused flag; republish only when one of them changes.
        let sig = speed_signature_of(state);
        let mut cached = state.speed_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_speed_instant_label(
                mark(state.match_delay_ms == 0, state.tr("app.speed_instant", &[])).into(),
            );
            ui.set_speed_watch_label(
                mark(state.match_delay_ms == 500, state.tr("app.speed_watch", &[])).into(),
            );
            ui.set_speed_calm_label(
                mark(state.match_delay_ms == 1500, state.tr("app.speed_calm", &[])).into(),
            );
            ui.set_tip_pause(
                state
                    .tr(if state.match_paused { "tip.resume" } else { "tip.pause" }, &[])
                    .into(),
            );
        }
    }
    ui.set_play_enabled(state.play_enabled());
    ui.set_pause_enabled(state.pause_enabled());
    let cur_ply = state.view_ply.unwrap_or(state.history.len());
    ui.set_back_enabled(cur_ply > 0);
    ui.set_forward_enabled(state.view_ply.is_some());
    ui.set_opening_end_enabled(
        state
            .view_ply
            .map_or(false, |n| n < state.opening_end()),
    );
    ui.set_random_opening_enabled(
        state.view_ply.is_none()
            && !state.mode.is_match_like()
            && !state.is_game_over()
            && !state.consistent_book_lines().is_empty(),
    );
    ui.set_board_flipped(state.settings.flipped);
}

pub(super) fn mode_index(m: Mode) -> i32 {
    match m {
        Mode::VsEngine => 0,
        Mode::EngineMatch => 1,
        Mode::Analysis => 2,
        Mode::TwoPlayers => 3,
        Mode::Tournament => 4,
    }
}

pub(super) fn mode_from_index(i: i32) -> Mode {
    match i {
        1 => Mode::EngineMatch,
        2 => Mode::Analysis,
        3 => Mode::TwoPlayers,
        4 => Mode::Tournament,
        _ => Mode::VsEngine,
    }
}

/// The registry is a compile-time constant, so the full engine list
/// is cached once per process; the filtered views keep registry
/// order, identical to `engines::engines_for_mode`.
pub(super) fn cached_engines() -> &'static [EngineInfo] {
    static CACHE: std::sync::OnceLock<Vec<EngineInfo>> = std::sync::OnceLock::new();
    CACHE.get_or_init(engines::all_engines).as_slice()
}

pub(super) fn engine_index(id: &str, multicore: bool) -> i32 {
    cached_engines()
        .iter()
        .filter(|i| i.multicore == multicore)
        .position(|i| i.id == id)
        .map(|i| i as i32)
        .unwrap_or(0)
}

pub(super) fn engine_name_at(idx: i32, multicore: bool) -> EngineId {
    cached_engines()
        .iter()
        .filter(|i| i.multicore == multicore)
        .map(|i| i.id)
        .nth(idx.max(0) as usize)
        .unwrap_or(engines::DEFAULT_ENGINE)
}

fn language_index(setting: &str) -> i32 {
    if setting == "auto" {
        0
    } else {
        l10n::CODES
            .iter()
            .position(|c| *c == setting)
            .map(|i| i as i32 + 1)
            .unwrap_or(0)
    }
}

/// LOT 21: persisted `Board3DRenderer` value -> submenu index
/// (0 Auto / 1 GPU / 2 CPU-software); unknown values are Auto.
pub(super) fn board3d_renderer_index(setting: &str) -> i32 {
    match setting {
        "gpu" => 1,
        "software" => 2,
        _ => 0,
    }
}

/// LOT 21: persisted `Board3DRenderer` value -> renderer backend
/// preference. `SIMPLECHESS_3D_SOFTWARE=1` still wins inside
/// `Renderer::gpu_wanted`, whatever this returns.
pub(super) fn board3d_backend_pref(setting: &str) -> render3d::BackendPref {
    match setting {
        "gpu" => render3d::BackendPref::Gpu,
        "software" => render3d::BackendPref::Software,
        _ => render3d::BackendPref::Auto,
    }
}

fn theme_index(setting: &str) -> i32 {
    match setting {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

pub(super) fn menu_models_sig(state: &UiState) -> String {
    let multicore = state.settings.multicore;
    let analysis_auto = state.settings.analysis_engine == "auto";
    let analysis_id = if analysis_auto {
        state.analysis_engine_id()
    } else {
        state.settings.analysis_engine.as_str()
    };
    [
        mode_index(state.mode).to_string(),
        (multicore as u8).to_string(),
        engine_index(&state.settings.opponent_engine, multicore).to_string(),
        engine_index(&state.settings.match_white, multicore).to_string(),
        engine_index(&state.settings.match_black, multicore).to_string(),
        (analysis_auto as u8).to_string(),
        engine_index(analysis_id, multicore).to_string(),
        language_index(&state.settings.language).to_string(),
        theme_index(&state.settings.theme).to_string(),
        board3d_renderer_index(&state.settings.board3d_renderer).to_string(),
        state.lang.clone(),
    ]
    .join("|")
}

/// Set fresh model Rc identities for every native-menu repeater group.
/// Slint's menu activate toggles `checked` via a property set that
/// removes a plain binding; recreating the MenuItem instances restores
/// live bindings for all items in the group.
fn set_menu_models(ui: &AppWindow, state: &UiState) {
    ui.set_mode_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.mode_vs", &[])),
        slint::SharedString::from(state.tr("app.mode_match", &[])),
        slint::SharedString::from(state.tr("app.mode_analysis", &[])),
        slint::SharedString::from(state.tr("app.mode_two", &[])),
        slint::SharedString::from(state.tr("app.mode_tournament", &[])),
    ])));
    let engine_names = cached_engines()
        .iter()
        .filter(|i| i.multicore == state.settings.multicore)
        .map(|i| slint::SharedString::from(engines::display_name(i)))
        .collect::<Vec<_>>();
    ui.set_engines(slint::ModelRc::new(slint::VecModel::from(
        engine_names.clone(),
    )));
    let mut analysis_choices = vec![slint::SharedString::from(state.tr("app.auto", &[]))];
    analysis_choices.extend(engine_names);
    ui.set_analysis_choices(slint::ModelRc::new(slint::VecModel::from(
        analysis_choices,
    )));
    ui.set_languages(slint::ModelRc::new(slint::VecModel::from(
        std::iter::once(state.tr("app.system_default", &[]))
            .chain(l10n::AUTONYMS.iter().map(|s| s.to_string()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    )));
    ui.set_themes(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.theme_system", &[])),
        slint::SharedString::from(state.tr("app.theme_light", &[])),
        slint::SharedString::from(state.tr("app.theme_dark", &[])),
    ])));
    // LOT 21: fresh Rc identity like every other radio group, so
    // the Muda checkmark quirk rebuild applies to this submenu too.
    // Auto reuses the existing `app.auto` key; GPU/CPU are acronyms
    // kept identical in every language (`renderer.gpu`/`renderer.cpu`).
    ui.set_board_3d_renderer_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.auto", &[])),
        slint::SharedString::from(state.tr("renderer.gpu", &[])),
        slint::SharedString::from(state.tr("renderer.cpu", &[])),
    ])));
    *state.menu_models_sig.borrow_mut() = menu_models_sig(state);
    state.menu_models_refresh_ticks.set(0);
}

pub(super) fn apply_labels(ui: &AppWindow, state: &UiState) {
    ui.set_new_game_label(state.tr("app.new_game", &[]).into());
    ui.set_undo_label(state.tr("app.undo", &[]).into());
    ui.set_flip_label(state.tr("app.flip", &[]).into());
    ui.set_hint_label(state.tr("app.hint", &[]).into());
    ui.set_opponent_label(state.tr("app.opponent_engine", &[]).into());
    ui.set_white_engine_label(state.tr("app.white_engine", &[]).into());
    ui.set_black_engine_label(state.tr("app.black_engine", &[]).into());
    ui.set_analysis_label(state.tr("app.analysis_engine", &[]).into());
    ui.set_auto_label(state.tr("app.auto", &[]).into());
    ui.set_language_label(state.tr("app.language", &[]).into());
    ui.set_theme_label(state.tr("app.theme", &[]).into());
    ui.set_load_label(state.tr("app.load_position", &[]).into());
    ui.set_color_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.white", &[])),
        slint::SharedString::from(state.tr("app.black", &[])),
    ])));
    ui.set_opp_budget_kind_options(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.budget_depth", &[])),
        slint::SharedString::from(state.tr("app.budget_time", &[])),
    ])));
    refresh_opp_budget_values(ui, state);
    ui.set_match_play_label(state.tr("app.play", &[]).into());
    ui.set_match_pause_label(state.tr("app.pause", &[]).into());
    ui.set_match_games_options(slint::ModelRc::new(slint::VecModel::from(
        MATCH_GAME_PRESETS
            .iter()
            .map(|g| slint::SharedString::from(g.to_string()))
            .collect::<Vec<_>>(),
    )));
    ui.set_file_menu_label(state.tr("menu.file", &[]).into());
    ui.set_game_menu_label(state.tr("menu.game", &[]).into());
    ui.set_view_menu_label(state.tr("menu.view", &[]).into());
    ui.set_help_menu_label(state.tr("menu.help", &[]).into());
    ui.set_file_new_white_label(state.tr("file.new_white", &[]).into());
    ui.set_file_new_black_label(state.tr("file.new_black", &[]).into());
    ui.set_file_new_random_label(state.tr("file.new_random", &[]).into());
    ui.set_file_load_fen_label(state.tr("file.load_fen", &[]).into());
    ui.set_menu_save_game_label(state.tr("menu.save_game", &[]).into());
    ui.set_menu_load_game_label(state.tr("menu.load_game", &[]).into());
    ui.set_file_copy_fen_label(state.tr("file.copy_fen", &[]).into());
    ui.set_file_export_pgn_label(state.tr("file.export_pgn", &[]).into());
    ui.set_file_exit_label(state.tr("file.exit", &[]).into());
    ui.set_view_analysis_label(state.tr("view.auto_analysis", &[]).into());
    ui.set_view_coach_label(state.tr("view.coach", &[]).into());
    ui.set_view_hints_label(state.tr("view.visual_hints", &[]).into());
    ui.set_view_arrows_label(state.tr("view.arrows", &[]).into());
    ui.set_view_move_colors_label(state.tr("view.move_colors", &[]).into());
    ui.set_view_board_3d_label(state.tr("view.board_3d", &[]).into());
    ui.set_view_board_3d_shadows_label(state.tr("view.board_3d_shadows", &[]).into());
    ui.set_view_board_3d_reflections_label(
        state.tr("view.board_3d_reflections", &[]).into(),
    );
    ui.set_view_board_3d_renderer_label(state.tr("view.board_3d_renderer", &[]).into());
    ui.set_help_about_label(state.tr("help.about", &[]).into());
    ui.set_help_log_label(state.tr("help.show_log", &[]).into());
    ui.set_promotion_cancel_label(state.tr("dialog.close", &[]).into());
    ui.set_coach_heading_label(state.tr("view.coach", &[]).into());
    ui.set_thinking_label(state.tr("app.thinking", &[]).into());
    ui.set_score_label(state.tr("app.score", &[]).into());
    ui.set_depth_label(state.tr("app.depth_label", &[]).into());
    ui.set_opening_label(state.tr("app.opening", &[]).into());
    ui.set_material_label(state.tr("app.material", &[]).into());
    ui.set_engine_label(state.tr("app.engine", &[]).into());
    ui.set_nodes_label(state.tr("app.nodes", &[]).into());
    ui.set_elapsed_label(state.tr("app.elapsed", &[]).into());
    ui.set_best_label(state.tr("app.best", &[]).into());
    ui.set_pv_label(state.tr("app.pv", &[]).into());
    ui.set_history_label(state.tr("app.history", &[]).into());
    ui.set_games_label(state.tr("app.games", &[]).into());
    ui.set_budget_label(state.tr("app.budget", &[]).into());
    ui.set_standings_label(state.tr("app.standings", &[]).into());
    ui.set_multicore_label(state.tr("app.multicore", &[]).into());
    ui.set_tip_multicore(state.tr("tip.multicore", &[]).into());
    ui.set_tip_new_game(state.tr("tip.new_game", &[]).into());
    ui.set_tip_undo(state.tr("tip.undo", &[]).into());
    ui.set_tip_flip(state.tr("tip.flip", &[]).into());
    ui.set_tip_hint(state.tr("tip.hint", &[]).into());
    ui.set_tip_play(state.tr("tip.play", &[]).into());
    ui.set_tip_pause(state.tr("tip.pause", &[]).into());
    ui.set_tip_history_back(state.tr("tip.history_back", &[]).into());
    ui.set_tip_history_forward(state.tr("tip.history_forward", &[]).into());
    ui.set_tip_opening_end(state.tr("tip.opening_end", &[]).into());
    ui.set_tip_random_opening(state.tr("tip.random_opening", &[]).into());
    ui.set_tip_board_3d(state.tr("tip.board_3d", &[]).into());
    ui.set_tip_board_3d_shadows(state.tr("tip.board_3d_shadows", &[]).into());
    ui.set_tip_board_3d_reflections(state.tr("tip.board_3d_reflections", &[]).into());
    ui.set_tip_board_3d_renderer(state.tr("tip.board_3d_renderer", &[]).into());
}

pub(super) fn refresh_opp_budget_values(ui: &AppWindow, state: &UiState) {
    let opts: Vec<slint::SharedString> = if state.opp_budget_time {
        // Seconds via the shared budget formatter (owner
        // request): "0.5s", "2s", "16s".
        MATCH_TIME_PRESETS_MS
            .iter()
            .map(|v| {
                slint::SharedString::from(match_mod::format_time_budget(*v))
            })
            .collect()
    } else {
        MATCH_DEPTH_PRESETS
            .iter()
            .map(|v| slint::SharedString::from(v.to_string()))
            .collect()
    };
    ui.set_opp_budget_value_options(slint::ModelRc::new(slint::VecModel::from(opts)));
}
