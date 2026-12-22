//! SimpleChess entry point: GUI window or headless CLI
//! (`--selfcheck` / `--diag` / `--bench` / `--match` / `--console` / `--port`).

mod analysis;
mod app;
mod bench;
mod board;
mod engine;
mod engines;
mod feedback;
mod l10n;
mod log;
mod pieces;
mod r#match;
mod settings;
mod slint_ui;
mod version;

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use board::Board;
use engine::{SearchContext, SearchOutput, SearchPurpose, SearchRequest};
use r#match::{match_pgn, run_match, standings, MatchBudget, MatchProgress, MatchRequest};

const USAGE: &str = "usage:\n  simplechess                      open the Slint window (TCP feedback port on 127.0.0.1:8765)\n  simplechess --console          open the window + stdin feedback console\n  simplechess [--console] --port ADDR|off  feedback TCP bind address (default 127.0.0.1:8765, LAN opt-in 0.0.0.0:8765)\n  simplechess --egui [--console] [--port ADDR|off]  legacy egui window (fallback)\n  simplechess --slint [--console] [--port ADDR|off]  Slint window (the default)\n  simplechess --selfcheck        headless spot checks (exit 1 on failure)\n  simplechess --diag [--engine ID]  per-engine bench (depth 3)\n  simplechess --bench            host CPU benchmark (int/float/memory + perft)\n  simplechess --match WHITE BLACK [--games N] [--depth D | --time-ms M] [--max-plies N] [--seed S] [--out FILE.pgn]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = dispatch(&args);
    std::process::exit(code);
}

fn dispatch(args: &[String]) -> i32 {
    if args.is_empty() {
        return run_slint(false, None);
    }
    match args[0].as_str() {
        "--console" => {
            if !console_args_ok(args) {
                eprintln!("{USAGE}");
                2
            } else {
                run_slint(true, port_arg(args))
            }
        }
        "--port" => match port_arg(args) {
            Some(_) if console_args_ok(args) => run_slint(false, port_arg(args)),
            _ => {
                eprintln!("{USAGE}");
                2
            }
        },
        "--selfcheck" => {
            if args.len() > 1 {
                eprintln!("{USAGE}");
                2
            } else {
                run_selfcheck()
            }
        }
        "--diag" => run_diag(args),
        "--bench" => {
            if args.len() > 1 {
                eprintln!("{USAGE}");
                2
            } else {
                run_bench()
            }
        }
        "--match" => run_match_cli(args),
        "--slint" => {
            let rest = &args[1..];
            if !console_args_ok(rest) {
                eprintln!("{USAGE}");
                2
            } else {
                run_slint(rest.iter().any(|a| a == "--console"), port_arg(rest))
            }
        }
        "--egui" => {
            let rest = &args[1..];
            if !console_args_ok(rest) {
                eprintln!("{USAGE}");
                2
            } else {
                run_gui(rest.iter().any(|a| a == "--console"), port_arg(rest))
            }
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// GUI launches accept only `--console` and `--port <value>` tokens.
fn console_args_ok(args: &[String]) -> bool {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--console" => i += 1,
            "--port" => {
                if i + 1 >= args.len() {
                    return false;
                }
                i += 2;
            }
            _ => return false,
        }
    }
    true
}

fn port_arg(args: &[String]) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == "--port")
        .map(|w| w[1].clone())
}

/// Slint UI entry (PLAN.md section 12): the default window since
/// the 0.9.0 flip; `--egui` keeps the legacy window available.
fn run_slint(console: bool, port: Option<String>) -> i32 {
    match slint_ui::run(console, port) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("slint UI failed: {e}");
            1
        }
    }
}

fn window_icon() -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = (img.width(), img.height());
    Some(eframe::egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn run_gui(console: bool, port: Option<String>) -> i32 {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1150.0, 760.0])
        .with_min_inner_size([760.0, 560.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let title = format!("SimpleChess v{}", version::DISPLAY);
    match eframe::run_native(
        &title,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new_with_console(cc, console, port)))),
    ) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("failed to open window: {e}");
            1
        }
    }
}

