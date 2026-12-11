//! Study aids (PLAN.md §7): coach move classification, hanging pieces,
//! opening names, material balance. Pure functions over `Board` —
//! no UI, no I/O. Display strings stay in `app.rs` via l10n keys;
//! this module returns keys/enums/values only.

use crate::board::{Board, Color, PieceKind, Square};
use crate::engine::Score;

/// Centipawn loss of the played move for the mover: how much of the
/// pre-move advantage (White-perspective scores, converted to the
/// mover's perspective) the best reply afterwards no longer holds.
/// Mate scores map through `Score::white_value`; losses clamp at 0.
pub fn cp_loss(before: Score, after_best: Score, mover: Color) -> i32 {
    let mover_value = |s: Score| match mover {
        Color::White => s.white_value(),
        Color::Black => -s.white_value(),
    };
    (mover_value(before) - mover_value(after_best)).max(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveClass {
    Best,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl MoveClass {
    pub fn l10n_key(self) -> &'static str {
        match self {
            MoveClass::Best => "coach.best",
            MoveClass::Good => "coach.good",
            MoveClass::Inaccuracy => "coach.inaccuracy",
            MoveClass::Mistake => "coach.mistake",
            MoveClass::Blunder => "coach.blunder",
        }
    }
}

pub fn classify(loss_cp: i32) -> MoveClass {
    match loss_cp {
        i32::MIN..=10 => MoveClass::Best,
        11..=30 => MoveClass::Good,
        31..=80 => MoveClass::Inaccuracy,
        81..=200 => MoveClass::Mistake,
        _ => MoveClass::Blunder,
    }
}

/// A piece of the side to move that is attacked and not adequately
/// defended (see `hanging_pieces`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HangingPiece {
    pub square: Square,
    pub kind: PieceKind,
    /// Weakest enemy piece attacking the square.
    pub attacker: PieceKind,
}

/// Pieces of the side to move that are attacked by the enemy and either
/// undefended or defended only against a stronger attacker (PLAN §7.3).
/// Strongest (by own value) first.
pub fn hanging_pieces(board: &Board) -> Vec<HangingPiece> {
    let turn = board.turn();
    let enemy = turn.opposite();
    let mut out = Vec::new();
    for (sq, color, kind) in board.pieces_iter() {
        if color != turn || kind == PieceKind::King {
            continue;
        }
        let attackers: Vec<PieceKind> = board
            .attackers_of(sq)
            .into_iter()
            .filter(|(c, _)| *c == enemy)
            .map(|(_, k)| k)
            .collect();
        if attackers.is_empty() {
            continue;
        }
        let defended = board
            .attackers_of(sq)
            .iter()
            .any(|(c, _)| *c == turn);
        let weakest = *attackers
            .iter()
            .min_by_key(|k| k.material_value())
            .expect("non-empty attackers");
        if !defended || weakest.material_value() < kind.material_value() {
            out.push(HangingPiece { square: sq, kind, attacker: weakest });
        }
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.kind.material_value()));
    out
}

/// Longest-prefix opening match on the UCI history; returns the l10n
/// key for the opening name (PLAN.md §7.4 table).
pub fn opening_key(history_uci: &[String]) -> Option<&'static str> {
    let mut best: Option<(&str, &'static str)> = None;
    for (prefix, key) in OPENINGS {
        let parts: Vec<&str> = prefix.split_whitespace().collect();
        if parts.len() <= history_uci.len()
            && parts
                .iter()
                .zip(history_uci.iter())
                .all(|(p, h)| *p == h.as_str())
        {
            if best.map(|(bp, _)| bp.split_whitespace().count()) < Some(parts.len()) {
                best = Some((prefix, key));
            }
        }
    }
    best.map(|(_, key)| key)
}

