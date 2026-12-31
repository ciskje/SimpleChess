    use super::*;

    fn test_move(board: &AppBoard, uci: &str) -> Move {
        board
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == uci)
            .unwrap_or_else(|| panic!("legal test move {uci}"))
    }

    #[test]
    fn about_text_groups_controls_and_engines_by_core_mode() {
        let mut st = UiState::new();
        st.lang = "en".into();
        let text = st.about_text();
        assert!(text.starts_with("Controls\n"), "{text}");
        let engines = text.find("Engines\n").expect("engines section");
        let multi = text.find("Multi-core\n").expect("multi-core heading");
        let single = text.find("Single-core\n").expect("single-core heading");
        assert!(text.find("• Glimmer ⚡").expect("multi-core entry") > multi);
        assert!(text.find("• Argon").expect("single-core entry") > single);
        assert!(engines < multi && multi < single, "{text}");
        let basalt = text.find("• Qwen4 Basalt ⚡").expect("basalt entry");
        assert!(text[basalt..].contains("PVS"), "basalt tags must list PVS: {text}");
        assert!(text[basalt..].contains("transposition table"), "basalt tags must list the TT: {text}");
        let pyroclast = text.find("• Mistral 5 Nano Pyroclast ⚡").expect("pyroclast entry");
        assert!(text[pyroclast..single].contains("alpha-beta"), "pyroclast tags must list alpha-beta: {text}");
        assert!(!text[pyroclast..single].contains("PVS"), "pyroclast has no PVS: {text}");
    }

    #[test]
    fn menu_models_sig_tracks_selection_inputs() {
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.multicore = false;
        st.settings.opponent_engine = "qwen4basaltsc".into();
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.settings.language = "auto".into();
        st.settings.theme = "dark".into();
        st.lang = "en".into();
        let base = menu_models_sig(&st);
        st.mode = Mode::Analysis;
        assert_ne!(menu_models_sig(&st), base, "mode");
        st.mode = Mode::VsEngine;
        st.settings.multicore = true;
        assert_ne!(menu_models_sig(&st), base, "multicore");
        st.settings.multicore = false;
        st.settings.opponent_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "opponent index");
        st.settings.opponent_engine = "qwen4basaltsc".into();
        st.settings.match_white = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "match white index");
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "match black index");
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "analysis auto/index");
        st.settings.analysis_engine = "qwen4basaltsc".into();
        let explicit_base = menu_models_sig(&st);
        st.settings.analysis_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), explicit_base, "analysis index");
        st.settings.analysis_engine = "auto".into();
        st.settings.language = "it".into();
        assert_ne!(menu_models_sig(&st), base, "language index");
        st.settings.language = "auto".into();
        st.settings.theme = "light".into();
        assert_ne!(menu_models_sig(&st), base, "theme index");
        st.settings.theme = "dark".into();
        st.lang = "it".into();
        assert_ne!(menu_models_sig(&st), base, "resolved lang");
        st.lang = "en".into();
        st.settings.board3d_renderer = "gpu".into();
        assert_ne!(menu_models_sig(&st), base, "3D renderer index");
        st.settings.board3d_renderer = "software".into();
        assert_ne!(menu_models_sig(&st), base, "3D renderer software index");
        st.settings.board3d_renderer = "auto".into();
        assert_eq!(menu_models_sig(&st), base, "3D renderer restored");
    }

    #[test]
    fn board3d_renderer_index_and_pref_mapping() {
        assert_eq!(board3d_renderer_index("auto"), 0);
        assert_eq!(board3d_renderer_index("gpu"), 1);
        assert_eq!(board3d_renderer_index("software"), 2);
        assert_eq!(board3d_renderer_index("bogus"), 0, "unknown is Auto");
        assert_eq!(board3d_backend_pref("auto"), render3d::BackendPref::Auto);
        assert_eq!(board3d_backend_pref("gpu"), render3d::BackendPref::Gpu);
        assert_eq!(
            board3d_backend_pref("software"),
            render3d::BackendPref::Software
        );
        assert_eq!(board3d_backend_pref("bogus"), render3d::BackendPref::Auto);
    }

    #[test]
    fn charts_sig_tracks_chart_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.mode = Mode::Tournament;
        st.match_total = 2;
        st.eval_trace.push(10);
        st.material_trace.push(3);
        st.match_records.push(test_record("1-0"));
        let base = charts_signature_of(&st);
        assert_eq!(charts_signature_of(&st), base, "stable while inputs unchanged");

        // Eval trace: push, pop, truncate, in-place rewrite.
        st.eval_trace.push(20);
        assert_ne!(charts_signature_of(&st), base, "eval_trace push");
        st.eval_trace.pop();
        assert_eq!(charts_signature_of(&st), base, "pop restores the base");
        st.eval_trace.truncate(0);
        assert_ne!(charts_signature_of(&st), base, "truncate");
        st.eval_trace.push(10);
        st.eval_trace[0] = -80;
        assert_ne!(charts_signature_of(&st), base, "in-place eval rewrite");
        st.eval_trace[0] = 10;

        // Material trace (match-like branch): same coverage.
        st.material_trace.push(7);
        assert_ne!(charts_signature_of(&st), base, "material_trace push");
        st.material_trace.pop();
        st.material_trace[0] = -3;
        assert_ne!(charts_signature_of(&st), base, "in-place material rewrite");
        st.material_trace[0] = 3;

        // Human-mode traces feed the same chart in human modes. They
        // are hashed regardless of the active mode (the signature must
        // not depend on which branch `current_*_trace` picks), so this
        // detour restores the empty traces afterwards, like the board
        // reset does (`reset_board`), before the `base` comparisons.
        st.mode = Mode::TwoPlayers;
        st.human_eval.push(12);
        st.human_material.push(4);
        let human_base = charts_signature_of(&st);
        assert_eq!(charts_signature_of(&st), human_base, "human traces stable");
        st.human_eval[0] = -12;
        assert_ne!(charts_signature_of(&st), human_base, "human_eval rewrite");
        st.human_eval[0] = 12;
        st.human_material[0] = -4;
        assert_ne!(charts_signature_of(&st), human_base, "human_material rewrite");
        st.human_material[0] = 4;
        st.human_eval.clear();
        st.human_material.clear();
        st.mode = Mode::Tournament;

        // Pinned score series (derived from match_records): in-place
        // result flip changes the points, append adds a point.
        st.match_records[0].result = "0-1";
        assert_ne!(charts_signature_of(&st), base, "in-place series rewrite");
        st.match_records[0].result = "1-0";
        assert_eq!(charts_signature_of(&st), base, "series restored");
        st.match_records.push(test_record("0-1"));
        assert_ne!(charts_signature_of(&st), base, "series point appended");
        st.match_records.pop();

        // Scalars: lang, mode, match_total, pinned eval.
        st.lang = "it".into();
        assert_ne!(charts_signature_of(&st), base, "lang");
        st.lang = "en".into();
        st.mode = Mode::EngineMatch;
        assert_ne!(charts_signature_of(&st), base, "mode");
        st.mode = Mode::Tournament;
        st.match_total = 3;
        assert_ne!(charts_signature_of(&st), base, "match_total");
        st.match_total = 2;
        st.match_eval = Some(Score::Cp(5));
        assert_ne!(charts_signature_of(&st), base, "pinned eval cp");
        st.match_eval = None;
        assert_eq!(charts_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn opening_sig_tracks_history_and_lang() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.history.push("e2e4".into());
        let base = opening_signature_of(&st);
        assert_eq!(opening_signature_of(&st), base, "stable while inputs unchanged");
        st.history.push("e7e5".into());
        assert_ne!(opening_signature_of(&st), base, "history push");
        st.history.pop();
        assert_eq!(opening_signature_of(&st), base, "pop restores the base");
        st.history[0] = "d2d4".into();
        assert_ne!(opening_signature_of(&st), base, "in-place history rewrite");
        st.history[0] = "e2e4".into();
        st.lang = "it".into();
        assert_ne!(opening_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(opening_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn material_sig_tracks_live_board_fen() {
        let mut st = UiState::new();
        let base = material_signature_of(&st);
        assert_eq!(material_signature_of(&st), base, "stable on startpos");
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        )
        .unwrap();
        let moved = material_signature_of(&st);
        assert_ne!(moved, base, "board move");
        // The signature covers the live board only: browsing history
        // sets view_board without changing the material signature
        // (material_info reads `state.board`, never the display board).
        st.view_board = Some(AppBoard::startpos());
        assert_eq!(material_signature_of(&st), moved, "view_board does not feed the sig");
        st.view_board = None;
        st.board = AppBoard::startpos();
        assert_eq!(material_signature_of(&st), base, "board restored");
    }

    #[test]
    fn history_text_sig_tracks_san_and_start_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.san_history.push("e4".into());
        let base = history_text_signature_of(&st);
        assert_eq!(history_text_signature_of(&st), base, "stable while inputs unchanged");
        st.san_history.push("e5".into());
        assert_ne!(history_text_signature_of(&st), base, "san push");
        st.san_history.pop();
        assert_eq!(history_text_signature_of(&st), base, "pop restores the base");
        st.san_history[0] = "d4".into();
        assert_ne!(history_text_signature_of(&st), base, "in-place san rewrite");
        st.san_history[0] = "e4".into();
        st.game_start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1".into();
        assert_ne!(history_text_signature_of(&st), base, "start fen");
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 2;
        assert_ne!(history_text_signature_of(&st), base, "start fullmove");
        st.game_start_fullmove = 1;
        st.lang = "it".into();
        assert_ne!(history_text_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(history_text_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn match_texts_sig_tracks_match_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.mode = Mode::Tournament;
        st.match_total = 2;
        st.match_current = 1;
        let base = match_texts_signature_of(&st);
        assert_eq!(match_texts_signature_of(&st), base, "stable while inputs unchanged");
        st.match_current = 2;
        assert_ne!(match_texts_signature_of(&st), base, "match_current");
        st.match_current = 1;
        st.match_total = 4;
        assert_ne!(match_texts_signature_of(&st), base, "match_total");
        st.match_total = 2;
        st.mode = Mode::EngineMatch;
        assert_ne!(match_texts_signature_of(&st), base, "mode");
        st.mode = Mode::Tournament;
        st.match_white_id = "qwen4basalt";
        assert_ne!(match_texts_signature_of(&st), base, "white engine id");
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = "glimmer";
        assert_ne!(match_texts_signature_of(&st), base, "black engine id");
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.settings.flipped = true;
        assert_ne!(match_texts_signature_of(&st), base, "flipped");
        st.settings.flipped = false;
        st.lang = "it".into();
        assert_ne!(match_texts_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(match_texts_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn labels_sig_tracks_label_inputs() {
        let mut st = UiState::new();
        // Pin every input `labels_signature_of` reads to a known value so
        // the base is well-defined and each single-field change is isolated.
        st.lang = "en".into();
        st.mode = Mode::VsEngine;
        st.match_total = 0;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.player_color = PieceColor::White;
        st.settings.opponent_engine = "qwen4basaltsc".into();
        st.settings.flipped = false;
        let base = labels_signature_of(&st);
        assert_eq!(labels_signature_of(&st), base, "stable while inputs unchanged");
        st.mode = Mode::EngineMatch;
        assert_ne!(labels_signature_of(&st), base, "mode");
        st.mode = Mode::VsEngine;
        st.match_total = 2;
        assert_ne!(labels_signature_of(&st), base, "match_total");
        st.match_total = 0;
        st.match_white_id = "qwen4basalt";
        assert_ne!(labels_signature_of(&st), base, "white match id");
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = "glimmer";
        assert_ne!(labels_signature_of(&st), base, "black match id");
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.settings.match_white = "glimmer".into();
        assert_ne!(labels_signature_of(&st), base, "match_white setting");
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "qwen4basalt".into();
        assert_ne!(labels_signature_of(&st), base, "match_black setting");
        st.settings.match_black = "glimmersc".into();
        st.player_color = PieceColor::Black;
        assert_ne!(labels_signature_of(&st), base, "player color");
        st.player_color = PieceColor::White;
        st.settings.opponent_engine = "glimmer".into();
        assert_ne!(labels_signature_of(&st), base, "opponent engine");
        st.settings.opponent_engine = "qwen4basaltsc".into();
        st.settings.flipped = true;
        assert_ne!(labels_signature_of(&st), base, "flipped");
        st.settings.flipped = false;
        st.lang = "it".into();
        assert_ne!(labels_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(labels_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn speed_sig_tracks_speed_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.match_delay_ms = 0;
        st.match_paused = false;
        let base = speed_signature_of(&st);
        assert_eq!(speed_signature_of(&st), base, "stable while inputs unchanged");
        st.match_delay_ms = 500;
        assert_ne!(speed_signature_of(&st), base, "delay 500");
        st.match_delay_ms = 1500;
        assert_ne!(speed_signature_of(&st), base, "delay 1500");
        st.match_delay_ms = 0;
        st.match_paused = true;
        assert_ne!(speed_signature_of(&st), base, "paused");
        st.match_paused = false;
        st.lang = "it".into();
        assert_ne!(speed_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(speed_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn arrows_sig_tracks_arrow_inputs() {
        let sq = |s: &str| AppSquare::from_uci(s).expect("valid square");
        let none: Option<(AppSquare, AppSquare)> = None;
        let base = arrows_signature_of(none, none, false);
        assert_eq!(
            arrows_signature_of(none, none, false),
            base,
            "stable while inputs unchanged"
        );
        let e2e4: Option<(AppSquare, AppSquare)> = Some((sq("e2"), sq("e4")));
        assert_ne!(arrows_signature_of(e2e4, none, false), base, "board arrow appears");
        assert_ne!(arrows_signature_of(none, e2e4, false), base, "thinking arrow appears");
        let d2d4: Option<(AppSquare, AppSquare)> = Some((sq("d2"), sq("d4")));
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(e2e4, none, false),
            "thinking arrow added"
        );
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(none, d2d4, false),
            "board arrow added"
        );
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, true),
            arrows_signature_of(e2e4, d2d4, false),
            "flipped orientation changes the published paths"
        );
        assert_ne!(
            arrows_signature_of(Some((sq("e2"), sq("e3"))), none, false),
            arrows_signature_of(e2e4, none, false),
            "moving an endpoint changes the sig"
        );
        assert_eq!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(e2e4, d2d4, false),
            "same inputs stay stable"
        );
    }

    #[test]
    fn analysis_auto_follows_second_match_engine() {
        let mut st = UiState::new();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::VsEngine;
        st.settings.multicore = true;
        assert_eq!(st.analysis_engine_id(), "qwen4basalt");
        st.settings.multicore = false;
        assert_eq!(st.analysis_engine_id(), "qwen4basaltsc");
        st.mode = Mode::EngineMatch;
        st.settings.match_white = "qwen4basalt".into();
        st.settings.match_black = "glimmer".into();
        assert_eq!(st.analysis_engine_id(), "glimmer");
        st.mode = Mode::Tournament;
        assert_eq!(st.analysis_engine_id(), "glimmer", "tournament follows match_black too");
        st.mode = Mode::EngineMatch;
        st.settings.analysis_engine = "deepseekv41flash1214".into();
        assert_eq!(st.analysis_engine_id(), "deepseekv41flash1214");
    }

    #[test]
    fn initial_mode_never_starts_frozen_match() {
        assert_eq!(initial_mode("match"), Mode::VsEngine);
        assert_eq!(initial_mode("tournament"), Mode::VsEngine);
        assert_eq!(initial_mode("analysis"), Mode::Analysis);
        assert_eq!(initial_mode("two"), Mode::TwoPlayers);
        assert_eq!(initial_mode("engine"), Mode::VsEngine);
        assert_eq!(initial_mode("bogus"), Mode::VsEngine);
    }

    #[test]
    fn tournament_mode_index_is_4_and_old_indices_unchanged() {
        assert_eq!(mode_index(Mode::VsEngine), 0);
        assert_eq!(mode_index(Mode::EngineMatch), 1);
        assert_eq!(mode_index(Mode::Analysis), 2);
        assert_eq!(mode_index(Mode::TwoPlayers), 3);
        assert_eq!(mode_index(Mode::Tournament), 4);
        assert_eq!(mode_from_index(0), Mode::VsEngine);
        assert_eq!(mode_from_index(1), Mode::EngineMatch);
        assert_eq!(mode_from_index(2), Mode::Analysis);
        assert_eq!(mode_from_index(3), Mode::TwoPlayers);
        assert_eq!(mode_from_index(4), Mode::Tournament);
    }

    #[test]
    fn cached_engine_order_matches_registry() {
        for multicore in [true, false] {
            let cached: Vec<EngineId> = cached_engines()
                .iter()
                .filter(|i| i.multicore == multicore)
                .map(|i| i.id)
                .collect();
            let registry: Vec<EngineId> = engines::engines_for_mode(multicore)
                .into_iter()
                .map(|i| i.id)
                .collect();
            assert_eq!(cached, registry, "multicore={multicore}");
        }
    }

    #[test]
    fn engine_name_of_matches_display_name_and_falls_back_to_id() {
        // Every registered engine resolves to its display name via
        // the cached registry (same result as the uncached lookup).
        for info in engines::all_engines() {
            assert_eq!(engine_name_of(info.id), engines::display_name(&info));
        }
        // Unknown ids fall back to the id itself, as before.
        assert_eq!(engine_name_of("not-an-engine"), "not-an-engine");
    }

    #[test]
    fn error_action_labels_match_sites() {
        assert_eq!(error_action_label("en", &SlintErrorAction::Dismiss), None);
        assert_eq!(
            error_action_label("en", &SlintErrorAction::ResetPosition),
            Some(l10n::tr("en", "app.new_game", &[]))
        );
        assert_eq!(
            error_action_label("en", &SlintErrorAction::FocusFen),
            Some(l10n::tr("en", "dialog.focus_fen", &[]))
        );
    }

    #[test]
    fn arrows_anchor_square_centers_and_end_shaft_at_head_base() {
        let a4 = AppSquare::from_coords(0, 3);
        let b2 = AppSquare::from_coords(1, 1);
        let (line, head) = arrow_commands(a4, b2, false);
        assert!(line.starts_with("M 32.0 288.0 "), "tail at a4 centre: {line}");
        assert!(head.starts_with("M 96.0 416.0 "), "tip at b2 centre: {head}");
        assert!(
            !line.ends_with("96.0 416.0"),
            "shaft must stop at the arrowhead base, not cover its tip: {line}"
        );
        let (flipped_line, flipped_head) = arrow_commands(a4, b2, true);
        assert!(flipped_line.starts_with("M 480.0 224.0 "), "{flipped_line}");
        assert!(flipped_head.starts_with("M 416.0 96.0 "), "{flipped_head}");
    }

    #[test]
    fn chart_commands_shape() {
        assert_eq!(score_commands(&[], 4, 1.0, 328.0, 104.0), "");
        let s = score_commands(&[1.0, 1.5], 4, 2.0, 328.0, 104.0);
        assert!(s.starts_with("M "), "origin move: {s}");
        assert_eq!(s.matches(" L ").count(), 2, "one point per game: {s}");
        assert!(eval_commands(&[100], 328.0, 84.0, 100).starts_with("M 40.0 42.0"));
        let e = eval_commands(&[0, 1500, -1500], 328.0, 84.0, 1500);
        assert_eq!(e.matches(" L ").count(), 3, "origin plus trace points: {e}");
        // Zero value sits at vertical centre (84/2 = 42).
        assert!(e.contains(" 42.0"), "zero at centre: {e}");
        // Shared scale: the material peak drives the axis max, and
        // the material path uses the same geometry as the eval path.
        assert_eq!(eval_chart_max(&[100], &[900]), 900);
        assert_eq!(eval_chart_max(&[], &[]), 100);
        assert_eq!(eval_chart_max(&[150], &[]), 200);
        let mat = eval_commands(&[0, -100], 328.0, 84.0, 900);
        assert_eq!(mat.matches(" L ").count(), 2, "origin plus material points: {mat}");
        // Values beyond the axis scale saturate at the edge (the
        // stored material trace stays unclamped for the legend).
        assert_eq!(
            eval_commands(&[3000], 328.0, 84.0, 1500),
            eval_commands(&[1500], 328.0, 84.0, 1500)
        );
    }

    #[test]
    fn eval_chart_frame_exists_before_first_evaluation() {
        // Always-visible chart (owner request): with no recorded
        // evaluation yet both paths are empty and the axis scale
        // falls back to the ±100 default — the frame still draws.
        let st = UiState::new();
        assert!(st.current_eval_trace().is_empty());
        assert_eq!(st.eval_chart_commands(), "");
        assert_eq!(st.material_chart_commands(), "");
        assert_eq!(
            eval_chart_max(st.current_eval_trace(), st.current_material_trace()),
            100
        );
        assert_eq!(eval_commands(&[], 328.0, 110.0, 100), "");
        assert!(eval_x_ticks(0).is_empty());
    }

    #[test]
    fn eval_x_ticks_are_nice_and_bounded() {
        assert_eq!(eval_x_ticks(0), Vec::<usize>::new());
        assert_eq!(eval_x_ticks(1), vec![0]);
        assert_eq!(eval_x_ticks(2), vec![0, 1]);
        assert_eq!(eval_x_ticks(9), (0..=8).collect::<Vec<_>>());
        assert_eq!(eval_x_ticks(10), vec![0, 2, 4, 6, 8, 9]);
        assert_eq!(eval_x_ticks(100), vec![0, 20, 40, 60, 80, 99]);
        for n in [3usize, 17, 42, 200, 999] {
            let t = eval_x_ticks(n);
            assert!(t.len() <= 10, "n={n} -> {} ticks", t.len());
            assert_eq!(t.first(), Some(&0), "n={n} first tick");
            assert_eq!(t.last(), Some(&(n - 1)), "n={n} last tick");
        }
        // Fractions map the first/last points to the plot edges.
        assert!((eval_x_frac(0, 3) - 40.0 / 328.0).abs() < 1e-6);
        assert!((eval_x_frac(2, 3) - 322.0 / 328.0).abs() < 1e-6);
        assert!((eval_x_frac(0, 1) - 40.0 / 328.0).abs() < 1e-6);
    }

    #[test]
    fn human_material_trace_tracks_eval_plies() {
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.board = AppBoard::startpos();
        // Play 1.e4 e5 2.d4 exd4 without recording, then record once:
        // padded plies must carry the replayed material, not zeros.
        for uci in ["e2e4", "e7e5", "d2d4", "e5d4"] {
            let m = st
                .board
                .legal_moves()
                .into_iter()
                .find(|m| m.uci == uci)
                .expect("legal test move");
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        st.record_human_eval(Score::Cp(-80));
        assert_eq!(
            st.human_material,
            vec![0, 0, 0, 0, -100],
            "exd4 drops White a pawn from ply 4 on"
        );
        assert_eq!(st.human_material.len(), st.human_eval.len(), "parallel traces");
        // Re-recording the same ply replaces, never duplicates.
        st.record_human_eval(Score::Cp(-90));
        assert_eq!(st.human_material, vec![0, 0, 0, 0, -100]);
        assert_eq!(st.human_eval.len(), 5);
    }

    #[test]
    fn thinking_arrow_follows_pending_search() {
        let cand = |uci: &str| Candidate {
            rank: 1,
            score: Score::Cp(30),
            depth: 2,
            move_uci: uci.to_string(),
            pv: vec![uci.to_string()],
        };
        let pending = |engine: EngineId| {
            Some(PendingSearch {
                id: 1,
                engine_id: engine,
                hint: false,
                cancel: Arc::new(AtomicBool::new(false)),
                progress: Arc::new(Mutex::new(ProgressSnap {
                    depth: 1,
                    nodes: 0,
                    top: Vec::new(),
                })),
            })
        };
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.show_hints = true;
        st.board = AppBoard::startpos();
        assert_eq!(st.thinking_arrow_move(), None, "idle: no search, no arrow");
        // Opponent thinking: its live progress top drives the arrow.
        st.opponent_pending = pending("qwen4basalt");
        st.opp_live_top = vec![cand("e2e4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e2").unwrap(), AppSquare::from_uci("e4").unwrap()))
        );
        st.opp_live_top = vec![cand("e2e5")];
        assert_eq!(st.thinking_arrow_move(), None, "illegal candidate never drawn");
        // Analysis thinking (opponent done): the analysis best shows.
        st.opponent_pending = None;
        st.analysis_pending = pending("qwen4basalt");
        st.candidates = vec![cand("d2d4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap()))
        );
        // Search finished (pending cleared — mate early-exit or a
        // fast castling decision): the latest ranking of this
        // position still drives the arrow (owner repro).
        st.analysis_pending = None;
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap())),
            "finished search still shows its best move"
        );
        st.board = AppBoard::from_fen(
            "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        )
        .unwrap();
        st.candidates = vec![cand("e1g1")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e1").unwrap(), AppSquare::from_uci("g1").unwrap())),
            "castling best move gets the arrow"
        );
        st.board = AppBoard::startpos();
        st.candidates = vec![cand("d2d4")];
        // Browsing history and the Visual hints toggle both hide it.
        st.view_ply = Some(0);
        assert_eq!(st.thinking_arrow_move(), None, "hidden while browsing history");
        st.view_ply = None;
        st.settings.show_hints = false;
        assert_eq!(st.thinking_arrow_move(), None, "hidden with visual hints off");
        st.settings.show_hints = true;
        // The dedicated Arrows toggle hides BOTH arrows even with
        // Visual hints on (the hint arrow included); restoring it
        // brings both back.
        st.hint_move = Some("e2e4".to_string());
        assert_eq!(
            st.arrow_move(),
            Some((AppSquare::from_uci("e2").unwrap(), AppSquare::from_uci("e4").unwrap())),
            "hint arrow shows with hints and arrows on"
        );
        st.settings.show_arrows = false;
        assert_eq!(st.thinking_arrow_move(), None, "thinking arrow hidden with arrows off");
        assert_eq!(st.arrow_move(), None, "hint arrow hidden with arrows off");
        st.settings.show_arrows = true;
        st.hint_move = None;
        // Just-played opponent move persists while no current
        // ranking exists (fast think never sampled); a current
        // legal ranking supersedes it.
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        )
        .unwrap();
        st.candidates = vec![cand("e7e5")];
        st.opp_last_arrow = Some((
            AppSquare::from_uci("e7").unwrap(),
            AppSquare::from_uci("e5").unwrap(),
        ));
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e7").unwrap(), AppSquare::from_uci("e5").unwrap())),
            "just-played opponent move stays dashed"
        );
        st.candidates = vec![cand("d2d4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap())),
            "current ranking supersedes the just-played arrow"
        );
        // Matches: latest progress ranking while the runner thinks.
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.thinking_started = Some(Instant::now());
        st.match_candidates = vec![cand("g1f3")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("g1").unwrap(), AppSquare::from_uci("f3").unwrap()))
        );
        st.thinking_started = None;
        assert_eq!(st.thinking_arrow_move(), None, "no match search in flight");
        st.match_running = false;
    }

    #[test]
    fn match_material_trace_tracks_searched_moves_only() {
        let mut st = UiState::new();
        st.mode = Mode::EngineMatch;
        st.match_counter = 3;
        st.board = AppBoard::startpos();
        let mv = |uci: &str, score: Score, book: bool| MatchEventMsg::MovePlayed {
            match_id: 3,
            game_index: 0,
            ply: 0,
            uci: uci.to_string(),
            engine_id: "qwen4basalt",
            nodes: 0,
            score,
            book,
        };
        let ev = |score: Score| MatchEventMsg::MoveEvaluated {
            match_id: 3,
            game_index: 0,
            ply: 0,
            score,
        };
        st.on_match_event(mv("e2e4", Score::Cp(0), true));
        assert!(st.eval_trace.is_empty() && st.material_trace.is_empty(), "book ply untraced");
        // Moves land first (board + provisional score); the trace
        // points follow on the evaluated updates.
        st.on_match_event(mv("e7e5", Score::Cp(10), false));
        assert!(st.eval_trace.is_empty(), "no trace point before evaluation");
        st.on_match_event(ev(Score::Cp(10)));
        st.on_match_event(mv("d2d4", Score::Cp(20), false));
        st.on_match_event(ev(Score::Cp(20)));
        st.on_match_event(mv("e5d4", Score::Cp(-80), false));
        st.on_match_event(ev(Score::Cp(-80)));
        assert_eq!(st.eval_trace, vec![10, 20, -80]);
        assert_eq!(st.material_trace, vec![0, 0, -100], "red line tracks the capture");
    }

    #[test]
    fn square_idx_at_bounds() {
        // 512px board baseline.
        assert_eq!(square_idx_at(0.0, 0.0, 512.0), Some(0));
        assert_eq!(square_idx_at(63.9, 63.9, 512.0), Some(0));
        assert_eq!(square_idx_at(64.0, 0.0, 512.0), Some(1));
        assert_eq!(square_idx_at(511.0, 511.0, 512.0), Some(63));
        assert_eq!(square_idx_at(512.0, 0.0, 512.0), None);
        assert_eq!(square_idx_at(-1.0, 5.0, 512.0), None);
        // Scaled board (owner request 2026-12-16): the click mapping
        // follows the TouchArea size, e.g. an 824px board.
        assert_eq!(square_idx_at(0.0, 0.0, 824.0), Some(0));
        assert_eq!(square_idx_at(102.9, 0.0, 824.0), Some(0), "first cell is 103px");
        assert_eq!(square_idx_at(103.0, 0.0, 824.0), Some(1));
        assert_eq!(square_idx_at(206.0, 0.0, 824.0), Some(2));
        assert_eq!(square_idx_at(823.9, 823.9, 824.0), Some(63));
        assert_eq!(square_idx_at(824.0, 0.0, 824.0), None);
        assert_eq!(square_idx_at(5.0, 5.0, 0.0), None, "empty board never maps");
    }

    #[test]
    fn board_size_tracks_window_and_fixed_charts() {
        // The charts are again the fixed-height (134px) bottom bar,
        // full-width under the board/panel row (owner decision
        // 2026-12-31, restoring the pre-board-enlarge layout). The
        // root vertical budget is back to 322px (24 padding + 30
        // spacing + 38 command + 36 mode + 134 charts + 60 board
        // labels/gaps). Every assertion below passes the 372px
        // default panel width; the width budget remains 489px
        // (751 = 1240 - (372 + 117)).
        // Owner evidence at 1650x1040: by_height=718, by_width=1161.
        assert_eq!(board_size_for(1650.0, 1040.0, false, 372.0), 718.0);
        // Default 1240x820 client: height-limited 498px board.
        assert_eq!(board_size_for(1240.0, 820.0, false, 372.0), 498.0);
        // +100px of window height all goes to the board row; the
        // fixed charts bar does not grow.
        assert_eq!(board_size_for(1240.0, 920.0, false, 372.0), 598.0);
        // Tall owner window 1240x1238: height allows 916 but the
        // 372px panel (width budget 751 = 1240-489) caps it.
        assert_eq!(board_size_for(1240.0, 1238.0, false, 372.0), 751.0);
        // Width-capped: the promotion row reservation does not
        // shrink it further.
        assert_eq!(board_size_for(1240.0, 1238.0, true, 372.0), 751.0);
        // At 1400x1238 without promotion the width budget (911)
        // still caps below the 916 height allowance; with the
        // promotion picker the 60px reservation makes it
        // height-capped at 856.
        assert_eq!(board_size_for(1400.0, 1238.0, false, 372.0), 911.0);
        assert_eq!(board_size_for(1400.0, 1238.0, true, 372.0), 856.0);
        // Minimum clamp in a tiny client area.
        assert_eq!(board_size_for(500.0, 500.0, false, 372.0), 250.0);
    }

    #[test]
    fn board_size_tracks_panel_width() {
        // LOT 30: by_width = width - (panel_width + 117); +100px of
        // panel costs exactly 100px of board when width-capped.
        assert_eq!(board_size_for(1240.0, 1238.0, false, 472.0), 651.0);
        // Widest panel on a tall window.
        assert_eq!(board_size_for(1240.0, 1238.0, false, 520.0), 603.0);
        // Narrowest panel gives the board the most room.
        assert_eq!(board_size_for(1240.0, 1238.0, false, 344.0), 779.0);
        // Persisted mid-range example (450px).
        assert_eq!(board_size_for(1240.0, 1238.0, false, 450.0), 673.0);
        // Minimum 900px window at the widest panel: width allowance
        // 900 - 637 = 263 (above the 250 floor, below the 318
        // height allowance at 640px height with the 322px budget).
        assert_eq!(board_size_for(900.0, 640.0, false, 520.0), 263.0);
        // At the default panel the same window is height-capped:
        // height allowance 640 - 322 = 318, below the 411 width
        // allowance (900 - (372 + 117)).
        assert_eq!(board_size_for(900.0, 640.0, false, 372.0), 318.0);
        // Floor still applies when the width allowance goes negative.
        assert_eq!(board_size_for(500.0, 500.0, false, 520.0), 250.0);
    }

    #[test]
    fn board_3d_viewport_fills_the_board_column() {
        // 2026-12-31 fix: in 3D the viewport takes the width and
        // height budgets independently (1650x1040/372px panel:
        // 1161x718, where the square 2D board is 718x718; 1240x820:
        // 751x498 vs 498x498). The height budget is the same 322px
        // as the square board, so the restored 134px bottom charts
        // bar shortens the viewport height (width unchanged). A
        // tall/narrow window is taller than wide instead of
        // overflowing, and each side keeps the 250px floor. The
        // promotion reservation hits height only.
        assert_eq!(
            board_3d_viewport_for(1650.0, 1040.0, false, 372.0),
            (1161.0, 718.0)
        );
        assert_eq!(
            board_3d_viewport_for(1240.0, 820.0, false, 372.0),
            (751.0, 498.0)
        );
        assert_eq!(
            board_3d_viewport_for(1240.0, 1238.0, false, 372.0),
            (751.0, 916.0)
        );
        assert_eq!(
            board_3d_viewport_for(1240.0, 1238.0, true, 372.0),
            (751.0, 856.0)
        );
        assert_eq!(
            board_3d_viewport_for(500.0, 500.0, false, 372.0),
            (250.0, 250.0)
        );
        assert_eq!(
            board_3d_viewport_for(1240.0, 820.0, false, 472.0),
            (651.0, 498.0)
        );
    }

    #[test]
    fn height_capped_board_group_is_left_aligned() {
        // Owner request 2026-12-31: a wide, height-capped column must not
        // insert the old LOT 30 centering spacer. The right-panel width
        // and splitter inputs remain independent of this zero offset.
        let ui = AppWindow::new().expect("create board layout test window");
        ui.set_board_column_width(832.0);
        ui.set_board_size(498.0);
        assert_eq!(ui.get_board_center_offset(), 0.0, "height-capped group offset");
        assert_eq!(ui.get_board_column_width(), 832.0, "LOT 30 column width");
        assert_eq!(ui.get_board_size(), 498.0, "height-capped board size");
    }

    #[test]
    fn panel_drag_clamps_and_signs() {
        // Drag left (-100): the panel widens by 100.
        assert_eq!(panel_width_after_drag(372.0, -100.0), 472.0);
        // Drag right (+28): the panel narrows to the 344 floor.
        assert_eq!(panel_width_after_drag(372.0, 28.0), 344.0);
        // Dragging past either end stops at the clamp.
        assert_eq!(panel_width_after_drag(372.0, 1000.0), 344.0);
        assert_eq!(panel_width_after_drag(372.0, -1000.0), 520.0);
        assert_eq!(panel_width_after_drag(520.0, -10.0), 520.0);
        assert_eq!(panel_width_after_drag(344.0, 10.0), 344.0);
    }

    #[test]
    fn eval_white_share_from_cp_is_the_logistic_map() {
        // Centre: cp 0 splits the strip evenly.
        assert_eq!(eval_white_share_from_cp(0.0), 0.5);
        // Known points of 1/(1+e^(-cp/500)).
        assert!((eval_white_share_from_cp(500.0) - 0.731_058_6).abs() < 1e-6);
        assert!((eval_white_share_from_cp(800.0) - 0.832_018_4).abs() < 1e-6);
        assert!((eval_white_share_from_cp(-200.0) - 0.401_312_3).abs() < 1e-6);
        // Symmetry: f(cp) + f(-cp) == 1.
        for cp in [100.0, 350.0, 1200.0] {
            let sum = eval_white_share_from_cp(cp) + eval_white_share_from_cp(-cp);
            assert!((sum - 1.0).abs() < 1e-6, "symmetry at {cp}: {sum}");
        }
        // Monotone non-decreasing across the whole range.
        let mut prev = eval_white_share_from_cp(-2000.0);
        for cp in (-2000..=2000).step_by(37) {
            let cur = eval_white_share_from_cp(cp as f32);
            assert!(cur >= prev, "monotone at {cp}: {cur} < {prev}");
            prev = cur;
        }
        // Extremes saturate at the ±1200 clamp (mate scores land
        // far beyond it and pin to the same fractions).
        assert_eq!(
            eval_white_share_from_cp(1200.0),
            eval_white_share_from_cp(999_900.0)
        );
        assert_eq!(
            eval_white_share_from_cp(-1200.0),
            eval_white_share_from_cp(-999_900.0)
        );
        assert!(eval_white_share_from_cp(1200.0) > 0.9);
        assert!(eval_white_share_from_cp(-1200.0) < 0.1);
    }

    #[test]
    fn eval_ticks_match_the_fill_map() {
        // LOT 25 (PLAN §6.2): 0, ±200, ±400, ±600, ±800 cp with
        // pawn-unit labels, each frac from the same pure map the
        // strip fill uses.
        let ticks = eval_ticks();
        let labels: Vec<String> = ticks.iter().map(|t| t.text.to_string()).collect();
        assert_eq!(
            labels,
            ["-8", "-6", "-4", "-2", "0", "+2", "+4", "+6", "+8"]
        );
        for (tick, cp) in ticks.iter().zip([-800, -600, -400, -200, 0, 200, 400, 600, 800]) {
            assert_eq!(
                tick.frac,
                eval_white_share_from_cp(cp as f32),
                "tick {cp}cp"
            );
        }
        // The 0 tick sits at half height; fractions increase with cp.
        assert_eq!(ticks[4].frac, 0.5);
        assert!(ticks.windows(2).all(|w| w[0].frac < w[1].frac));
    }

    #[test]
    fn board_after_ply_replays_history() {
        let hist: Vec<String> = ["e2e4", "e7e5", "g1f3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let (b0, l0) = board_after_ply(start, &hist, 0);
        assert_eq!(b0.to_fen(), start);
        assert!(l0.is_none());
        let (b2, l2) = board_after_ply(start, &hist, 2);
        assert_eq!(
            b2.to_fen(),
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2"
        );
        assert_eq!(l2.unwrap().1.to_uci(), "e5");
        let (b3, _) = board_after_ply(start, &hist, 3);
        assert_eq!(
            b3.piece_at(AppSquare::from_coords(5, 2))
                .map(|(c, _)| format!("{c:?}"))
                .as_deref(),
            Some("White")
        );
    }

    #[test]
    fn adopt_view_truncates_future() {
        let mut st = UiState::new();
        st.game_start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into();
        st.history = ["e2e4", "e7e5", "g1f3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        st.san_history = ["e4", "e5", "Nf3"].iter().map(|s| s.to_string()).collect();
        st.fen_stack = vec![st.game_start_fen.clone(); 3];
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.set_view_ply(1);
        assert_eq!(st.view_ply, Some(1));
        assert_eq!(
            st.display_board().to_fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        st.adopt_view_as_live();
        assert!(st.view_ply.is_none());
        assert_eq!(st.history, ["e2e4"]);
        assert_eq!(st.san_history.len(), 1);
        assert_eq!(st.fen_stack.len(), 1);
        assert_eq!(
            st.board.to_fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        assert_eq!(st.last_move.unwrap().1.to_uci(), "e4");
    }

    #[test]
    fn mode_change_pauses_running_match() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = false;
        st.match_owner_mode = Mode::Tournament;
        st.mode = Mode::Tournament;
        st.set_mode(Mode::VsEngine);
        assert!(st.match_running, "runner must stay alive (paused, not cancelled)");
        assert!(st.match_paused);
        assert!(pause.load(Ordering::Relaxed));
        assert!(st.match_background_frozen());
        st.set_mode(Mode::Tournament);
        assert!(st.match_paused, "switching back keeps the pause");
        assert!(!st.match_background_frozen());
    }

    #[test]
    fn budget_change_pauses_live_runner_and_publishes_live_budget() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        let budget = Arc::new(Mutex::new(MatchBudget::FixedDepth(2)));
        st.match_budget = Some(budget.clone());
        st.opp_budget_time = false;
        st.opp_depth = 2;
        st.opp_time_ms = 1000;
        // Re-selecting the current value (depth preset idx 1 = 2) is a no-op.
        st.budget_value_changed(1);
        assert!(!st.match_paused, "same budget value must not pause");
        assert!(!pause.load(Ordering::Relaxed));
        // A real change (idx 2 = depth 4) pauses and publishes live.
        st.budget_value_changed(2);
        assert!(st.match_paused, "budget change pauses the live runner");
        assert!(pause.load(Ordering::Relaxed));
        assert_eq!(*budget.lock().unwrap(), MatchBudget::FixedDepth(4));
        // Kind change while paused: the live budget follows, still paused.
        st.budget_kind_changed(1);
        assert!(st.match_paused);
        assert_eq!(*budget.lock().unwrap(), MatchBudget::FixedTimeMs(1000));
        // Resume via Play: unpaused, the new budget governs the next move.
        st.trigger_play();
        assert!(!st.match_paused, "Play resumes after a budget pause");
        assert!(!pause.load(Ordering::Relaxed));
    }

    #[test]
    fn budget_change_restarts_pending_opponent_search_in_vs_engine() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::VsEngine;
        st.player_color = PieceColor::White;
        st.board =
            AppBoard::from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
                .unwrap();
        st.opp_budget_time = false;
        st.opp_depth = 2;
        st.opp_time_ms = 1000;
        st.after_position_change();
        let first = st
            .opponent_pending
            .as_ref()
            .expect("opponent search pending")
            .id;
        st.budget_value_changed(2); // depth 2 -> 4
        let second = st
            .opponent_pending
            .as_ref()
            .expect("opponent search restarted with the new budget")
            .id;
        assert_ne!(first, second, "budget change restarts the pending search");
        st.cancel_searches();
    }

    #[test]
    fn leaving_engine_match_stops_single_game_and_keeps_undoable_board() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::TwoPlayers;
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        // Simulate a live single-game runner without a thread: Engine
        // vs Engine handover on the current position.
        st.mode = Mode::EngineMatch;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.match_counter += 1;
        st.preserve_history_for_next_game = true;
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4basaltsc".into(),
            black: "glimmersc".into(),
            fen: "unused".into(),
        });
        for (ply, uci) in [(2u32, "b1c3"), (3, "b8c6")] {
            st.on_match_event(MatchEventMsg::MovePlayed {
                match_id: st.match_counter,
                game_index: 0,
                ply,
                uci: uci.into(),
                engine_id: if ply == 2 { "qwen4basaltsc" } else { "glimmersc" }.into(),
                nodes: 0,
                score: Score::Cp(0),
                book: false,
            });
        }
        let fen_before_leave = st.board.to_fen();
        let hist_before_leave = st.history.len();
        assert_eq!(hist_before_leave, 4);
        st.set_mode(Mode::TwoPlayers);
        assert!(!st.match_running, "single-game runner stops on leaving EngineMatch");
        assert!(!st.match_paused);
        assert!(!pause.load(Ordering::Relaxed));
        assert!(!st.match_background_frozen(), "human mode is not frozen");
        assert_eq!(st.board.to_fen(), fen_before_leave, "position preserved");
        assert_eq!(st.history.len(), hist_before_leave, "move list preserved");
        assert!(!st.board.is_checkmate(), "sanity: board not terminal");
        assert!(st.can_user_move(), "human can move right away");
        st.undo();
        assert_eq!(st.history.len(), hist_before_leave - 1);
        let (expected, _) = board_after_ply(&st.game_start_fen, &st.history, st.history.len());
        assert_eq!(st.board.to_fen(), expected.to_fen(), "Undo restores exact position");
        assert_eq!(st.fen_stack.len(), st.history.len(), "fen_stack stays aligned");

        // A Tournament series still pauses in the background and keeps
        // the human mode frozen (Undo is a no-op until resumed/stopped).
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused, "Tournament runner pauses");
        assert!(pause.load(Ordering::Relaxed));
        assert!(st.match_background_frozen());
        assert!(!st.can_user_move());
        let before = st.history.len();
        st.undo();
        assert_eq!(st.history.len(), before, "Undo blocked by background Tournament");
        assert!(st.pause_enabled());
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn consistent_book_lines_follow_history_prefix() {
        let mut st = UiState::new();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.history = vec!["e2e4".into()];
        assert_eq!(st.consistent_book_lines().len(), 4);
        st.history = vec![
            "e2e4".into(),
            "e7e5".into(),
            "g1f3".into(),
            "b8c6".into(),
            "f1b5".into(),
            "a7a6".into(),
        ];
        assert!(
            st.consistent_book_lines().is_empty(),
            "full line played: nothing remaining"
        );
        st.history = vec!["a2a3".into()];
        assert!(st.consistent_book_lines().is_empty());
    }

    #[test]
    fn play_is_enabled_when_idle_and_no_background_runner() {
        let mut st = UiState::new();
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = false;
        st.match_paused = false;
        for mode in [
            Mode::VsEngine,
            Mode::Analysis,
            Mode::TwoPlayers,
            Mode::EngineMatch,
            Mode::Tournament,
        ] {
            st.mode = mode;
            assert!(st.play_enabled(), "Play enabled when idle ({mode:?})");
        }
        // Paused in its owner mode: Play resumes (live runner).
        for owner in [Mode::EngineMatch, Mode::Tournament] {
            st.mode = owner;
            st.match_owner_mode = owner;
            st.match_running = true;
            st.match_paused = true;
            assert!(st.play_enabled(), "Play resumes the paused owner ({owner:?})");
        }
        // Running unpaused in the owner mode: Play disabled.
        st.mode = Mode::EngineMatch;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        assert!(!st.play_enabled(), "disabled while running unpaused");
        // Background Tournament runner (mode switched away): frozen
        // board blocks Play.
        st.match_owner_mode = Mode::Tournament;
        st.mode = Mode::Tournament;
        assert!(!st.play_enabled(), "running unpaused in Tournament owner");
        st.mode = Mode::Analysis;
        assert!(st.match_background_frozen());
        assert!(!st.play_enabled(), "blocked by the background-frozen runner");
        st.match_paused = true;
        assert!(
            !st.play_enabled(),
            "a paused background runner still blocks Play in another mode"
        );
        st.mode = Mode::Tournament;
        assert!(st.play_enabled(), "back in the owner mode Play resumes");
    }

    #[test]
    fn pause_stays_active_for_background_match() {
        let mut st = UiState::new();
        // Idle human mode: pause is off.
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = false;
        assert!(!st.pause_enabled());
        // Paused background match (mode switched away): Pause stays
        // active and Play is blocked by the frozen board.
        st.match_running = true;
        st.match_paused = true;
        assert!(st.pause_enabled(), "Pause toggles a paused match");
        assert!(!st.play_enabled(), "Play cannot resume a background runner");
        st.match_paused = false;
        assert!(st.pause_enabled());
        // In Tournament too, Pause stays active while its runner runs.
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        assert!(st.pause_enabled());
        st.match_running = false;
        assert!(!st.pause_enabled(), "idle Tournament has no live runner to pause");
        for mode in [
            Mode::VsEngine,
            Mode::Analysis,
            Mode::TwoPlayers,
            Mode::EngineMatch,
        ] {
            st.mode = mode;
            st.match_running = true;
            assert!(st.pause_enabled(), "Pause controls any live match ({mode:?})");
        }
    }

    #[test]
    fn toggle_pause_resumes_background_match_into_match_mode() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        let pause = Arc::new(AtomicBool::new(true));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = true;
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.toggle_match_pause();
        assert_eq!(
            st.mode,
            Mode::Tournament,
            "resume returns to the tournament view"
        );
        assert!(!st.match_paused, "toggle resumes");
        assert!(!pause.load(Ordering::Relaxed));
        st.toggle_match_pause();
        assert!(st.match_paused, "second toggle pauses again");
        assert!(pause.load(Ordering::Relaxed));
        st.match_running = false;
        st.toggle_match_pause();
        assert!(st.match_paused, "no-op without a running match");
        // A paused Tournament background runner resumes into Tournament.
        let pause = Arc::new(AtomicBool::new(true));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = true;
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.toggle_match_pause();
        assert_eq!(
            st.mode,
            Mode::Tournament,
            "resume returns to the tournament view"
        );
        assert!(!st.match_paused);
        assert!(!pause.load(Ordering::Relaxed));
    }

    fn prepare_play_test_state() -> UiState {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.player_color = PieceColor::White;
        st.opp_budget_time = true;
        st.opp_time_ms = 1;
        st.match_delay_ms = 0;
        st.match_running = false;
        st.match_paused = false;
        st.board = AppBoard::startpos();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 1;
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        st
    }

    #[test]
    fn play_in_engine_match_continues_current_game_preserving_history() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::Analysis;
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        let history_len = st.history.len();
        let fen = st.board.to_fen();
        let start_fen = st.game_start_fen.clone();
        let start_fullmove = st.game_start_fullmove;
        st.trigger_play();
        assert_eq!(st.mode, Mode::EngineMatch, "Play switches human modes to EngineMatch");
        assert!(st.match_running);
        assert_eq!(st.match_total, 1, "one continued game");
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert!(st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), fen, "position kept");
        assert_eq!(st.history.len(), history_len, "history kept");
        // Simulated GameStarted for the continuation must not wipe it.
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4basaltsc",
            black: "glimmersc",
            fen: fen.clone(),
        });
        assert_eq!(st.history.len(), history_len, "prior moves preserved");
        assert_eq!(st.san_history.len(), history_len);
        assert_eq!(st.game_start_fen, start_fen);
        assert_eq!(st.game_start_fullmove, start_fullmove);
        assert_eq!(st.board.to_fen(), fen);
        assert!(!st.preserve_history_for_next_game, "one-shot flag cleared");
        st.stop_match_internal();
    }

    #[test]
    fn play_in_engine_match_at_startpos_starts_one_fresh_game() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::EngineMatch;
        st.preserve_history_for_next_game = false;
        st.trigger_play();
        assert_eq!(st.mode, Mode::EngineMatch);
        assert!(st.match_running);
        assert_eq!(st.match_total, 1, "fresh single game");
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert!(!st.preserve_history_for_next_game, "no continuation at startpos");
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4basaltsc",
            black: "glimmersc",
            fen: AppBoard::startpos().to_fen(),
        });
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        st.stop_match_internal();
    }

    #[test]
    fn play_on_terminal_board_starts_fresh_single_game() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::EngineMatch;
        let mate_fen = "4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1";
        st.board = AppBoard::from_fen(mate_fen).unwrap();
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        assert!(st.is_game_over());
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_total, 1);
        assert!(!st.preserve_history_for_next_game, "terminal board is not continued");
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4basaltsc",
            black: "glimmersc",
            fen: AppBoard::startpos().to_fen(),
        });
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "fresh game clears the old history");
        st.stop_match_internal();
    }

    #[test]
    fn play_from_human_modes_switches_to_engine_match_and_continues() {
        for mode in [Mode::VsEngine, Mode::Analysis, Mode::TwoPlayers] {
            let mut st = prepare_play_test_state();
            st.mode = mode;
            for uci in ["e2e4", "e7e5"] {
                let m = test_move(&st.board, uci);
                assert!(st.play_recorded(m, true), "played {uci}");
            }
            let fen = st.board.to_fen();
            let history_len = st.history.len();
            st.trigger_play();
            assert_eq!(
                st.mode,
                Mode::EngineMatch,
                "Play from {mode:?} switches to EngineMatch"
            );
            assert!(st.match_running, "runner started from {mode:?}");
            assert_eq!(st.match_total, 1, "single continued game from {mode:?}");
            assert_eq!(st.match_owner_mode, Mode::EngineMatch);
            assert!(st.preserve_history_for_next_game);
            assert_eq!(st.board.to_fen(), fen, "position kept from {mode:?}");
            assert_eq!(st.history.len(), history_len, "history kept from {mode:?}");
            st.stop_match_internal();
        }
    }

    #[test]
    fn play_in_tournament_starts_fresh_series_from_startpos() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        let m = test_move(&st.board, "e2e4");
        assert!(st.play_recorded(m, true));
        st.trigger_play();
        assert_eq!(st.mode, Mode::Tournament, "Tournament Play stays in Tournament");
        assert!(st.match_running);
        assert_eq!(st.match_total, 4, "series length from the Games selector");
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "fresh series starts from a clean board");
        st.stop_match_internal();
    }

    #[test]
    fn match_engine_change_restarts_running_single_game() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        assert!(!old_cancel.load(Ordering::Relaxed));
        // Simulate an in-progress game and stale series state.
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        st.fen_stack = vec![AppBoard::startpos().to_fen()];
        st.match_records = vec![test_record("1-0")];
        st.preserve_history_for_next_game = true;
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        let new_white_idx = engine_index("argon", false);
        st.match_white_changed(new_white_idx);
        assert_eq!(st.settings.match_white, "argon");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        assert_eq!(st.match_white_id, "argon");
        assert_eq!(st.match_black_id, "glimmersc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed), "old runner cancelled");
        assert!(!st.match_paused, "restarted match runs unpaused");
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        assert!(st.san_history.is_empty());
        assert!(st.fen_stack.is_empty());
        assert!(st.match_records.is_empty());
        // Stale events from the cancelled runner are discarded after a
        // restart (old match id).
        st.on_match_event(MatchEventMsg::MovePlayed {
            match_id: old_counter,
            game_index: 0,
            ply: 99,
            uci: "a2a3".into(),
            engine_id: "qwen4basaltsc".into(),
            nodes: 0,
            score: Score::Cp(0),
            book: false,
        });
        st.on_match_event(MatchEventMsg::Ended {
            match_id: old_counter,
            games: vec![test_record("0-1")],
        });
        assert!(st.match_running, "live restarted match still running");
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "stale move ignored");
        assert!(st.match_records.is_empty(), "stale series end ignored");
        // Re-selecting the active engine does not restart again.
        let counter_after_restart = st.match_counter;
        let current_cancel = st.match_cancel.clone().expect("new cancel token");
        st.match_white_changed(new_white_idx);
        assert_eq!(st.match_counter, counter_after_restart, "same selection is a no-op");
        assert!(!current_cancel.load(Ordering::Relaxed), "live runner untouched");
        st.stop_match_internal();

        // Idle EngineMatch (no runner): selection updates settings only.
        let mut idle = prepare_play_test_state();
        idle.settings.multicore = false;
        idle.settings.match_white = "qwen4basaltsc".into();
        idle.settings.match_black = "glimmersc".into();
        idle.mode = Mode::EngineMatch;
        idle.match_running = false;
        idle.match_counter = 0;
        idle.match_cancel = None;
        idle.match_white_changed(new_white_idx);
        assert_eq!(idle.settings.match_white, "argon");
        assert!(!idle.match_running, "idle match is not started");
        assert_eq!(idle.match_counter, 0, "no runner launched");
    }

    #[test]
    fn match_engine_change_restarts_running_tournament() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert_eq!(st.match_total, 4);
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        // Stale series progress before the change.
        st.match_records = vec![test_record("1-0")];
        st.match_current = 2;
        st.history = vec!["e2e4".into()];
        let new_black_idx = engine_index("argon", false);
        st.match_black_changed(new_black_idx);
        assert_eq!(st.settings.match_black, "argon");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert_eq!(st.match_total, 4, "fresh series keeps the configured Games count");
        assert_eq!(st.match_black_id, "argon");
        assert_eq!(st.match_white_id, "qwen4basaltsc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed), "old series cancelled");
        assert!(!st.match_paused);
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        assert!(st.match_records.is_empty(), "standings reset");
        assert_eq!(st.match_current, 0);
        st.stop_match_internal();
    }

    #[test]
    fn match_engine_change_leaves_background_frozen_tournament_alone() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused);
        assert_eq!(st.mode, Mode::Analysis);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(st.match_background_frozen());
        let counter = st.match_counter;
        let pause = st.match_pause.clone().expect("pause flag");
        let old_cancel = st.match_cancel.clone().expect("cancel token");
        let new_white_idx = engine_index("argon", false);
        st.match_white_changed(new_white_idx);
        assert_eq!(st.settings.match_white, "argon", "setting still updates");
        assert_eq!(st.match_counter, counter, "background runner not restarted");
        assert_eq!(st.match_white_id, "qwen4basaltsc", "live runner keeps old engine");
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(st.match_running && st.match_paused);
        assert!(pause.load(Ordering::Relaxed), "pause flag untouched");
        assert!(!old_cancel.load(Ordering::Relaxed), "runner not cancelled");
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn opponent_engine_change_restarts_pending_search_only_on_opponent_turn() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.analysis_engine = "auto".into();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.settings.opponent_engine = "qwen4basaltsc".into();
        st.mode = Mode::VsEngine;
        st.player_color = PieceColor::White;
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        st.after_position_change();
        let old = st.opponent_pending.as_ref().expect("pending opponent search");
        let old_id = old.id;
        let old_cancel = old.cancel.clone();
        assert_eq!(old.engine_id, "qwen4basaltsc");
        let second_idx = engine_index("argon", false);
        st.opponent_changed(second_idx);
        assert_eq!(st.settings.opponent_engine, "argon");
        assert!(old_cancel.load(Ordering::Relaxed), "old opponent search cancelled");
        let new = st.opponent_pending.as_ref().expect("restarted opponent search");
        assert_ne!(new.id, old_id);
        assert_eq!(new.engine_id, "argon");
        assert!(!new.cancel.load(Ordering::Relaxed));
        assert!(st.request_counter >= new.id);
        // Re-selecting the same Analysis engine does not restart the
        // pending opponent search.
        let pending_id = new.id;
        let pending_cancel = new.cancel.clone();
        st.analysis_engine_changed(-1);
        assert_eq!(
            st.opponent_pending.as_ref().map(|p| p.id),
            Some(pending_id),
            "same analysis engine keeps pending search"
        );
        assert!(!pending_cancel.load(Ordering::Relaxed));
        st.cancel_searches();

        // Human's turn: selection updates settings without a search.
        st.board = AppBoard::startpos();
        let third_idx = engine_index("glimmersc", false);
        st.opponent_changed(third_idx);
        assert_eq!(st.settings.opponent_engine, "glimmersc");
        assert!(st.opponent_pending.is_none(), "no search on human turn");

        // Terminal position with the opponent side to move: no search either.
        st.board = AppBoard::from_fen("4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1").unwrap();
        assert!(st.is_game_over());
        assert_ne!(st.board.turn(), st.player_color);
        let fourth_idx = engine_index("qwen4basaltsc", false);
        st.opponent_changed(fourth_idx);
        assert_eq!(st.settings.opponent_engine, "qwen4basaltsc");
        assert!(st.opponent_pending.is_none(), "no search on a finished game");
        st.cancel_searches();
    }

    #[test]
    fn analysis_engine_change_updates_live_match_evaluator() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        let arc = st.match_eval_engine.clone().expect("live evaluator Arc");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto resolves to match_black in a match"
        );
        let idx = engine_index("argon", false);
        st.analysis_engine_changed(idx);
        assert_eq!(st.settings.analysis_engine, "argon");
        assert_eq!(*arc.lock().unwrap(), "argon", "live evaluator switched");
        st.analysis_engine_changed(-1);
        assert_eq!(st.settings.analysis_engine, "auto");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto resolves to match_black again"
        );
        assert!(st.match_running);
        st.stop_match_internal();
        assert!(st.match_eval_engine.is_none(), "stopped runner clears the evaluator Arc");
    }

    #[test]
    fn multicore_toggle_restarts_running_match_and_syncs_evaluator() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = true;
        st.settings.match_white = "qwen4basalt".into();
        st.settings.match_black = "glimmer".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_white_id, "qwen4basalt");
        assert_eq!(st.match_black_id, "glimmer");
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        st.set_multicore(false);
        assert_eq!(st.settings.match_white, "qwen4basaltsc");
        assert_eq!(st.settings.match_black, "glimmersc");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        assert_eq!(st.match_white_id, "qwen4basaltsc");
        assert_eq!(st.match_black_id, "glimmersc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed));
        let arc = st.match_eval_engine.clone().expect("fresh evaluator Arc");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto evaluator follows the new match_black"
        );
        st.stop_match_internal();
    }

    #[test]
    fn background_paused_tournament_evaluator_stays_on_runner_black_engine() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4basaltsc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused);
        assert!(st.match_background_frozen());
        assert_eq!(st.match_black_id, "glimmersc");
        let arc = st.match_eval_engine.clone().expect("live evaluator Arc");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "auto follows runner black");
        // Re-selecting Auto while background-paused keeps the runner's black.
        st.analysis_engine_changed(-1);
        assert_eq!(st.settings.analysis_engine, "auto");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "Auto keeps runner black");
        // Explicit analysis engine still applies globally.
        let argon_idx = engine_index("argon", false);
        st.analysis_engine_changed(argon_idx);
        assert_eq!(st.settings.analysis_engine, "argon");
        assert_eq!(*arc.lock().unwrap(), "argon", "explicit engine applies");
        st.analysis_engine_changed(-1);
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "back to runner black");
        // Toggling Multi-core while frozen keeps auto on the old runner pair.
        st.set_multicore(true);
        assert_eq!(st.settings.match_white, "qwen4basalt");
        assert_eq!(st.settings.match_black, "glimmer");
        assert_eq!(st.match_black_id, "glimmersc", "frozen runner keeps old pair");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "auto still follows runner black");
        assert!(st.match_background_frozen());
        st.set_mode(Mode::Tournament);
        assert!(!st.match_background_frozen());
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "still runner black on return");
        st.toggle_match_pause();
        assert!(!st.match_paused);
        assert_eq!(*arc.lock().unwrap(), "glimmersc");
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn turn_highlight_and_cpu_spinner_predicates() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        // Startpos, White to move: only White is highlighted.
        st.mode = Mode::VsEngine;
        assert!(st.turn_highlight(PieceColor::White));
        assert!(!st.turn_highlight(PieceColor::Black));
        // VsEngine: Black is the CPU but not thinking on White's turn.
        assert!(st.side_is_cpu(PieceColor::Black));
        assert!(!st.side_is_cpu(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::Black));
        // EngineMatch running unpaused: side to move spins.
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        assert!(st.cpu_thinking(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::Black));
        st.match_paused = true;
        assert!(!st.cpu_thinking(PieceColor::White), "paused match never spins");
        // Human modes: no CPU side at all.
        st.mode = Mode::Analysis;
        st.match_paused = false;
        assert!(!st.side_is_cpu(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::White));
        // Spinner step always lands in 0..8.
        let s = st.spinner_step();
        assert!((0..8).contains(&s), "step {s} in range");
    }

    #[test]
    fn pinned_eval_cp_shows_signed_centipawns() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::VsEngine;
        assert_eq!(st.pinned_eval_cp(), None, "no candidates, no match eval");
        let cand = |cp: i32| Candidate {
            rank: 1,
            score: Score::Cp(cp),
            depth: 4,
            move_uci: "e2e4".to_string(),
            pv: vec!["e2e4".to_string()],
        };
        st.candidates = vec![cand(45)];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("+45"));
        st.candidates = vec![cand(-120)];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("-120"));
        st.candidates = vec![Candidate {
            rank: 1,
            score: Score::Mate(5),
            depth: 4,
            move_uci: "e2e4".to_string(),
            pv: vec!["e2e4".to_string()],
        }];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("M5"));
        // Match mode falls back to the runner eval.
        st.candidates.clear();
        st.mode = Mode::EngineMatch;
        st.match_eval = Some(Score::Cp(30));
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("+30"));
    }

    #[test]
    fn hint_uses_the_header_budget_except_in_two_players() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        // Depth budget: the Hint searches exactly that depth
        // (10s ceiling from the runner mapping).
        st.opp_budget_time = false;
        st.opp_depth = 8;
        for mode in [Mode::VsEngine, Mode::Analysis, Mode::EngineMatch] {
            st.mode = mode;
            assert_eq!(st.hint_params(), (8, 10_000), "budget depth in {mode:?}");
            assert_eq!(st.budget(), MatchBudget::FixedDepth(8));
        }
        // Time budget: depth cap 64 with the chosen deadline.
        st.opp_budget_time = true;
        st.opp_time_ms = 2000;
        st.mode = Mode::Analysis;
        assert_eq!(st.hint_params(), (64, 2000));
        // TwoPlayers has no budget UI: fixed suggestion budget.
        st.mode = Mode::TwoPlayers;
        assert_eq!(st.hint_params(), (4, 1500));
    }

    #[test]
    fn square_coord_labels_edges_only() {
        assert_eq!(square_coord(0, 7, true, false), "8");
        assert_eq!(square_coord(3, 0, false, true), "d");
        assert_eq!(square_coord(0, 0, true, true), "a1");
        assert_eq!(square_coord(7, 7, true, true), "h8");
        assert_eq!(square_coord(4, 4, false, false), "");
    }

    #[test]
    fn analysis_mode_always_searches_regardless_of_analysis_toggle() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.match_running = false;
        st.match_paused = false;
        st.board = AppBoard::startpos();
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        st.mode = Mode::TwoPlayers;
        // Entering Analysis starts analysis even with the toggle off.
        st.set_mode(Mode::Analysis);
        assert!(st.analysis_pending.is_some(), "set_mode(Analysis) starts analysis");
        assert!(st.thinking_engine.is_some(), "Analysis publishes its thinking engine");
        // Any position change restarts analysis unconditionally.
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_some(), "position change starts analysis");
        assert!(st.thinking_engine.is_some());
        // User moves in Analysis mode also restart it with the toggle off.
        st.apply_user_move(test_move(&st.board, "e2e4"));
        assert!(st.analysis_pending.is_some(), "user move starts analysis");
        assert!(st.thinking_engine.is_some());
        // Each new search resets nodes, book flag, timer and depth cap.
        st.thinking_nodes = 1234;
        st.book_active = true;
        st.thinking_started = None;
        st.apply_user_move(test_move(&st.board, "e7e5"));
        assert_eq!(st.thinking_nodes, 0, "node count resets on a new search");
        assert!(!st.book_active, "book flag resets on a new search");
        assert!(st.thinking_started.is_some(), "elapsed timer restarts");
        assert_eq!(st.thinking_max_depth, 64, "continuous analysis depth cap");
        // VsEngine on the human's turn respects analysis_on == false.
        st.set_mode(Mode::VsEngine);
        st.board = AppBoard::startpos();
        st.player_color = PieceColor::White;
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_none(), "VsEngine human turn: no analysis");
        assert!(st.thinking_engine.is_none(), "VsEngine human turn: no thinking state");
        // TwoPlayers never starts automatic analysis.
        st.board = AppBoard::startpos();
        st.set_mode(Mode::TwoPlayers);
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_none(), "TwoPlayers: no automatic analysis");
        assert!(st.thinking_engine.is_none());
    }

    #[test]
    fn mode_and_position_changes_clear_stale_thinking_state() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.match_running = false;
        st.match_paused = false;
        let poison = |st: &mut UiState| {
            st.mode = Mode::EngineMatch;
            st.board = AppBoard::startpos();
            st.thinking_engine = Some("argon");
            st.thinking_nodes = 1_632_256;
            st.thinking_max_depth = 5;
            st.search_depth = 5;
            st.thinking_started = None;
            st.book_active = true;
        };
        let assert_cleared = |st: &UiState, label: &str| {
            assert_eq!(st.thinking_engine, None, "{label}: thinking engine");
            assert_eq!(st.thinking_nodes, 0, "{label}: node count");
            assert_eq!(st.search_depth, 0, "{label}: search depth");
            assert_eq!(st.thinking_max_depth, 0, "{label}: max depth");
            assert!(!st.book_active, "{label}: book flag");
            assert!(st.thinking_started.is_none(), "{label}: timer");
        };
        // Leaving a finished match for TwoPlayers clears the leftovers.
        poison(&mut st);
        st.set_mode(Mode::TwoPlayers);
        assert_cleared(&st, "to TwoPlayers");
        // VsEngine on the human's turn with analysis off is idle too.
        poison(&mut st);
        st.set_mode(Mode::VsEngine);
        assert_cleared(&st, "to VsEngine");
        // Analysis on a terminal position starts no search and clears.
        poison(&mut st);
        st.board = AppBoard::from_fen("4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1").unwrap();
        st.set_mode(Mode::Analysis);
        assert!(st.analysis_pending.is_none());
        assert_cleared(&st, "to Analysis on checkmate");
        // A checkmating move cancels the running analysis and clears it.
        st.board = AppBoard::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_some(), "analysis active before mate");
        assert!(st.thinking_engine.is_some());
        let cancel = st.analysis_pending.as_ref().unwrap().cancel.clone();
        st.apply_user_move(test_move(&st.board, "e1e8"));
        assert!(st.board.is_checkmate());
        assert!(st.analysis_pending.is_none(), "checkmating move cancels analysis");
        assert!(cancel.load(Ordering::Relaxed), "in-flight search cancelled");
        assert_eq!(st.thinking_engine, None, "thinking panel cleared after mate");
        assert_eq!(st.thinking_nodes, 0);
    }

    #[test]
    fn search_cancel_tokens_are_per_request_not_shared() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.start_search(
            JobKind::Analysis { hint: false },
            "qwen4basaltsc",
            SearchPurpose::Analysis,
            3,
            64,
            3_600_000,
        );
        let tok_a = st.analysis_pending.as_ref().unwrap().cancel.clone();
        st.start_search(
            JobKind::Opponent,
            "qwen4basaltsc",
            SearchPurpose::Opponent { level: 5 },
            1,
            2,
            2000,
        );
        let tok_o = st.opponent_pending.as_ref().unwrap().cancel.clone();
        assert!(!Arc::ptr_eq(&tok_a, &tok_o), "each request gets its own token");
        assert!(
            !tok_a.load(Ordering::Relaxed),
            "starting an opponent search leaves the analysis token cleared"
        );
        assert!(!tok_o.load(Ordering::Relaxed), "fresh opponent token starts cleared");
        assert_eq!(
            st.latest_analysis.load(Ordering::Relaxed),
            st.analysis_pending.as_ref().unwrap().id
        );
        assert_eq!(
            st.latest_opponent.load(Ordering::Relaxed),
            st.opponent_pending.as_ref().unwrap().id
        );
        st.cancel_searches();
        assert!(tok_a.load(Ordering::Relaxed), "cancel_searches flips analysis token");
        assert!(tok_o.load(Ordering::Relaxed), "cancel_searches flips opponent token");
        assert_eq!(st.latest_analysis.load(Ordering::Relaxed), 0);
        assert_eq!(st.latest_opponent.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn stale_engine_fault_ignores_newer_pending_and_other_kind() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        let fake = |id: u64| {
            Some(PendingSearch {
                id,
                engine_id: "qwen4basaltsc",
                hint: false,
                cancel: Arc::new(AtomicBool::new(false)),
                progress: Arc::new(Mutex::new(ProgressSnap {
                    depth: 0,
                    nodes: 0,
                    top: Vec::new(),
                })),
            })
        };
        st.analysis_pending = fake(42);
        st.opponent_pending = fake(41);
        st.on_engine_fault(99, "qwen4basaltsc", "", "stale", SearchPurpose::Analysis);
        assert!(st.analysis_pending.is_some(), "stale id ignored");
        assert!(st.opponent_pending.is_some(), "stale id ignored");
        assert!(st.forfeited.is_none());
        assert!(st.error_dialog.is_none());
        st.on_engine_fault(
            42,
            "qwen4basaltsc",
            "",
            "wrong kind",
            SearchPurpose::Opponent { level: 3 },
        );
        assert!(
            st.analysis_pending.is_some(),
            "opponent fault must not clear the analysis slot"
        );
        assert!(
            st.opponent_pending.is_some(),
            "request id 42 does not match the opponent slot id 41"
        );
        assert!(st.forfeited.is_none());
        st.on_engine_fault(
            42,
            "qwen4basaltsc",
            "",
            "real analysis fault",
            SearchPurpose::Analysis,
        );
        assert!(st.analysis_pending.is_none(), "matching fault clears analysis slot");
        assert!(
            st.opponent_pending.is_some(),
            "other pending search stays untouched"
        );
        assert_eq!(st.opponent_pending.as_ref().unwrap().id, 41);
        st.cancel_searches();
    }

    #[test]
    fn square_bg_tints_and_legacy_target() {
        let mut st = UiState::new();
        st.board = AppBoard::startpos();
        st.last_move = None;
        st.view_ply = None;
        st.selected = Some(AppSquare::from_uci("e2").unwrap());
        st.targets = vec![test_move(&st.board, "e2e4")];
        let e4 = AppSquare::from_uci("e4").unwrap();
        let e5 = AppSquare::from_uci("e5").unwrap();
        // e4 is a light square ((file + rank) odd), e5 is dark.
        let light = slint::Color::from_rgb_u8(232, 216, 176);
        let dark = slint::Color::from_rgb_u8(138, 90, 51);
        let legacy_target = blend(light, slint::Color::from_argb_u8(110, 46, 125, 91));

        st.settings.move_colors = false;
        assert_eq!(
            square_bg(&st, e4, None),
            legacy_target,
            "move_colors off: target gets the exact legacy blend"
        );
        assert_eq!(square_bg(&st, e5, None), dark, "non-target unchanged");
        assert_eq!(
            square_bg(&st, e4, Some(analysis::DestTint::Safe)),
            legacy_target,
            "move_colors off ignores destination tints"
        );

        st.settings.move_colors = true;
        let safe = square_bg(&st, e4, Some(analysis::DestTint::Safe));
        let attacked = square_bg(&st, e4, Some(analysis::DestTint::Attacked));
        let illegal = square_bg(&st, e4, Some(analysis::DestTint::Illegal));
        assert_ne!(safe, attacked, "safe and attacked distinct");
        assert_ne!(safe, illegal, "safe and illegal distinct");
        assert_ne!(attacked, illegal, "attacked and illegal distinct");
        assert_eq!(square_bg(&st, e4, None), light, "no tint leaves base color");
        assert_eq!(square_bg(&st, e5, None), dark, "non-target unchanged");
    }

    #[test]
    fn pv_san_line_numbers_the_variation() {
        let pv = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let start = AppBoard::startpos();
        assert_eq!(
            pv_san_line(&start, &pv(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"])),
            "1. e4 e5 2. Nf3 Nc6 3. Bb5"
        );
        // Black to move first: numbered with ellipsis.
        let after_e4 = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        assert_eq!(
            pv_san_line(&after_e4, &pv(&["e7e5", "g1f3"])),
            "1... e5 2. Nf3"
        );
        // Stops at the first illegal ply instead of panicking.
        assert_eq!(pv_san_line(&start, &pv(&["e2e4", "a2a3"])), "1. e4 a2a3");
    }

    fn test_record(result: &'static str) -> GameRecord {
        GameRecord {
            game_index: 0,
            white: "qwen4basaltsc",
            black: "glimmersc",
            result,
            reason: match_mod::EndReason::Checkmate,
            moves_uci: vec!["e2e4".into()],
            start_fen: AppBoard::startpos().to_fen(),
            fault_engine: None,
            fault_move: None,
        }
    }

    #[test]
    fn undo_after_continuation_matches_history() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.board = AppBoard::startpos();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 1;
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        // Simulate the UI state right after starting a continuation.
        st.match_counter = 7;
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_total = 1;
        st.preserve_history_for_next_game = true;
        let fen = st.board.to_fen();
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: 7,
            game_index: 0,
            white: "qwen4basaltsc",
            black: "glimmersc",
            fen,
        });
        for (i, uci) in ["g1f3", "b8c6", "f1b5", "a7a6"].iter().enumerate() {
            st.on_match_event(MatchEventMsg::MovePlayed {
                match_id: 7,
                game_index: 0,
                ply: i as u32 + 1,
                uci: (*uci).to_string(),
                engine_id: if i % 2 == 0 { "qwen4basaltsc" } else { "glimmersc" },
                nodes: 0,
                score: Score::Cp(0),
                book: false,
            });
        }
        assert_eq!(st.history.len(), 6, "human plus continuation plies");
        assert_eq!(
            st.fen_stack.len(),
            st.history.len(),
            "fen_stack stays aligned with history after match moves"
        );
        // Undo stays disabled while a match-like mode is active.
        let before = st.history.len();
        st.undo();
        assert_eq!(st.history.len(), before, "undo ignored in EngineMatch");
        // After switching to a human mode (runner stopped) Undo restores
        // the exact position matching the remaining history.
        st.stop_match_internal();
        st.set_mode(Mode::TwoPlayers);
        st.undo();
        assert_eq!(st.history.len(), 5);
        let (expected, _) =
            board_after_ply(&st.game_start_fen, &st.history, st.history.len());
        assert_eq!(st.board.to_fen(), expected.to_fen());
        assert_eq!(st.fen_stack.len(), st.history.len());
    }

    #[test]
    fn reset_and_load_clear_stale_match_records() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.mode = Mode::EngineMatch;
        st.match_counter = 3;
        st.match_total = 1;
        st.match_handover = true;
        st.on_match_event(MatchEventMsg::GameEnded {
            match_id: 3,
            record: test_record("1-0"),
        });
        assert_eq!(st.match_records.len(), 1);
        assert!(st.current_pgn().contains("[Result \"1-0\"]"));
        st.new_game();
        assert!(st.match_records.is_empty(), "new game clears standings");
        assert_eq!(st.match_current, 0);
        assert_eq!(st.match_total, 0);
        assert!(st.match_eval.is_none());
        assert!(st.eval_trace.is_empty());
        assert!(st.material_trace.is_empty());
        assert!(!st.match_handover, "new game clears handover provenance");
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Result \"*\"]"), "{pgn}");
        assert!(!pgn.contains("1-0"), "no stale result after new game: {pgn}");
        // Loading a FEN likewise clears any stale match state.
        st.match_records.push(test_record("1-0"));
        st.match_total = 1;
        st.match_current = 1;
        st.match_eval = Some(Score::Cp(5));
        st.eval_trace.push(7);
        st.material_trace.push(3);
        st.match_handover = true;
        st.load_fen("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2");
        assert!(st.match_records.is_empty(), "load_fen clears standings");
        assert_eq!(st.match_current, 0);
        assert_eq!(st.match_total, 0);
        assert!(st.match_eval.is_none());
        assert!(st.eval_trace.is_empty());
        assert!(st.material_trace.is_empty());
        assert!(!st.match_handover);
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Result \"*\"]"), "{pgn}");
        assert!(!pgn.contains("1-0"), "no stale result after load: {pgn}");
    }

    #[test]
    fn pgn_emits_setup_and_fen_for_custom_start() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        // A startpos game has no SetUp/FEN headers.
        assert!(!st.current_pgn().contains("[SetUp"), "startpos has no SetUp");
        // White to move at move 2.
        st.game_start_fen =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into();
        st.game_start_fullmove = 2;
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.history = vec!["g1f3".into()];
        st.san_history = vec!["Nf3".into()];
        st.fen_stack = vec![st.game_start_fen.clone()];
        let pgn = st.current_pgn();
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        assert!(
            pgn.contains(
                "[FEN \"rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2\"]"
            ),
            "{pgn}"
        );
        let movetext = pgn.lines().last().unwrap();
        assert!(movetext.starts_with("2. "), "{movetext}");
        // Black to move at move 2.
        st.game_start_fen =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2".into();
        st.game_start_fullmove = 2;
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.history = vec!["e7e5".into()];
        st.san_history = vec!["e5".into()];
        st.fen_stack = vec![st.game_start_fen.clone()];
        let pgn = st.current_pgn();
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        let movetext = pgn.lines().last().unwrap();
        assert!(movetext.starts_with("2... "), "{movetext}");
    }

    #[test]
    fn pgn_labels_continuation_as_handover() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::EngineMatch;
        st.cancel_searches();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.board = AppBoard::startpos();
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        st.match_handover = true;
        st.match_records.push(test_record("1-0"));
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Event \"SimpleChess handover\"]"), "{pgn}");
        assert!(pgn.contains("[Result \"1-0\"]"), "{pgn}");
        // A fresh game keeps the plain event name and its own result.
        st.match_handover = false;
        st.match_records.clear();
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Event \"SimpleChess\"]"), "{pgn}");
        assert!(!pgn.contains("SimpleChess handover"), "{pgn}");
    }

    #[test]
    fn stale_match_failed_does_not_stop_new_match() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::EngineMatch;
        st.cancel_searches();
        st.match_running = true;
        st.match_counter = 50;
        st.match_cancel = Some(Arc::new(AtomicBool::new(false)));
        st.engine_status.clear();
        st.on_engine_event(EngineEvent::MatchFailed {
            match_id: 49,
            message: "old crash".into(),
        });
        assert!(st.match_running, "stale failure must not stop the runner");
        assert!(st.error_dialog.is_none(), "stale failure shows no dialog");
        assert!(st.engine_status.is_empty(), "stale failure leaves status");
        assert!(
            !st.match_cancel.as_ref().unwrap().load(Ordering::Relaxed),
            "stale failure must not cancel the current token"
        );
        st.on_engine_event(EngineEvent::MatchFailed {
            match_id: 50,
            message: "crash".into(),
        });
        assert!(!st.match_running, "matching failure stops the runner");
        assert!(st.error_dialog.is_some(), "matching failure shows the dialog");
        assert_eq!(st.engine_status, "crash");
    }

    #[test]
    fn stale_search_failure_is_ignored_without_dialog() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.start_search(
            JobKind::Analysis { hint: false },
            "qwen4basaltsc",
            SearchPurpose::Analysis,
            3,
            2,
            2000,
        );
        let id = st.analysis_pending.as_ref().unwrap().id;
        st.on_engine_event(EngineEvent::SearchFailed {
            request_id: id + 100,
            message: "old failure".into(),
        });
        assert!(st.analysis_pending.is_some(), "stale failure keeps the slot");
        assert!(st.error_dialog.is_none(), "stale failure shows no dialog");
        assert!(st.engine_status.is_empty());
        st.on_engine_event(EngineEvent::SearchFailed {
            request_id: id,
            message: "bad position".into(),
        });
        assert!(st.analysis_pending.is_none(), "matching failure clears its slot");
        assert_eq!(st.engine_status, "bad position");
        assert!(st.error_dialog.is_some());
        st.cancel_searches();
    }

    #[test]
    fn display_index_round_trips_with_display_square() {
        // LOT 17B: the 3D pick path converts a picked board square back
        // to a display index through `display_index_of`; it must be the
        // exact inverse of `display_square` for every square, flipped
        // and unflipped (the 2D board uses the forward mapping only).
        let mut st = UiState::new();
        for flipped in [false, true] {
            st.settings.flipped = flipped;
            for idx in 0..64u8 {
                let sq = st.display_square(idx);
                assert_eq!(
                    st.display_index_of(sq),
                    idx as i32,
                    "flip={flipped} idx={idx}"
                );
            }
        }
    }

    #[test]
    fn dest_tints_cache_recomputes_only_on_key_change() {
        // LOT 27 perf: the 3D destination-tints cache recomputes
        // only when (display FEN, selected, move_colors) changes;
        // an unchanged key returns the cached list untouched.
        let sq = |file: u8, rank: u8| AppSquare::from_coords(file, rank);
        let (e2, g1, e3, e4, f3) = (sq(4, 1), sq(6, 0), sq(4, 2), sq(4, 3), sq(5, 2));
        let mut cache = DestTintsCache::new();
        let key = dest_tints_key("startpos b", Some(e2), true);
        let first = cache.get(key, || vec![(e3, 0u8), (e4, 0u8)]).clone();
        assert_eq!(first.len(), 2);
        assert_eq!(cache.computes(), 1);
        // Same key: the closure must not run again.
        let again = cache
            .get(dest_tints_key("startpos b", Some(e2), true), || {
                panic!("cache recomputed on an unchanged key")
            })
            .clone();
        assert_eq!(again, first);
        assert_eq!(cache.computes(), 1);
        // Selected square changes the key.
        let _ = cache.get(dest_tints_key("startpos b", Some(g1), true), || {
            vec![(f3, 0u8)]
        });
        assert_eq!(cache.computes(), 2);
        // Move-colors toggle changes the key.
        let _ = cache.get(dest_tints_key("startpos b", Some(g1), false), Vec::new);
        assert_eq!(cache.computes(), 3);
        // Display FEN change changes the key.
        let _ = cache.get(dest_tints_key("after e4", Some(g1), false), Vec::new);
        assert_eq!(cache.computes(), 4);
    }

    #[test]
    fn drag_throttle_boundaries() {
        // LOT 27 perf: while dragging, at most one 3D frame per
        // 16 ms; the first frame and any non-drag frame always go.
        assert!(drag_throttle_allows(None, true), "first frame renders");
        assert!(drag_throttle_allows(None, false));
        assert!(!drag_throttle_allows(Some(0), true));
        assert!(!drag_throttle_allows(Some(15), true));
        assert!(drag_throttle_allows(Some(16), true));
        assert!(drag_throttle_allows(Some(1_000), true));
        assert!(drag_throttle_allows(Some(0), false), "not dragging: always");
        assert!(drag_throttle_allows(Some(15), false), "not dragging: always");
    }

    #[test]
    fn drag_and_wheel_refresh_routing_boundaries() {
        // LOT 29 perf: orbit moves and 3D wheel ticks refresh the
        // board branch alone; press/release/cancel, unpressed
        // moves and non-3D wheel ticks keep the full refresh.
        for kind in [0, 1, 2, 3] {
            for pressed in [false, true] {
                assert_eq!(
                    drag_refresh_board_only(kind, pressed),
                    kind == 1 && pressed,
                    "kind={kind} pressed={pressed}"
                );
            }
        }
        assert!(wheel_refresh_board_only(true, 60.0));
        assert!(wheel_refresh_board_only(true, -60.0));
        assert!(!wheel_refresh_board_only(true, 0.0));
        assert!(!wheel_refresh_board_only(false, 60.0));
        assert!(!wheel_refresh_board_only(false, 0.0));
    }
