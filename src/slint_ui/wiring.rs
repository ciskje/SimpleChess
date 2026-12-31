use super::*;

fn copy_to_clipboard(text: &str) {
    match arboard::Clipboard::new() {
        Ok(mut clipboard) => {
            if let Err(e) = clipboard.set_text(text.to_string()) {
                log::add(&format!("clipboard set failed: {e}"));
            }
        }
        Err(e) => log::add(&format!("clipboard unavailable: {e}")),
    }
}

pub(super) fn poll(ui_weak: &slint::Weak<AppWindow>, state: &Rc<RefCell<UiState>>) {
    let Some(ui) = ui_weak.upgrade() else {
        return;
    };
    #[cfg(debug_assertions)]
    handle_debug_messages(&ui, state);
    let mut st = state.borrow_mut();
    // Drain engine-thread events.
    let mut events = Vec::new();
    loop {
        match st.engine_rx.try_recv() {
            Ok(ev) => events.push(ev),
            Err(_) => break,
        }
    }
    for ev in events {
        st.on_engine_event(ev);
    }
    // Drain feedback console commands.
    if let Some(rx) = st.console_rx.clone() {
        // Cap commands handled per poll tick so the UI stays
        // responsive under a flood of console commands.
        let mut handled = 0usize;
        loop {
            if handled >= 16 {
                break;
            }
            handled += 1;
            let msg = {
                let lock = rx.lock().unwrap();
                lock.try_recv()
            };
            match msg {
                Ok(crate::feedback::ConsoleMsg::Line(line)) => {
                    let (out, quit) = st.execute_console(&line);
                    print!("{out}");
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    if quit {
                        let _ = slint::quit_event_loop();
                    }
                }
                Ok(crate::feedback::ConsoleMsg::Request { line, reply }) => {
                    let (out, quit) = st.execute_console(&line);
                    let _ = reply.send(out);
                    if quit {
                        let _ = slint::quit_event_loop();
                    }
                }
                Err(_) => break,
            }
        }
    }
    // Refresh thinking progress from pending searches.
    let mut updates: Vec<(EngineId, u32, u64)> = Vec::new();
    for slot in [&st.analysis_pending, &st.opponent_pending] {
        if let Some(p) = slot {
            if let Ok(g) = p.progress.lock() {
                updates.push((p.engine_id, g.depth, g.nodes));
            }
        }
    }
    for (eid, d, n) in updates {
        if st.thinking_engine == Some(eid) {
            if d > 0 {
                st.search_depth = d;
            }
            st.thinking_nodes = n;
        }
    }
    // The pending opponent search likewise publishes each depth:
    // keep its top for the yellow thinking arrow (displayed
    // evaluation still follows the designated eval engine only).
    let opp_top = st.opponent_pending.as_ref().and_then(|p| {
        let g = p.progress.lock().ok()?;
        (g.depth > 0 && !g.top.is_empty()).then(|| g.top.clone())
    });
    if let Some(top) = opp_top {
        st.opp_live_top = top;
    }
    // Continuous analysis publishes each completed depth live:
    // surface its candidates (score line, PV, chart) immediately
    // instead of waiting for a Done that may never come.
    let live_top: Option<(u32, Vec<Candidate>)> = st
        .analysis_pending
        .as_ref()
        .and_then(|p| p.progress.lock().ok().map(|g| (g.depth, g.top.clone())));
    if let Some((depth, top)) = live_top {
        if depth > 0 && !top.is_empty() && depth >= st.search_depth {
            if let Some(best) = top.first() {
                let score = best.score;
                st.candidates = top;
                st.record_human_eval(score);
            }
        }
    }
    st.write_state_if_changed();
    drop(st);
    {
        let st = state.borrow();
        refresh(&ui, &st);
    }
    state.borrow_mut().persist_window_bounds(&ui);
}