const OPENINGS: &[(&str, &str)] = &[
    ("e2e4 e7e5 g1f3 b8c6 f1b5", "opening.ruy_lopez"),
    ("e2e4 e7e5 g1f3 b8c6 f1c4 f8c5", "opening.giuoco_piano"),
    ("e2e4 e7e5 g1f3 b8c6 f1c4", "opening.italian"),
    ("e2e4 e7e5 f2f4", "opening.kings_gambit"),
    ("e2e4 e7e5", "opening.kings_pawn"),
    ("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6", "opening.sicilian_najdorf"),
    ("e2e4 c7c5", "opening.sicilian"),
    ("e2e4 e7e6", "opening.french"),
    ("e2e4 c7c6", "opening.caro_kann"),
    ("e2e4 d7d5", "opening.scandinavian"),
    ("e2e4 g7g6", "opening.modern"),
    ("d2d4 d7d5 c2c4", "opening.queens_gambit"),
    ("d2d4 g8f6 c2c4 e7e6", "opening.indian"),
    ("d2d4 g8f6 c2c4 g7g6", "opening.grunfeld"),
    ("g1f3 d7d5", "opening.kings_knight"),
    ("c2c4", "opening.english"),
    ("g2g3", "opening.larsen"),
    ("e2e4 e7e5 b1c3", "opening.vienna"),
    ("e2e4 g8f6", "opening.alekhine"),
    ("d2d4 f7f5", "opening.dutch"),
];

/// Material balance from White's perspective (centipawns, kings cancel)
/// plus captured pieces per side, strongest first (PLAN.md §7.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialInfo {
    pub diff_cp: i32,
    /// Black pieces White has captured (missing from Black).
    pub captured_by_white: Vec<PieceKind>,
    /// White pieces Black has captured (missing from White).
    pub captured_by_black: Vec<PieceKind>,
}

fn initial_count(kind: PieceKind) -> u32 {
    match kind {
        PieceKind::Pawn => 8,
        PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook => 2,
        PieceKind::Queen | PieceKind::King => 1,
    }
}