fn search_sync(engine_id: engine::EngineId, board: &Board, depth: u32, time_ms: u64) -> Option<SearchOutput> {
    let mut eng = engines::create_engine(engine_id)?;
    let cancel = AtomicBool::new(false);
    let req = SearchRequest {
        engine_id,
        fen: board.to_fen(),
        request_id: 1,
        purpose: SearchPurpose::Analysis,
        multipv: 1,
        max_depth: depth,
        time_ms,
        seed: 1,
    };
    let mut ctx = SearchContext::new(Instant::now() + Duration::from_millis(time_ms.max(1)), &cancel);
    let searched =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eng.search(board, &req, &mut ctx)));
    match searched {
        Ok(out) => out,
        Err(_) => None,
    }
}

fn run_selfcheck() -> i32 {
    let mut failures = 0;
    let mut check = |cond: bool, msg: &str| {
        if cond {
            println!("ok: {msg}");
        } else {
            println!("FAIL: {msg}");
            failures += 1;
        }
    };

    println!("SimpleChess v{} selfcheck", version::FULL);
    check(
        format!("{}.{}.{}", version::MAJOR, version::MINOR, version::PATCH)
            == env!("CARGO_PKG_VERSION"),
        "version mirror (version.rs vs Cargo.toml)",
    );

    let start = Board::startpos();
    check(start.perft(1) == 20, "perft(1) startpos = 20");
    check(start.perft(2) == 400, "perft(2) startpos = 400");
    check(start.perft(3) == 8902, "perft(3) startpos = 8902");
    let kiwipete = Board::from_fen(
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    )
    .expect("kiwipete FEN must parse");
    check(kiwipete.perft(2) == 2039, "perft(2) kiwipete = 2039");

    let (rows, bad) = l10n::debug_stats();
    check(rows > 0 && bad.is_empty(), "l10n table complete (5 languages, placeholders)");

    let settings = settings::Settings::from_json(&settings::Settings::default().to_json());
    check(settings.level == 3 && settings.opponent_engine == "ember", "settings round-trip");

    let mate_board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
    let queen_board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
    for info in engines::all_engines() {
        if info.id == "random" {
            let out = search_sync(info.id, &mate_board, 1, 5_000);
            let ok = out
                .as_ref()
                .map_or(false, |o| engine::validate_ranked(&mate_board, &o.ranked).is_ok());
            check(ok, "engine random: ranked move is legal");
        } else {
            let mate = search_sync(info.id, &mate_board, 3, 10_000);
            let mate_ok = mate.as_ref().map_or(false, |o| {
                engine::validate_ranked(&mate_board, &o.ranked).is_ok()
                    && o.ranked.first().map(|c| c.move_uci.as_str()) == Some("e1e8")
            });
            check(mate_ok, &format!("engine {}: finds mate in 1", info.id));
            let queen = search_sync(info.id, &queen_board, 3, 10_000);
            let queen_ok = queen.as_ref().map_or(false, |o| {
                engine::validate_ranked(&queen_board, &o.ranked).is_ok()
                    && o.ranked.first().map(|c| c.move_uci.as_str()) == Some("d1d5")
            });
            check(queen_ok, &format!("engine {}: captures free queen", info.id));
        }
        let started = Instant::now();
        let _ = search_sync(info.id, &start, 4, 1);
        check(
            started.elapsed() < Duration::from_secs(2),
            &format!("engine {}: honors a 1 ms deadline", info.id),
        );
        log::add(&format!("selfcheck engine {} done", info.id));
    }

    if failures > 0 {
        println!("SelfCheck FAILED ({failures} failure(s))");
        1
    } else {
        println!("SelfCheck passed");
        0
    }
}

fn bench_one(engine_id: engine::EngineId, label: &str, board: &Board) -> bool {
    let started = Instant::now();
    let out = search_sync(engine_id, board, 3, 30_000);
    let elapsed = started.elapsed();
    match out {
        Some(out) => {
            let secs = elapsed.as_secs_f64().max(1e-9);
            let nps = out.nodes as f64 / secs;
            let best = out
                .ranked
                .first()
                .map(|c| format!("{} {}", c.move_uci, c.score.format()))
                .unwrap_or_else(|| "-".into());
            println!(
                "{engine_id} {label}: depth {} nodes {} {} ms {nps:.0} nps best {best}",
                out.depth,
                out.nodes,
                elapsed.as_millis()
            );
            true
        }
        None => {
            println!("{engine_id} {label}: search aborted/failed");
            false
        }
    }
}

