//! Chess rules adapter: the ONLY module that talks to shakmaty 0.27.
//!
//! Shakmaty API used here (verified against 0.27.3 sources):
//! `Chess::default()`, `Fen::into_position(CastlingMode::Standard)`,
//! `Position::{board, turn, legal_moves, play_unchecked, is_check,
//! is_checkmate, is_stalemate, is_insufficient_material, halfmoves,
//! into_setup}`, `Board::{piece_at, attacks_from, iter}`,
//! `uci::UciMove::{from_standard, to_move}`, `SanPlus::from_move`.

use std::collections::HashSet;
use std::num::NonZeroU32;

use shakmaty::{
    fen::Fen, Bitboard, CastlingMode, Chess, EnPassantMode, File, Move as ShakMove, Piece,
    Position, Rank, Role, Square as ShakSquare,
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
}