#[cfg(debug_assertions)]
fn handle_debug_messages(ui: &AppWindow, state: &Rc<RefCell<UiState>>) {
    let rx = {
        let st = state.borrow();
        st.debug_rx.clone()
    };
    let Some(rx) = rx else {
        return;
    };
    let mut handled = 0usize;
    loop {
        if handled >= 16 {
            break;
        }
        handled += 1;
        let msg = {
            let lock = rx.lock().unwrap();
            lock.try_recv()
        };
        match msg {
            Ok(crate::feedback::ConsoleMsg::Request { line, reply }) => {
                let (out, quit) = handle_debug_command(ui, state, &line);
                let _ = reply.send(out);
                if quit {
                    let _ = slint::quit_event_loop();
                }
            }
            Ok(crate::feedback::ConsoleMsg::Line(line)) => {
                let (out, quit) = handle_debug_command(ui, state, &line);
                print!("{out}");
                use std::io::Write;
                let _ = std::io::stdout().flush();
                if quit {
                    let _ = slint::quit_event_loop();
                }
            }
            Err(_) => break,
        }
    }
}

#[cfg(debug_assertions)]
fn handle_debug_command(
    ui: &AppWindow,
    state: &Rc<RefCell<UiState>>,
    raw: &str,
) -> (String, bool) {
    let line = raw.trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    if let Some(cmd) = crate::debug_ui::parse_command(line) {
        return (
            crate::debug_ui::execute_with_window(&cmd, ui.window()),
            false,
        );
    }
    let (out, quit) = {
        let mut st = state.borrow_mut();
        st.execute_console(line)
    };
    (out, quit)
}