fn run_diag(args: &[String]) -> i32 {
    let mut only: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--engine" && i + 1 < args.len() {
            only = Some(args[i + 1].clone());
            i += 2;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    println!(
        "SimpleChess v{} diag — {} / {}",
        version::FULL,
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let ids: Vec<engine::EngineId> = match &only {
        Some(id) => {
            match engines::all_engines().into_iter().find(|info| info.id == id) {
                Some(info) => vec![info.id],
                None => {
                    eprintln!("unknown engine id '{id}'");
                    return 2;
                }
            }
        }
        None => engines::all_engines()
            .into_iter()
            .filter(|info| info.id != "random")
            .map(|info| info.id)
            .collect(),
    };
    let kiwipete = Board::from_fen(
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    )
    .expect("kiwipete FEN must parse");
    let mut ok = true;
    for id in ids {
        ok &= bench_one(id, "startpos", &Board::startpos());
        ok &= bench_one(id, "kiwipete", &kiwipete);
    }
    if ok { 0 } else { 1 }
}

fn run_bench() -> i32 {
    println!(
        "SimpleChess v{} cpu bench — {} / {}",
        version::FULL,
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    println!("logical cores available: {cores}");
    for line in bench::report_lines(1000) {
        println!("{line}");
    }
    println!("compare against: --diag (per-engine nodes/sec on this machine)");
    0
}

fn opt_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].as_str())
}

fn collect_positionals(args: &[String], value_opts: &[&str]) -> Result<Vec<String>, String> {
    let mut positional = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if value_opts.contains(&a.as_str()) {
            if i + 1 >= args.len() {
                return Err(format!("missing value for {a}"));
            }
            i += 2;
        } else if a.starts_with("--") {
            return Err(format!("unknown option {a}"));
        } else {
            positional.push(a.clone());
            i += 1;
        }
    }
    Ok(positional)
}

fn parse_u64_flag(args: &[String], name: &str, default: u64) -> Result<u64, String> {
    match opt_value(args, name) {
        Some(v) => v
            .parse::<u64>()
            .map_err(|_| format!("invalid value for {name}: {v}")),
        None => Ok(default),
    }
}

fn parse_u32_flag(args: &[String], name: &str, default: u32) -> Result<u32, String> {
    match opt_value(args, name) {
        Some(v) => v
            .parse::<u32>()
            .map_err(|_| format!("invalid value for {name}: {v}")),
        None => Ok(default),
    }
}