pub fn material_info(board: &Board) -> MaterialInfo {
    let mut diff_cp: i32 = 0;
    let mut present: [(u32, u32); 6] = [(0, 0); 6]; // (white, black) per kind index below
    let idx = |k: PieceKind| match k {
        PieceKind::Pawn => 0,
        PieceKind::Knight => 1,
        PieceKind::Bishop => 2,
        PieceKind::Rook => 3,
        PieceKind::Queen => 4,
        PieceKind::King => 5,
    };
    for (_, color, kind) in board.pieces_iter() {
        match color {
            Color::White => {
                diff_cp += kind.material_value();
                present[idx(kind)].0 += 1;
            }
            Color::Black => {
                diff_cp -= kind.material_value();
                present[idx(kind)].1 += 1;
            }
        }
    }
    let missing = |color_is_white: bool| -> Vec<PieceKind> {
        let order = [
            PieceKind::Queen,
            PieceKind::Rook,
            PieceKind::Bishop,
            PieceKind::Knight,
            PieceKind::Pawn,
        ];
        let mut out = Vec::new();
        for kind in order {
            let have = if color_is_white {
                present[idx(kind)].0
            } else {
                present[idx(kind)].1
            };
            for _ in have..initial_count(kind) {
                out.push(kind);
            }
        }
        out
    };
    MaterialInfo {
        diff_cp,
        captured_by_white: missing(false),
        captured_by_black: missing(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp_loss_cases() {
        // Unchanged advantage -> 0 (also when search sees deeper).
        assert_eq!(cp_loss(Score::Cp(50), Score::Cp(50), Color::White), 0);
        assert_eq!(cp_loss(Score::Cp(0), Score::Cp(80), Color::White), 0);
        // White goes +300 -> -200: loss 500 (from White's perspective).
        assert_eq!(cp_loss(Score::Cp(300), Score::Cp(-200), Color::White), 500);
        // Same swing by Black moving: scores are White-perspective, so
        // Black's advantage goes -300 -> +200: also a 500 loss for Black.
        assert_eq!(cp_loss(Score::Cp(-300), Score::Cp(200), Color::Black), 500);
        // Mate swing: mating becomes mated.
        let loss = cp_loss(Score::Mate(2), Score::Mate(-3), Color::White);
        assert!(loss > 90_000, "mate swing loss = {loss}");
    }

    #[test]
    fn classify_thresholds_at_the_edges() {
        assert_eq!(classify(0), MoveClass::Best);
        assert_eq!(classify(10), MoveClass::Best);
        assert_eq!(classify(11), MoveClass::Good);
        assert_eq!(classify(30), MoveClass::Good);
        assert_eq!(classify(31), MoveClass::Inaccuracy);
        assert_eq!(classify(80), MoveClass::Inaccuracy);
        assert_eq!(classify(81), MoveClass::Mistake);
        assert_eq!(classify(200), MoveClass::Mistake);
        assert_eq!(classify(201), MoveClass::Blunder);
    }

    #[test]
    fn hanging_detected_and_defended_safe() {
        // Knight on f3 attacked by the e4-pawn, undefended: hanging.
        let undefended = Board::from_fen("4k3/8/8/8/4p3/5N2/8/7K w - - 0 1").unwrap();
        let found = hanging_pieces(&undefended);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].square, Square::from_uci("f3").unwrap());
        assert_eq!(found[0].kind, PieceKind::Knight);
        assert_eq!(found[0].attacker, PieceKind::Pawn);

        // Pawn on e2 attacked by the queen but defended by the king:
        // the weakest attacker (queen) is worth more than the pawn, so
        // nothing is hanging.
        let defended = Board::from_fen("4q3/k7/8/8/8/5N2/4P3/4K3 w - - 0 1").unwrap();
        assert!(hanging_pieces(&defended).is_empty());

        // Queen on e2 en prise to the a2 rook, undefended.
        let queen = Board::from_fen("4k3/8/8/8/8/8/R3q3/7K b - - 0 1").unwrap();
        let found_q = hanging_pieces(&queen);
        assert!(found_q.iter().any(|h| h.kind == PieceKind::Queen));
    }

    #[test]
    fn opening_prefixes() {
        let hist = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            opening_key(&hist(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"])),
            Some("opening.ruy_lopez")
        );
        assert_eq!(
            opening_key(&hist(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"])),
            Some("opening.giuoco_piano")
        );
        assert_eq!(opening_key(&hist(&["e2e4", "c7c5"])), Some("opening.sicilian"));
        assert_eq!(opening_key(&hist(&["a2a3"])), None);
        assert_eq!(opening_key(&[]), None);
    }

    #[test]
    fn material_counts_and_captures() {
        let start = material_info(&Board::startpos());
        assert_eq!(start.diff_cp, 0);
        assert!(start.captured_by_white.is_empty() && start.captured_by_black.is_empty());

        // White is missing a knight (captured by Black), Black a pawn.
        let b = Board::from_fen("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1").unwrap();
        // (that position just has moves played, nobody captured yet)
        let clean = material_info(&b);
        assert_eq!(clean.diff_cp, 0, "clean={clean:?}");

        let after_capture = Board::from_fen("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let m = material_info(&after_capture);
        assert_eq!(m.diff_cp, 0);
        assert!(m.captured_by_white.is_empty() && m.captured_by_black.is_empty());

        // A position where Black is down a knight and White up a pawn exchange:
        let down = Board::from_fen("4k3/8/8/8/8/8/4P3/4K2R w - - 0 1").unwrap();
        let dm = material_info(&down);
        assert_eq!(dm.diff_cp, 500 + 100 - 0);
        assert_eq!(dm.captured_by_white.len(), 15); // Q + 2R + 2B + 2N + 8P missing from Black
        assert!(dm.captured_by_white.contains(&PieceKind::Queen));
        assert!(dm.captured_by_black.contains(&PieceKind::Knight));
    }
}
