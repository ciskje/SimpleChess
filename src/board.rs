//! Chess rules adapter: the ONLY module that talks to shakmaty 0.27.
//!
//! Shakmaty API used here (verified against 0.27.3 sources):
//! `Chess::default()`, `Fen::into_position(CastlingMode::Standard)`,
//! `Position::{board, turn, legal_moves, play_unchecked, is_check,
//! is_checkmate, is_stalemate, is_insufficient_material, halfmoves,
//! into_setup, castles, ep_square}` (`ep_square` with
//! `EnPassantMode::PseudoLegal`), `Board::{piece_at, attacks_from, iter}`,
//! `Castles::rook`, `CastlingSide::{KingSide, QueenSide, is_king_side}`,
//! `uci::UciMove::{from_standard, to_move}`, `SanPlus::from_move`.

use std::collections::HashSet;
use std::num::NonZeroU32;

use shakmaty::{
    fen::Fen, Bitboard, CastlingMode, CastlingSide, Chess, EnPassantMode, File, Move as ShakMove,
    Piece, Position, Rank, Role, Square as ShakSquare,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub fn opposite(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }
    fn to_shak(self) -> shakmaty::Color {
        match self {
            Color::White => shakmaty::Color::White,
            Color::Black => shakmaty::Color::Black,
        }
    }
    fn from_shak(c: shakmaty::Color) -> Color {
        match c {
            shakmaty::Color::White => Color::White,
            shakmaty::Color::Black => Color::Black,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PieceKind {
    King,
    Queen,
    Rook,
    Bishop,
    Knight,
    Pawn,
}

impl PieceKind {
    pub fn material_value(self) -> i32 {
        match self {
            PieceKind::Pawn => 100,
            PieceKind::Knight => 320,
            PieceKind::Bishop => 330,
            PieceKind::Rook => 500,
            PieceKind::Queen => 900,
            PieceKind::King => 20000,
        }
    }

    pub fn letter(self) -> char {
        match self {
            PieceKind::King => 'K',
            PieceKind::Queen => 'Q',
            PieceKind::Rook => 'R',
            PieceKind::Bishop => 'B',
            PieceKind::Knight => 'N',
            PieceKind::Pawn => 'P',
        }
    }

    fn to_shak(self) -> Role {
        match self {
            PieceKind::King => Role::King,
            PieceKind::Queen => Role::Queen,
            PieceKind::Rook => Role::Rook,
            PieceKind::Bishop => Role::Bishop,
            PieceKind::Knight => Role::Knight,
            PieceKind::Pawn => Role::Pawn,
        }
    }

    fn from_shak(r: Role) -> PieceKind {
        match r {
            Role::King => PieceKind::King,
            Role::Queen => PieceKind::Queen,
            Role::Rook => PieceKind::Rook,
            Role::Bishop => PieceKind::Bishop,
            Role::Knight => PieceKind::Knight,
            Role::Pawn => PieceKind::Pawn,
        }
    }
}

/// Board square, index 0 = a1 .. 63 = h8 (file + 8*rank, rank 0 = rank 1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Square(pub u8);

impl Square {
    pub const fn from_coords(file: u8, rank: u8) -> Square {
        Square(file + 8 * rank)
    }
    pub const fn file(self) -> u8 {
        self.0 % 8
    }
    pub const fn rank(self) -> u8 {
        self.0 / 8
    }
    #[allow(dead_code)] // test/console API surface (spec §2.3)
    pub fn from_uci(s: &str) -> Option<Square> {
        let b = s.as_bytes();
        if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
            return None;
        }
        Some(Square::from_coords(b[0] - b'a', b[1] - b'1'))
    }
    pub fn to_uci(self) -> String {
        let mut s = String::with_capacity(2);
        s.push((b'a' + self.file()) as char);
        s.push((b'1' + self.rank()) as char);
        s
    }
    pub fn to_shak(self) -> ShakSquare {
        ShakSquare::from_coords(
            File::new(u32::from(self.file())),
            Rank::new(u32::from(self.rank())),
        )
    }
    pub fn from_shak(sq: ShakSquare) -> Square {
        Square::from_coords(
            u8::try_from(u32::from(sq.file())).unwrap_or(0),
            u8::try_from(u32::from(sq.rank())).unwrap_or(0),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<PieceKind>,
    pub captured: Option<PieceKind>,
    pub uci: String,
}

#[derive(Clone)]
pub struct Board {
    chess: Chess,
}

impl Board {
    pub fn startpos() -> Board {
        Board { chess: Chess::default() }
    }

    pub fn from_fen(s: &str) -> Result<Board, String> {
        let fen: Fen = s
            .trim()
            .parse()
            .map_err(|e| format!("invalid FEN: {e}"))?;
        let chess = fen
            .into_position(CastlingMode::Standard)
            .map_err(|e| format!("invalid position: {e}"))?;
        Ok(Board { chess })
    }

    pub fn to_fen(&self) -> String {
        Fen(self.chess.clone().into_setup(EnPassantMode::Legal)).to_string()
    }

    /// En passant target square ignoring legality (the pseudo-legal
    /// double-push target). Used by the display cache signature so
    /// positions differing only in a pinned/illegal en passant capture
    /// still refresh.
    pub fn raw_ep_square(&self) -> Option<Square> {
        self.chess
            .ep_square(EnPassantMode::Always)
            .map(Square::from_shak)
    }

    pub fn turn(&self) -> Color {
        Color::from_shak(self.chess.turn())
    }

    pub fn piece_at(&self, sq: Square) -> Option<(Color, PieceKind)> {
        self.chess
            .board()
            .piece_at(sq.to_shak())
            .map(|p: Piece| (Color::from_shak(p.color), PieceKind::from_shak(p.role)))
    }

    pub fn king_square(&self, color: Color) -> Option<Square> {
        self.chess
            .board()
            .iter()
            .find(|(_, p)| p.color == color.to_shak() && p.role == Role::King)
            .map(|(sq, _)| Square::from_shak(sq))
    }

    /// (from, to, promotion) of a shakmaty move, without allocating.
    fn fields_of(m: &ShakMove) -> (Square, Square, Option<PieceKind>) {
        match *m {
            ShakMove::Normal {
                from,
                to,
                promotion,
                ..
            } => (
                Square::from_shak(from),
                Square::from_shak(to),
                promotion.map(PieceKind::from_shak),
            ),
            ShakMove::EnPassant { from, to } => {
                (Square::from_shak(from), Square::from_shak(to), None)
            }
            ShakMove::Castle { king, rook } => {
                let dest_file = if rook.file() > king.file() { 6 } else { 2 };
                (
                    Square::from_shak(king),
                    Square::from_coords(dest_file, Square::from_shak(king).rank()),
                    None,
                )
            }
            ShakMove::Put { role: _, to } => {
                (Square::from_shak(to), Square::from_shak(to), None)
            }
        }
    }

    fn captured_of(m: &ShakMove) -> Option<PieceKind> {
        match *m {
            ShakMove::Normal { capture, .. } => capture.map(PieceKind::from_shak),
            ShakMove::EnPassant { .. } => Some(PieceKind::Pawn),
            _ => None,
        }
    }

    fn convert(m: &ShakMove) -> Move {
        let (from, to, promotion) = Self::fields_of(m);
        Move {
            from,
            to,
            promotion,
            captured: Self::captured_of(m),
            uci: shakmaty::uci::UciMove::from_standard(m).to_string(),
        }
    }

    fn find_shak(&self, m: &Move) -> Result<ShakMove, String> {
        self.chess
            .legal_moves()
            .into_iter()
            .find(|sm| Self::fields_of(sm) == (m.from, m.to, m.promotion))
            .ok_or_else(|| format!("illegal move: {}", m.uci))
    }

    pub fn legal_moves(&self) -> Vec<Move> {
        self.chess.legal_moves().iter().map(Self::convert).collect()
    }

    pub fn legal_from(&self, sq: Square) -> Vec<Move> {
        self.legal_moves()
            .into_iter()
            .filter(|m| m.from == sq)
            .collect()
    }

    /// Pseudo-legal destination squares of the piece on `sq` (movement
    /// geometry + occupancy only, own-king safety ignored: no pins, no
    /// check evasion, no king-into-attack or castling-through-check
    /// filtering). Used by the destination-colors overlay to mark
    /// squares excluded only by check/pin; empty for empty squares or
    /// pieces not of the side to move.
    pub fn pseudo_legal_from(&self, sq: Square) -> Vec<Square> {
        let Some((color, kind)) = self.piece_at(sq) else {
            return Vec::new();
        };
        if color != self.turn() {
            return Vec::new();
        }
        let f0 = i32::from(sq.file());
        let r0 = i32::from(sq.rank());
        let in_bounds = |f: i32, r: i32| (0..8).contains(&f) && (0..8).contains(&r);
        let occupant = |f: i32, r: i32| -> Option<(Color, PieceKind)> {
            if in_bounds(f, r) {
                self.piece_at(Square::from_coords(f as u8, r as u8))
            } else {
                None
            }
        };
        let mut out = Vec::new();
        let push_quiet_or_capture = |out: &mut Vec<Square>, f: i32, r: i32| {
            if in_bounds(f, r) {
                match occupant(f, r) {
                    Some((c, _)) if c == color => {}
                    _ => out.push(Square::from_coords(f as u8, r as u8)),
                }
            }
        };
        const KNIGHT_OFFSETS: [(i32, i32); 8] = [
            (1, 2),
            (2, 1),
            (2, -1),
            (1, -2),
            (-1, -2),
            (-2, -1),
            (-2, 1),
            (-1, 2),
        ];
        const KING_OFFSETS: [(i32, i32); 8] = [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        const ORTHOGONALS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        const DIAGONALS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
        let rays = |dirs: &[(i32, i32)], out: &mut Vec<Square>| {
            for &(df, dr) in dirs {
                for d in 1..8 {
                    let f = f0 + df * d;
                    let r = r0 + dr * d;
                    if !in_bounds(f, r) {
                        break;
                    }
                    match occupant(f, r) {
                        None => out.push(Square::from_coords(f as u8, r as u8)),
                        Some((c, _)) => {
                            if c != color {
                                out.push(Square::from_coords(f as u8, r as u8));
                            }
                            break;
                        }
                    }
                }
            }
        };
        match kind {
            PieceKind::Knight => {
                for (df, dr) in KNIGHT_OFFSETS {
                    push_quiet_or_capture(&mut out, f0 + df, r0 + dr);
                }
            }
            PieceKind::Bishop => rays(&DIAGONALS, &mut out),
            PieceKind::Rook => rays(&ORTHOGONALS, &mut out),
            PieceKind::Queen => {
                rays(&ORTHOGONALS, &mut out);
                rays(&DIAGONALS, &mut out);
            }
            PieceKind::King => {
                for (df, dr) in KING_OFFSETS {
                    push_quiet_or_capture(&mut out, f0 + df, r0 + dr);
                }
                // Castling targets from castling rights + occupancy only
                // (shakmaty's pseudo-legal castling rule): the king stays
                // on its standard starting file e and every square
                // strictly between it and the rook is empty. Check/path
                // safety belongs to `legal_moves`.
                if f0 == 4 {
                    for side in [CastlingSide::KingSide, CastlingSide::QueenSide] {
                        let Some(rook_shak) =
                            self.chess.castles().rook(color.to_shak(), side)
                        else {
                            continue;
                        };
                        let rook_sq = Square::from_shak(rook_shak);
                        if rook_sq.rank() != sq.rank() {
                            continue;
                        }
                        let rf = i32::from(rook_sq.file());
                        let (lo, hi) = if rf < f0 { (rf + 1, f0) } else { (f0 + 1, rf) };
                        if (lo..hi).all(|f| occupant(f, r0).is_none()) {
                            let dest_file = if side.is_king_side() { 6 } else { 2 };
                            out.push(Square::from_coords(dest_file, sq.rank()));
                        }
                    }
                }
            }
            PieceKind::Pawn => {
                let dir: i32 = if color == Color::White { 1 } else { -1 };
                let start_rank = if color == Color::White { 1 } else { 6 };
                let one = r0 + dir;
                if in_bounds(f0, one) && occupant(f0, one).is_none() {
                    out.push(Square::from_coords(f0 as u8, one as u8));
                    let two = r0 + 2 * dir;
                    if r0 == start_rank
                        && in_bounds(f0, two)
                        && occupant(f0, two).is_none()
                    {
                        out.push(Square::from_coords(f0 as u8, two as u8));
                    }
                }
                let ep_target = self
                    .chess
                    .ep_square(EnPassantMode::PseudoLegal)
                    .map(Square::from_shak);
                for df in [-1, 1] {
                    let nf = f0 + df;
                    let nr = r0 + dir;
                    if !in_bounds(nf, nr) {
                        continue;
                    }
                    let target = Square::from_coords(nf as u8, nr as u8);
                    let enemy = matches!(occupant(nf, nr), Some((c, _)) if c != color);
                    if enemy || ep_target == Some(target) {
                        out.push(target);
                    }
                }
            }
        }
        out
    }

    pub fn play(&mut self, m: &Move) -> Result<(), String> {
        let sm = self.find_shak(m)?;
        self.chess.play_unchecked(&sm);
        Ok(())
    }

    /// Play a move known to come from this board's `legal_moves()`
    /// (the search hot path): constructs the shakmaty move in O(1)
    /// instead of regenerating and converting the whole legal list.
    /// Returns false only if the from-square is empty (caller bug).
    pub fn play_trusted(&mut self, m: &Move) -> bool {
        let Some((_, kind)) = self.piece_at(m.from) else {
            return false;
        };
        let sm = if kind == PieceKind::King
            && m.from.file() == 4
            && m.to.rank() == m.from.rank()
            && (m.to.file() == 6 || m.to.file() == 2)
        {
            let rook_file = if m.to.file() == 6 { 7 } else { 0 };
            ShakMove::Castle {
                king: m.from.to_shak(),
                rook: Square::from_coords(rook_file, m.from.rank()).to_shak(),
            }
        } else if kind == PieceKind::Pawn
            && m.captured == Some(PieceKind::Pawn)
            && m.from.file() != m.to.file()
            && self.piece_at(m.to).is_none()
        {
            ShakMove::EnPassant {
                from: m.from.to_shak(),
                to: m.to.to_shak(),
            }
        } else {
            ShakMove::Normal {
                role: kind.to_shak(),
                from: m.from.to_shak(),
                capture: m.captured.map(PieceKind::to_shak),
                to: m.to.to_shak(),
                promotion: m.promotion.map(PieceKind::to_shak),
            }
        };
        self.chess.play_unchecked(&sm);
        true
    }

    pub fn play_uci(&mut self, uci: &str) -> Result<(), String> {
        let parsed: shakmaty::uci::UciMove = uci
            .trim()
            .parse()
            .map_err(|e| format!("invalid UCI move '{uci}': {e}"))?;
        let sm = parsed
            .to_move(&self.chess)
            .map_err(|e| format!("illegal UCI move '{uci}': {e}"))?;
        self.chess.play_unchecked(&sm);
        Ok(())
    }

    pub fn san_of(&self, m: &Move) -> String {
        match self.find_shak(m) {
            Ok(sm) => shakmaty::san::SanPlus::from_move(self.chess.clone(), &sm).to_string(),
            Err(_) => m.uci.clone(),
        }
    }

    pub fn is_check(&self) -> bool {
        self.chess.is_check()
    }
    pub fn is_checkmate(&self) -> bool {
        self.chess.is_checkmate()
    }
    pub fn is_stalemate(&self) -> bool {
        self.chess.is_stalemate()
    }
    pub fn is_draw(&self) -> bool {
        self.chess.is_stalemate()
            || self.chess.is_insufficient_material()
            || self.chess.halfmoves() >= 100
    }

    /// Draw by insufficient material or the fifty-move counter
    /// (stalemate/checkmate are derived from the move list instead).
    pub fn is_terminal_draw(&self) -> bool {
        self.chess.is_insufficient_material() || self.chess.halfmoves() >= 100
    }

    /// Number of distinct squares attacked by `color`, computed as a
    /// bitboard union (no allocation — the evaluation hot path).
    pub fn attacked_count(&self, color: Color) -> usize {
        let mut union = Bitboard::EMPTY;
        for (sq, piece) in self.chess.board().iter() {
            if piece.color == color.to_shak() {
                union |= self.chess.board().attacks_from(sq);
            }
        }
        union.count()
    }

    /// Every occupied square with its piece, as an iterator (no Vec).
    pub fn pieces_iter(&self) -> impl Iterator<Item = (Square, Color, PieceKind)> + '_ {
        self.chess.board().iter().map(|(sq, p)| {
            (
                Square::from_shak(sq),
                Color::from_shak(p.color),
                PieceKind::from_shak(p.role),
            )
        })
    }

    /// All squares attacked by any piece of `color`.
    #[allow(dead_code)] // M4 hanging-piece detection + tests (hot path uses attacked_count)
    pub fn attacked_by(&self, color: Color) -> HashSet<Square> {
        let mut out = HashSet::new();
        for (sq, piece) in self.chess.board().iter() {
            if piece.color == color.to_shak() {
                for target in self.chess.board().attacks_from(sq) {
                    out.insert(Square::from_shak(target));
                }
            }
        }
        out
    }

    /// Which pieces attack `sq` (for hanging-piece detection, PLAN §7.3).
    #[allow(dead_code)] // M4 hanging-piece detection + tests
    pub fn attackers_of(&self, sq: Square) -> Vec<(Color, PieceKind)> {
        let mut out = Vec::new();
        for (from, piece) in self.chess.board().iter() {
            if self.chess.board().attacks_from(from).contains(sq.to_shak()) {
                out.push((
                    Color::from_shak(piece.color),
                    PieceKind::from_shak(piece.role),
                ));
            }
        }
        out
    }

    /// Legal-move tree node count (self-check spot values, AGENTS.md §Tests).
    pub fn perft(&self, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut nodes = 0u64;
        for m in self.chess.legal_moves() {
            let mut child = self.chess.clone();
            child.play_unchecked(&m);
            nodes += Board { chess: child }.perft(depth - 1);
        }
        nodes
    }

    pub fn fullmove_number(&self) -> u32 {
        u32::from(NonZeroU32::get(self.chess.fullmoves()))
    }

}

/// Plain-text board for the feedback console `board` command.
pub fn ascii(board: &Board) -> String {
    let mut out = String::new();
    for rank in (0..8u8).rev() {
        out.push_str(&format!("{} ", rank + 1));
        for file in 0..8u8 {
            let sq = Square::from_coords(file, rank);
            match board.piece_at(sq) {
                Some((Color::White, kind)) => out.push(kind.letter()),
                Some((Color::Black, kind)) => {
                    out.push_str(&kind.letter().to_lowercase().to_string())
                }
                None => out.push('.'),
            }
            out.push(' ');
        }
        out.push('\n');
    }
    out.push_str("  a b c d e f g h");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startpos_has_20_legal_moves() {
        let b = Board::startpos();
        assert_eq!(b.legal_moves().len(), 20);
        assert_eq!(b.legal_from(Square::from_uci("e2").unwrap()).len(), 2);
    }

    #[test]
    fn plays_uci_sequence_and_fen_matches() {
        let mut b = Board::startpos();
        b.play_uci("e2e4").unwrap();
        b.play_uci("e7e5").unwrap();
        b.play_uci("g1f3").unwrap();
        let fen = b.to_fen();
        assert!(
            fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq -"),
            "unexpected FEN: {fen}"
        );
        assert_eq!(b.turn(), Color::Black);
    }

    #[test]
    fn invalid_fen_is_an_error_not_a_panic() {
        assert!(Board::from_fen("not a fen").is_err());
        assert!(Board::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err()); // no kings
    }

    #[test]
    fn promotion_and_capture_flags() {
        let mut b = Board::from_fen("8/P7/8/8/8/8/k6K/8 w - - 0 1").unwrap();
        let promo = b
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == "a7a8q")
            .expect("a7a8q must be legal");
        assert_eq!(promo.promotion, Some(PieceKind::Queen));
        b.play(&promo).unwrap();
        assert_eq!(
            b.piece_at(Square::from_uci("a8").unwrap()),
            Some((Color::White, PieceKind::Queen))
        );

        let mut b = Board::startpos();
        b.play_uci("e2e4").unwrap();
        b.play_uci("d7d5").unwrap();
        let cap = b
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == "e4d5")
            .expect("e4d5 must be legal");
        assert_eq!(cap.captured, Some(PieceKind::Pawn));
    }

    #[test]
    fn castling_uci_and_san() {
        let mut b = Board::startpos();
        for u in ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"] {
            b.play_uci(u).unwrap();
        }
        let castle = b
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == "e1g1")
            .unwrap();
        assert_eq!(castle.uci, "e1g1");
        assert_eq!(b.san_of(&castle), "O-O");
        b.play(&castle).unwrap();
        assert_eq!(
            b.piece_at(Square::from_uci("g1").unwrap()),
            Some((Color::White, PieceKind::King))
        );
    }

    #[test]
    fn attackers_of_detects_attack() {
        let b = Board::from_fen("4k3/8/8/8/8/5p2/4P3/4K3 w - - 0 1").unwrap();
        let attackers = b.attackers_of(Square::from_uci("e2").unwrap());
        assert!(attackers.contains(&(Color::Black, PieceKind::Pawn)));
        assert!(b.attacked_by(Color::Black).contains(&Square::from_uci("e2").unwrap()));
    }

    #[test]
    fn perft_spot_values() {
        let start = Board::startpos();
        assert_eq!(start.perft(1), 20);
        assert_eq!(start.perft(2), 400);
        assert_eq!(start.perft(3), 8902);
        let kiwipete = Board::from_fen(
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        )
        .unwrap();
        assert_eq!(kiwipete.perft(2), 2039);
    }

    fn sq(uci: &str) -> Square {
        Square::from_uci(uci).expect("valid square")
    }

    #[test]
    fn pseudo_legal_from_knight_pin_excludes_legal_moves() {
        let b = Board::from_fen("4r1k1/8/8/8/8/8/4N3/4K3 w - - 0 1").unwrap();
        let from = sq("e2");
        assert!(b.legal_from(from).is_empty(), "pinned knight has no legal move");
        let pseudo = b.pseudo_legal_from(from);
        let expected = ["c1", "c3", "d4", "f4", "g3", "g1"];
        assert_eq!(pseudo.len(), expected.len(), "pseudo={pseudo:?}");
        for u in expected {
            assert!(pseudo.contains(&sq(u)), "missing {u} in {pseudo:?}");
        }
    }

    #[test]
    fn pseudo_legal_from_rook_pin_along_file() {
        let b = Board::from_fen("4r1k1/8/8/8/8/8/4R3/4K3 w - - 0 1").unwrap();
        let from = sq("e2");
        let legal: Vec<Square> = b.legal_from(from).iter().map(|m| m.to).collect();
        let pseudo = b.pseudo_legal_from(from);
        assert!(legal.contains(&sq("e3")), "pin-ray move stays legal: {legal:?}");
        assert!(legal.contains(&sq("e8")), "capturing the pinning rook is legal");
        for u in ["a2", "b2", "c2", "d2", "f2", "g2", "h2"] {
            assert!(pseudo.contains(&sq(u)), "{u} should be pseudo-legal");
            assert!(!legal.contains(&sq(u)), "{u} exposes the king: illegal");
        }
    }

    #[test]
    fn pseudo_legal_from_king_into_attack() {
        let b = Board::from_fen("7k/8/8/8/8/8/6r1/4K3 w - - 0 1").unwrap();
        let from = sq("e1");
        let legal: Vec<Square> = b.legal_from(from).iter().map(|m| m.to).collect();
        let pseudo = b.pseudo_legal_from(from);
        for u in ["d2", "e2", "f2"] {
            assert!(pseudo.contains(&sq(u)), "{u} pseudo-legal");
            assert!(!legal.contains(&sq(u)), "{u} attacked by rook g2");
        }
        for u in ["d1", "f1"] {
            assert!(legal.contains(&sq(u)), "{u} legal: {legal:?}");
            assert!(pseudo.contains(&sq(u)));
        }
        assert!(!pseudo.contains(&from), "own square is not a destination");
    }

    #[test]
    fn pseudo_legal_from_castling_through_check() {
        let b = Board::from_fen("5rk1/8/8/8/8/8/8/4K2R w K - 0 1").unwrap();
        let from = sq("e1");
        let legal: Vec<Square> = b.legal_from(from).iter().map(|m| m.to).collect();
        let pseudo = b.pseudo_legal_from(from);
        assert!(pseudo.contains(&sq("g1")), "castling target is pseudo-legal");
        assert!(!legal.contains(&sq("g1")), "castling through check is illegal");
        assert!(pseudo.contains(&sq("f1")) && !legal.contains(&sq("f1")));
    }

    #[test]
    fn pseudo_legal_from_pinned_en_passant() {
        let b = Board::from_fen("8/8/8/KPp4r/8/8/8/7k w - c6 0 2").unwrap();
        let from = sq("b5");
        let legal: Vec<Square> = b.legal_from(from).iter().map(|m| m.to).collect();
        let pseudo = b.pseudo_legal_from(from);
        assert!(pseudo.contains(&sq("c6")), "ep target is pseudo-legal: {pseudo:?}");
        assert!(!legal.contains(&sq("c6")), "ep exposes the king: illegal");
        assert!(pseudo.contains(&sq("b6")));
        assert!(legal.contains(&sq("b6")));
        assert!(!pseudo.contains(&sq("a6")), "empty diagonal is not pseudo-legal");
        assert!(!pseudo.contains(&sq("b7")), "single-step pawn on fifth rank");
    }

    #[test]
    fn pseudo_legal_from_pawn_has_no_diagonal_noise() {
        let b = Board::from_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1").unwrap();
        let pseudo = b.pseudo_legal_from(sq("e2"));
        assert!(pseudo.contains(&sq("e3")) && pseudo.contains(&sq("e4")));
        assert!(!pseudo.contains(&sq("d3")) && !pseudo.contains(&sq("f3")));
        assert!(!pseudo.contains(&sq("e5")), "two-step limited to start rank");
        assert!(b.pseudo_legal_from(sq("a1")).is_empty(), "empty square");
        assert!(b.pseudo_legal_from(sq("e8")).is_empty(), "enemy piece not to move");
    }

    #[test]
    fn pseudo_legal_from_stops_before_blocker() {
        let b = Board::from_fen("4k3/8/8/8/8/p7/8/R3K3 w - - 0 1").unwrap();
        let pseudo = b.pseudo_legal_from(sq("a1"));
        assert!(pseudo.contains(&sq("a2")) && pseudo.contains(&sq("a3")));
        assert!(!pseudo.contains(&sq("a4")), "beyond blocker not pseudo-legal");
        assert!(pseudo.contains(&sq("b1")) && pseudo.contains(&sq("d1")));
        assert!(!pseudo.contains(&sq("e1")), "own king blocks");
    }

    #[test]
    fn pseudo_legal_from_own_piece_blocks() {
        let b = Board::from_fen("4k3/8/8/8/8/8/P7/R3K3 w - - 0 1").unwrap();
        let pseudo = b.pseudo_legal_from(sq("a1"));
        assert!(!pseudo.contains(&sq("a2")), "own pawn blocked, not a target");
        assert!(!pseudo.contains(&sq("a3")), "beyond own blocker");
        assert!(pseudo.contains(&sq("b1")));
    }

    #[test]
    fn castling_queenside_legal_and_blocked() {
        // Clear queenside: c1 is both pseudo-legal and legal.
        let clear = Board::from_fen("4k3/8/8/8/8/8/8/R3K3 w Q - 0 1").unwrap();
        let from = sq("e1");
        let pseudo = clear.pseudo_legal_from(from);
        let legal: Vec<Square> = clear.legal_from(from).iter().map(|m| m.to).collect();
        assert!(pseudo.contains(&sq("c1")), "c1 pseudo-legal: {pseudo:?}");
        assert!(legal.contains(&sq("c1")), "c1 legal: {legal:?}");

        // b1 attacked by an enemy rook still allows castling: the king
        // only visits d1 and c1, never b1.
        let b1_attacked = Board::from_fen("1r2k3/8/8/8/8/8/8/R3K3 w Q - 0 1").unwrap();
        let pseudo = b1_attacked.pseudo_legal_from(from);
        let legal: Vec<Square> = b1_attacked.legal_from(from).iter().map(|m| m.to).collect();
        assert!(pseudo.contains(&sq("c1")), "c1 pseudo-legal: {pseudo:?}");
        assert!(legal.contains(&sq("c1")), "attacked b1 does not block c1: {legal:?}");

        // Occupied b1 or d1 removes c1 from both lists.
        for fen in [
            "4k3/8/8/8/8/8/8/RN2K3 w Q - 0 1",
            "4k3/8/8/8/8/8/8/R2BK3 w Q - 0 1",
        ] {
            let blocked = Board::from_fen(fen).unwrap();
            let pseudo = blocked.pseudo_legal_from(from);
            let legal: Vec<Square> = blocked.legal_from(from).iter().map(|m| m.to).collect();
            assert!(
                !pseudo.contains(&sq("c1")),
                "{fen}: c1 not pseudo-legal: {pseudo:?}"
            );
            assert!(!legal.contains(&sq("c1")), "{fen}: c1 not legal: {legal:?}");
        }
    }

    #[test]
    fn castling_pseudo_legal_while_king_in_check() {
        let b = Board::from_fen("4r1k1/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
        let from = sq("e1");
        let pseudo = b.pseudo_legal_from(from);
        let legal: Vec<Square> = b.legal_from(from).iter().map(|m| m.to).collect();
        assert!(
            pseudo.contains(&sq("g1")) && pseudo.contains(&sq("c1")),
            "pseudo={pseudo:?}"
        );
        assert!(!legal.contains(&sq("g1")), "kingside illegal in check: {legal:?}");
        assert!(!legal.contains(&sq("c1")), "queenside illegal in check: {legal:?}");
    }

    #[test]
    fn black_castling_and_pawn_double_push() {
        let b = Board::from_fen("r3k2r/8/8/8/8/8/8/4K3 b kq - 0 1").unwrap();
        let pseudo = b.pseudo_legal_from(sq("e8"));
        assert!(
            pseudo.contains(&sq("g8")),
            "black kingside pseudo-legal: {pseudo:?}"
        );
        assert!(
            pseudo.contains(&sq("c8")),
            "black queenside pseudo-legal: {pseudo:?}"
        );

        let pawn = Board::from_fen("4k3/4p3/8/8/8/8/8/4K3 b - - 0 1").unwrap();
        let pseudo = pawn.pseudo_legal_from(sq("e7"));
        assert!(
            pseudo.contains(&sq("e6")) && pseudo.contains(&sq("e5")),
            "pseudo={pseudo:?}"
        );
        assert!(!pseudo.contains(&sq("e4")), "double push stops at e5: {pseudo:?}");
    }
}
