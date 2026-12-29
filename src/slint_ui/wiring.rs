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