fn run_match_cli(args: &[String]) -> i32 {
    let positional = match collect_positionals(
        args,
        &["--games", "--depth", "--time-ms", "--max-plies", "--seed", "--out"],
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return 2;
        }
    };
    if positional.len() != 2 {
        eprintln!("{USAGE}");
        return 2;
    }
    let (white_arg, black_arg) = (positional[0].as_str(), positional[1].as_str());
    let (white, black) = match (
        engines::all_engines().into_iter().find(|i| i.id == white_arg),
        engines::all_engines().into_iter().find(|i| i.id == black_arg),
    ) {
        (Some(w), Some(b)) => (w.id, b.id),
        _ => {
            eprintln!("unknown engine id (registered: {})", engines::engine_ids().join(", "));
            return 2;
        }
    };
    let games = match parse_u32_flag(args, "--games", 2) {
        Ok(v) if (1..=10_000).contains(&v) => v,
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let depth = match parse_u32_flag(args, "--depth", 3) {
        Ok(v) if (1..=64).contains(&v) => v,
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let max_plies = match parse_u32_flag(args, "--max-plies", 200) {
        Ok(v) if (1..=10_000).contains(&v) => v,
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let seed = match parse_u64_flag(args, "--seed", 1) {
        Ok(v) => v,
        Err(_) => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let budget = if opt_value(args, "--time-ms").is_some() {
        match parse_u64_flag(args, "--time-ms", 0) {
            Ok(ms) if (1..=3_600_000).contains(&ms) => MatchBudget::FixedTimeMs(ms),
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    } else {
        MatchBudget::FixedDepth(depth)
    };

    let req = MatchRequest {
        match_id: 1,
        engine_a: white,
        engine_b: black,
        games,
        start_fen: Board::startpos().to_fen(),
        budget,
        max_plies,
        seed,
        delay_ms: 0,
        pause: std::sync::Arc::new(AtomicBool::new(false)),
        eval_engine: None,
    };
    let cancel = AtomicBool::new(false);
    let games = run_match(&req, &cancel, |p| match p {
        MatchProgress::GameStarted { game_index, white, black, .. } => {
            println!("game {}: {} (white) vs {} (black)", game_index + 1, white, black);
        }
        MatchProgress::MovePlayed { .. } => {}
        MatchProgress::MoveEvaluated { .. } => {}
        MatchProgress::SearchProgress { .. } => {}
        MatchProgress::GameEnded { record } => {
            println!(
                "game {}: {} ({:?}) in {} plies",
                record.game_index + 1,
                record.result,
                record.reason,
                record.moves_uci.len()
            );
        }
    });

    for s in standings(&games) {
        let pts = if s.points_x2 % 2 == 0 {
            format!("{}", s.points_x2 / 2)
        } else {
            format!("{}.5", s.points_x2 / 2)
        };
        println!(
            "{}: {pts} pts ({}W {}D {}L)",
            s.engine_id, s.wins, s.draws, s.losses
        );
    }

    let pgn = match_pgn(&games, &budget.label(), seed);
    if let Some(out) = opt_value(args, "--out") {
        if let Err(e) = std::fs::write(out, &pgn) {
            eprintln!("cannot write {out}: {e}");
            return 1;
        }
        println!("PGN written to {out}");
    } else {
        println!("\n{pgn}");
    }
    log::add("cli match finished");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn collect_positionals_strict() {
        let opts = ["--games", "--depth", "--out"];
        assert!(collect_positionals(&args(&["--match", "ember", "random"]), &opts).is_ok());
        assert!(collect_positionals(&args(&["--match", "ember", "random", "--bogus"]), &opts).is_err());
        assert!(collect_positionals(&args(&["--match", "ember", "random", "--games"]), &opts).is_err());
        assert!(collect_positionals(&args(&["--match", "ember", "random", "--games", "2"]), &opts).is_ok());
    }

    #[test]
    fn numeric_flags_reject_garbage_and_overflow() {
        assert_eq!(parse_u32_flag(&args(&["--games", "4"]), "--games", 2).unwrap(), 4);
        assert!(parse_u32_flag(&args(&["--games", "4294967296"]), "--games", 2).is_err());
        assert!(parse_u32_flag(&args(&["--games", "-1"]), "--games", 2).is_err());
        assert_eq!(parse_u32_flag(&args(&[]), "--games", 2).unwrap(), 2);
    }

    #[test]
    fn console_args_validation() {
        assert!(console_args_ok(&args(&["--console"])));
        assert!(console_args_ok(&args(&["--console", "--port", "127.0.0.1:9000"])));
        assert!(console_args_ok(&args(&["--port", "off"])));
        assert!(!console_args_ok(&args(&["--console", "--port"])));
        assert!(!console_args_ok(&args(&["--console", "--bogus"])));
        assert!(!console_args_ok(&args(&["--console", "extra"])));
    }

    #[test]
    fn match_cli_ranges_reject_huge_values() {
        assert_eq!(
            run_match_cli(&args(&["--match", "ember", "random", "--time-ms", "999999999999"])),
            2
        );
        assert_eq!(
            run_match_cli(&args(&["--match", "ember", "random", "--games", "999999999999"])),
            2
        );
        assert_eq!(
            run_match_cli(&args(&["--match", "ember", "random", "--depth", "65"])),
            2
        );
    }
}