/// Registers every callback on the main window (`AppWindow`).
/// Extracted verbatim from `run()` (revision LOTTO 2c, step 8): the
/// capture setup lines, the registration order and every closure body
/// are unchanged from the inline wiring this replaces.
pub(super) fn wire_main_window_callbacks(ui: &AppWindow, state: &Rc<RefCell<UiState>>) {
    let ui_weak = ui.as_weak();
    let st_press = state.clone();
    ui.on_square_pressed_at(move |x, y, size| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y, size) {
                st_press.borrow_mut().press_square(idx);
            }
            refresh(&ui, &st_press.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st_rel = state.clone();
    ui.on_square_released_at(move |x, y, size| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y, size) {
                st_rel.borrow_mut().release_square(idx);
            }
            refresh(&ui, &st_rel.borrow());
        }
    });
    // LOT 17B — 3D board pointer surface (View > 3D board). One
    // callback streams the pointer events (kinds documented at the
    // .slint declaration): 0 press, 1 move (orbit while pressed; hover
    // moves are ignored), 2 release, 3 cancel (pointer left the window
    // mid-drag — close the drag without picking). Drag math per spec:
    // azimuth += dx * 0.35, elevation -= dy * 0.25 (drag up raises the
    // camera), clamped/wrapped by Camera::normalized. A release that
    // travelled < 6 px is a click: pick_square maps the pointer into
    // the rendered frame (logical px scaled to the integer render
    // size), the picked square goes through the SAME press/release
    // path as the 2D board (select / move / promotion picker).
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_board_drag(move |x, y, kind| {
        let Some(ui) = ui_weak.upgrade() else {
            return;
        };
        let mut s = st.borrow_mut();
        let mut picked: Option<AppSquare> = None;
        // LOT 29 perf: an orbit move refreshes the board branch
        // alone (see `drag_refresh_board_only`); press/release/
        // cancel keep the full refresh below.
        let board_only = {
            let mut d = s.drag3d.borrow_mut();
            let board_only = drag_refresh_board_only(kind, d.pressed);
            match kind {
                0 => {
                    d.pressed = true;
                    d.start = (x, y);
                    d.last = (x, y);
                    d.total = 0.0;
                }
                1 if d.pressed => {
                    let dx = x - d.last.0;
                    let dy = y - d.last.1;
                    d.last = (x, y);
                    d.total += dx.hypot(dy);
                    let mut cam = *s.camera3d.borrow();
                    cam.azimuth_deg += dx * 0.35;
                    cam.elevation_deg -= dy * 0.25;
                    *s.camera3d.borrow_mut() = cam.normalized();
                }
                2 if d.pressed => {
                    d.pressed = false;
                    if d.total < 6.0 {
                        // Rectangular 3D viewport: scale the pointer
                        // per axis from the TouchArea size to the
                        // rendered frame size.
                        let w = ui.get_board_3d_width();
                        let h = ui.get_board_3d_height();
                        if w > 0.0 && h > 0.0 {
                            let width_px = (w.round() as u32).max(1);
                            let height_px = (h.round() as u32).max(1);
                            let cam = *s.camera3d.borrow();
                            picked = render3d::pick_square(
                                cam,
                                width_px,
                                height_px,
                                x * width_px as f32 / w,
                                y * height_px as f32 / h,
                            );
                        }
                    }
                }
                _ => {
                    d.pressed = false;
                }
            }
            board_only
        };
        if let Some(sq) = picked {
            let idx = s.display_index_of(sq);
            s.press_square(idx);
            s.release_square(idx);
        }
        drop(s);
        if board_only {
            refresh_board(&ui, &st.borrow());
        } else {
            refresh(&ui, &st.borrow());
        }
    });
    // LOT 18 — 3D board mouse wheel (owner request 2026-12-30): the
    // TouchArea `scroll-event` forwards the vertical delta (logical
    // px; one wheel notch arrives as 60 from the winit backend, where
    // a LineDelta of 1.0 is scaled by 60). Zoom is multiplicative and
    // continuous: zoom *= exp(delta * 0.0019), i.e. x1.12 per notch
    // (exp(60 * 0.0019) = 1.12), wheel up (positive delta) zooms in.
    // `Camera::normalized` clamps zoom to [0.55, 3.0]; zoom is session
    // state only and never persisted. The handler is bound to the 3D
    // TouchArea, which is visible only with the 3D board on, so the
    // 2D board and the right-panel column keep their wheel behavior.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_board_wheel(move |delta| {
        let Some(ui) = ui_weak.upgrade() else {
            return;
        };
        let s = st.borrow_mut();
        // LOT 29 perf: a 3D wheel tick changes only the camera
        // zoom (see `wheel_refresh_board_only`).
        let board_only = wheel_refresh_board_only(s.settings.board3d, delta);
        if s.settings.board3d && delta != 0.0 {
            let mut cam = *s.camera3d.borrow();
            cam.zoom *= (delta * 0.0019).exp();
            *s.camera3d.borrow_mut() = cam.normalized();
        }
        drop(s);
        if board_only {
            refresh_board(&ui, &st.borrow());
        } else {
            refresh(&ui, &st.borrow());
        }
    });
    // LOT 30 — panel splitter (owner request 2026-12-30): the
    // .slint TouchArea streams (absolute window x, kind) with the
    // board-drag kind semantics. Down records the x; each move
    // applies its own delta through `panel_width_after_drag`
    // (drag right narrows the panel and widens the board — the
    // window's right edge is fixed), publishes `panel-width` at
    // once and refreshes the board branch alone (the panel texts
    // are pure width bindings; the board size changes). Release
    // (up, or cancel when the pointer leaves the window mid-drag)
    // persists the rounded width once and does a full refresh.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_panel_drag(move |x, kind| {
        let Some(ui) = ui_weak.upgrade() else {
            return;
        };
        let mut moved_width: Option<f32> = None;
        {
            let mut s = st.borrow_mut();
            // The drag fields update in their own scope first (the
            // RefCell borrow would otherwise conflict with the
            // `panel_width`/settings writes below).
            let (delta, persist) = {
                let mut d = s.panel_drag.borrow_mut();
                match kind {
                    0 => {
                        d.pressed = true;
                        d.last_x = x;
                        (None, false)
                    }
                    1 if d.pressed => {
                        let delta = x - d.last_x;
                        d.last_x = x;
                        (Some(delta), false)
                    }
                    2 | 3 if d.pressed => {
                        d.pressed = false;
                        (None, true)
                    }
                    _ => {
                        d.pressed = false;
                        (None, false)
                    }
                }
            };
            if let Some(delta) = delta {
                s.panel_width = panel_width_after_drag(s.panel_width, delta);
                moved_width = Some(s.panel_width);
            }
            if persist {
                s.settings.panel_width = s.panel_width.round().clamp(
                    crate::settings::PANEL_WIDTH_MIN as f32,
                    crate::settings::PANEL_WIDTH_MAX as f32,
                ) as i32;
                s.save_settings();
                log::add(&format!("panel width -> {}", s.settings.panel_width));
            }
        }
        if let Some(w) = moved_width {
            ui.set_panel_width(w);
        }
        if kind == 0 || kind == 1 {
            refresh_board(&ui, &st.borrow());
        } else {
            refresh(&ui, &st.borrow());
        }
    });
    // LOT 30: double-click on the splitter resets the panel to
    // the 372px default and persists it.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_panel_reset(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.panel_width = crate::settings::PANEL_WIDTH_DEFAULT as f32;
            s.settings.panel_width = crate::settings::PANEL_WIDTH_DEFAULT;
            s.save_settings();
            log::add(&format!(
                "panel width -> {} (reset)",
                s.settings.panel_width
            ));
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_board_3d(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.board3d = !s.settings.board3d;
            s.save_settings();
            log::add(&format!("3D board -> {}", s.settings.board3d));
            // Both caches are stale on toggle: clear the 2D square
            // signature and the 3D frame signature (activation forces a
            // fresh render; the Renderer mesh cache is kept — only the
            // signature string is dropped).
            s.squares_sig.replace(String::new());
            s.board3d_sig.replace(String::new());
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    // LOT 21 — 3D shadows/reflections toggles: same pattern as
    // toggle-board-3d (flip + save), plus the frame-signature
    // invalidation so the frame re-renders at once with the
    // setting taken from `settings` in refresh_board.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_board_3d_shadows(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.board3d_shadows = !s.settings.board3d_shadows;
            s.save_settings();
            log::add(&format!("3D shadows -> {}", s.settings.board3d_shadows));
            s.board3d_sig.replace(String::new());
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_board_3d_reflections(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.board3d_reflections = !s.settings.board3d_reflections;
            s.save_settings();
            log::add(&format!(
                "3D reflections -> {}",
                s.settings.board3d_reflections
            ));
            s.board3d_sig.replace(String::new());
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_new_game(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().new_game();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_undo(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().undo();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_flip(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.flipped = !s.settings.flipped;
            // LOT 17B: keep the 3D camera on the flipping player's side.
            // Rotating the azimuth by 180 deg is the trivial consistent
            // mapping — it preserves whatever relative orbit the user set
            // (and a double flip returns to the original azimuth). The
            // camera is only consulted in 3D mode, so rotating it here is
            // a no-op for 2D users.
            {
                let mut cam = *s.camera3d.borrow();
                cam.azimuth_deg += 180.0;
                *s.camera3d.borrow_mut() = cam.normalized();
            }
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_hint(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            if s.can_hint() {
                s.start_analysis(true);
            }
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_mode_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.set_mode(mode_from_index(idx));
        s.menu_models_refresh_ticks.set(2);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_color_changed(move |c| {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.player_color = if c == 1 { PieceColor::Black } else { PieceColor::White };
            s.settings.player_color = if c == 1 { "black" } else { "white" }.into();
            s.save_settings();
            s.new_game();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_opponent_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.opponent_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_analysis_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.analysis_engine_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_multicore_changed(move |checked| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().set_multicore(checked);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_language_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let code = if idx <= 0 {
                "auto"
            } else {
                l10n::CODES.get((idx - 1) as usize).copied().unwrap_or("auto")
            };
            let mut s = st.borrow_mut();
            s.set_language(code);
            s.menu_models_refresh_ticks.set(2);
            drop(s);
            apply_labels(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_theme_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.settings.theme = match idx {
            1 => "light".into(),
            2 => "dark".into(),
            _ => "system".into(),
        };
        s.save_settings();
        s.menu_models_refresh_ticks.set(2);
    });
    // LOT 21 — 3D renderer radio submenu: same one-way repeater +
    // two-tick countdown pattern as Language/Theme (the Muda
    // checkmark quirk), plus the immediate backend publish and
    // frame-signature invalidation inside `set_board3d_renderer`.
    // Like the theme handler, this must NOT call refresh()
    // synchronously: burning a countdown tick inside the menu
    // activation (before Muda observes its checked toggle) makes
    // the rebuild land too early and the re-clicked item loses
    // its checkmark (GUI-verified LOT 21). The 10 ms poll drives
    // both ticks and the frame re-render.
    let st = state.clone();
    ui.on_board_3d_renderer_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.set_board3d_renderer(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_focus_fen(move || {
        st.borrow().open_fen_dialog();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_play(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().trigger_play();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_pause(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.toggle_match_pause();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_match_white_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_white_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_match_black_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_black_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_match_games_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_games = MATCH_GAME_PRESETS.get(idx.max(0) as usize).copied().unwrap_or(2);
        s.settings.match_games = s.match_games;
        s.save_settings();
    });

    // Menu actions (AGENTS.md §Menus).
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_menu_new_game_as(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let color = match idx {
                1 => "black",
                2 => "random",
                _ => "white",
            };
            st.borrow_mut().new_game_as(color);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_menu_open_game_files(move || {
        st.borrow_mut().open_game_files();
    });
    let st = state.clone();
    ui.on_menu_copy_fen(move || {
        let fen = st.borrow().board.to_fen();
        copy_to_clipboard(&fen);
    });
    let st = state.clone();
    ui.on_menu_open_export(move || {
        st.borrow_mut().open_export();
    });
    ui.on_menu_exit(move || {
        let _ = slint::quit_event_loop();
    });
    let st = state.clone();
    ui.on_menu_show_about(move || {
        st.borrow().open_about();
    });
    let st = state.clone();
    ui.on_menu_show_log(move || {
        st.borrow().open_log();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_analysis(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.analysis_on = !s.settings.analysis_on;
            let on = s.settings.analysis_on;
            s.save_settings();
            if on {
                if !(s.mode == Mode::Analysis && s.analysis_pending.is_some()) {
                    s.after_position_change();
                }
            } else if s.mode != Mode::Analysis {
                if let Some(p) = s.analysis_pending.take() {
                    s.latest_analysis.store(0, Ordering::Relaxed);
                    p.cancel.store(true, Ordering::Relaxed);
                }
                s.candidates.clear();
                s.search_depth = 0;
                if s.opponent_pending.is_none() {
                    s.clear_thinking();
                }
            }
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_coach(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.coach_on = !s.settings.coach_on;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_hints(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.show_hints = !s.settings.show_hints;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_arrows(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.show_arrows = !s.settings.show_arrows;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_move_colors(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.move_colors = !s.settings.move_colors;
            s.save_settings();
            log::add(&format!("move colors -> {}", s.settings.move_colors));
            s.squares_sig.replace(String::new());
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });

    // Keyboard shortcuts beyond the menus (FocusScope capture in
    // the .slint) + promotion picker actions.
    let st = state.clone();
    ui.on_escape_pressed(move || {
        st.borrow().close_dialogs();
    });
    let st = state.clone();
    ui.on_f1_pressed(move || {
        st.borrow().toggle_about();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_promotion_picked(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().pick_promotion(idx);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_promotion_cancelled(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().cancel_promotion();
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_speed_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_delay_ms = match idx {
            1 => 500,
            2 => 1500,
            _ => 0,
        };
        s.settings.match_delay_ms = s.match_delay_ms;
        s.save_settings();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_back(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_back();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_forward(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_forward();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_opp_budget_kind_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().budget_kind_changed(idx);
            refresh_opp_budget_values(&ui, &st.borrow());
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_opp_budget_value_changed(move |idx| {
        st.borrow_mut().budget_value_changed(idx);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_opening_end(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_opening_end();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_random_opening(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().play_random_opening();
            refresh(&ui, &st.borrow());
        }
    });
}

/// Registers every callback on the dialog windows. Extracted verbatim
/// from `run()` (revision LOTTO 2c, step 8). `ui` is part of the signature
/// because the FEN-load, error-primary and load-game callbacks refresh the
/// main window (behaviour unchanged).
pub(super) fn wire_dialog_callbacks(
    ui: &AppWindow,
    state: &Rc<RefCell<UiState>>,
    fen_win: &FenDialogWindow,
    error_win: &ErrorWindow,
    about_win: &AboutWindow,
    log_win: &TextWindow,
    export_win: &TextWindow,
    gamefiles_win: &GameFilesWindow,
) {
    let st = state.clone();
    fen_win.on_fen_edited(move |s| {
        st.borrow_mut().fen_input = s.to_string();
    });
    let fw_load = fen_win.as_weak();
    let ui_weak = ui.as_weak();
    let st = state.clone();
    fen_win.on_fen_load(move || {
        let ok = {
            let mut s = st.borrow_mut();
            let fen = s.fen_input.clone();
            s.load_fen(&fen);
            s.engine_status.is_empty()
        };
        if ok {
            if let Some(w) = fw_load.upgrade() {
                let _ = w.hide();
            }
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let fw_close = fen_win.as_weak();
    fen_win.on_close_window(move || {
        if let Some(w) = fw_close.upgrade() {
            let _ = w.hide();
        }
    });

    // Error dialog actions.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    error_win.on_primary(move || {
        {
            let mut s = st.borrow_mut();
            s.apply_error_action();
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    error_win.on_show_log(move || {
        st.borrow().open_log();
    });
    let st = state.clone();
    error_win.on_close_window(move || {
        st.borrow_mut().dismiss_error();
    });

    // About / log / export dialog actions.
    let aw = about_win.as_weak();
    let st = state.clone();
    about_win.on_close_window(move || {
        st.borrow().about_open.set(false);
        if let Some(w) = aw.upgrade() {
            let _ = w.hide();
        }
    });
    let lw = log_win.as_weak();
    log_win.on_close_window(move || {
        if let Some(w) = lw.upgrade() {
            let _ = w.hide();
        }
    });
    let lw = log_win.as_weak();
    log_win.on_copy_text(move || {
        if let Some(w) = lw.upgrade() {
            copy_to_clipboard(&w.get_text());
        }
    });
    let ew = export_win.as_weak();
    export_win.on_close_window(move || {
        if let Some(w) = ew.upgrade() {
            let _ = w.hide();
        }
    });
    let st = state.clone();
    export_win.on_copy_text(move || {
        let text = st.borrow().export_text.clone();
        copy_to_clipboard(&text);
    });

    // Game files dialog actions.
    let gw = gamefiles_win.as_weak();
    gamefiles_win.on_close_window(move || {
        if let Some(w) = gw.upgrade() {
            let _ = w.hide();
        }
    });
    let st = state.clone();
    gamefiles_win.on_game_name_edited(move |text| {
        st.borrow_mut().game_name = text.to_string();
    });
    let st = state.clone();
    gamefiles_win.on_save_game(move || {
        st.borrow_mut().save_game_flow();
    });
    let st = state.clone();
    gamefiles_win.on_overwrite_game(move || {
        st.borrow_mut().overwrite_game();
    });
    let gw = gamefiles_win.as_weak();
    let st = state.clone();
    gamefiles_win.on_cancel_overwrite(move || {
        let mut s = st.borrow_mut();
        s.pending_overwrite = None;
        if let Some(w) = gw.upgrade() {
            s.update_game_files_window(&w);
        }
    });
    let gw = gamefiles_win.as_weak();
    let ui_weak = ui.as_weak();
    let st = state.clone();
    gamefiles_win.on_load_game(move |stem| {
        let ok = st.borrow_mut().load_named(&stem.to_string()).is_ok();
        if ok {
            if let Some(w) = gw.upgrade() {
                let _ = w.hide();
            }
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    gamefiles_win.on_delete_game(move |stem| {
        st.borrow_mut().delete_game_named(&stem.to_string());
    });
}
