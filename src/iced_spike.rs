//! Iced migration spike (PLAN.md section 12, phase 2): a board-only
//! Iced shell behind the `iced-spike` feature and the `--iced` flag.
//! Scope is deliberately minimal: one window, the board with the
//! embedded piece PNGs, click/drag moves (mouse-area press/release plus
//! tracked hover point), promotion buttons, New game / Undo, and one
//! engine reply per move. The shipped UI stays eframe/egui until this
//! spike passes its gate on macOS arm64 and Windows; the CPU
//! (tiny-skia) renderer is spike-only."""

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use iced::widget::{button, column, container, mouse_area, row, text, Image};
use iced::{Background, Border, Color, Element, Length, Shadow, Size, Task, Theme};

use crate::board::{Board, Color as PieceColor, Move, PieceKind, Square};
use crate::engine::{choose_candidate, EngineId, SearchContext, SearchPurpose, SearchRequest};
use crate::engines;
use crate::l10n;
use crate::pieces;
use crate::settings::Settings;

const CELL: f32 = 64.0;
const ACCENT: Color = Color {
    r: 46.0 / 255.0,
    g: 125.0 / 255.0,
    b: 91.0 / 255.0,
    a: 1.0,
};
const SQ_LIGHT: Color = Color {
    r: 232.0 / 255.0,
    g: 216.0 / 255.0,
    b: 176.0 / 255.0,
    a: 1.0,
};
const SQ_DARK: Color = Color {
    r: 138.0 / 255.0,
    g: 90.0 / 255.0,
    b: 51.0 / 255.0,
    a: 1.0,
};
const LAST_MOVE_TINT: Color = Color {
    r: 1.0,
    g: 220.0 / 255.0,
    b: 80.0 / 255.0,
    a: 90.0 / 255.0,
};
const TARGET_TINT: Color = Color {
    r: 46.0 / 255.0,
    g: 125.0 / 255.0,
    b: 91.0 / 255.0,
    a: 110.0 / 255.0,
};

#[derive(Debug, Clone)]
enum Message {
    Hover(f32, f32),
    Press,
    Release,
    NewGame,
    Undo,
    Promote(String),
    EngineReply(u64, Option<String>),
}

struct SpikeState {
    board: Board,
    fen_stack: Vec<String>,
    last_move: Option<(Square, Square)>,
    selected: Option<Square>,
    targets: Vec<Move>,
    pending_promotion: Option<Vec<Move>>,
    press_square: Option<Square>,
    hover: (f32, f32),
    pending_engine: bool,
    search_id: u64,
    lang: String,
    theme_setting: String,
    opponent_engine: EngineId,
    level: u8,
    handles: HashMap<(PieceColor, PieceKind), Handle>,
}

impl Default for SpikeState {
    fn default() -> Self {
        let settings = Settings::load();
        let lang = l10n::resolve(&settings.language, l10n::system_locale().as_deref()).to_string();
        let opponent_engine = engines::all_engines()
            .into_iter()
            .find(|i| i.id == settings.opponent_engine)
            .map(|i| i.id)
            .unwrap_or(engines::DEFAULT_ENGINE);
        let mut handles = HashMap::new();
        for (color, kind) in pieces::ALL {
            handles.insert(
                (color, kind),
                Handle::from_bytes(pieces::bytes_of(color, kind).to_vec()),
            );
        }
        SpikeState {
            board: Board::startpos(),
            fen_stack: Vec::new(),
            last_move: None,
            selected: None,
            targets: Vec::new(),
            pending_promotion: None,
            press_square: None,
            hover: (0.0, 0.0),
            pending_engine: false,
            search_id: 0,
            lang,
            theme_setting: settings.theme.clone(),
            opponent_engine,
            level: settings.level,
            handles,
        }
    }
}

impl SpikeState {
    fn tr(&self, key: &str, args: &[&str]) -> String {
        l10n::tr(&self.lang, key, args)
    }

    fn is_game_over(&self) -> bool {
        self.board.is_checkmate() || self.board.is_stalemate() || self.board.is_draw()
    }

    fn can_user_move(&self) -> bool {
        !self.is_game_over()
            && !self.pending_engine
            && self.board.turn() == PieceColor::White
    }

    fn square_at_hover(&self) -> Option<Square> {
        let (x, y) = self.hover;
        if !(0.0..CELL * 8.0).contains(&x) || !(0.0..CELL * 8.0).contains(&y) {
            return None;
        }
        let file = (x / CELL) as u8;
        let rank_from_top = (y / CELL) as u8;
        Some(Square::from_coords(file, 7 - rank_from_top))
    }

    fn play_recorded(&mut self, m: Move) -> bool {
        self.fen_stack.push(self.board.to_fen());
        if self.board.play(&m).is_err() {
            self.fen_stack.pop();
            return false;
        }
        self.last_move = Some((m.from, m.to));
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
        true
    }

    /// After a move landed: ask the engine if it is Black to move.
    fn engine_task(&mut self) -> Task<Message> {
        if self.is_game_over() || self.board.turn() != PieceColor::Black {
            return Task::none();
        }
        self.pending_engine = true;
        self.search_id += 1;
        let id = self.search_id;
        let fen = self.board.to_fen();
        let engine_id = self.opponent_engine;
        let level = self.level;
        Task::perform(
            async move { (id, spike_search(fen, engine_id, level)) },
            |(id, uci)| Message::EngineReply(id, uci),
        )
    }

    fn apply_user_move(&mut self, m: Move) -> Task<Message> {
        if !self.can_user_move() || !self.play_recorded(m) {
            return Task::none();
        }
        self.engine_task()
    }

    fn handle_press(&mut self, sq: Square) -> Task<Message> {
        if self.pending_promotion.is_some() || !self.can_user_move() {
            return Task::none();
        }
        if let Some(sel) = self.selected {
            let dest: Vec<Move> = self
                .targets
                .iter()
                .filter(|m| m.from == sel && m.to == sq)
                .cloned()
                .collect();
            if dest.len() > 1 {
                self.pending_promotion = Some(dest);
                return Task::none();
            }
            if let Some(m) = dest.into_iter().next() {
                return self.apply_user_move(m);
            }
        }
        match self.board.piece_at(sq) {
            Some((color, _)) if color == self.board.turn() => {
                self.selected = Some(sq);
                self.targets = self.board.legal_from(sq);
            }
            _ => {
                self.selected = None;
                self.targets.clear();
            }
        }
        Task::none()
    }

    fn handle_release(&mut self, sq: Square) -> Task<Message> {
        let Some(from) = self.press_square else {
            return Task::none();
        };
        if self.pending_promotion.is_some() || sq == from || !self.can_user_move() {
            return Task::none();
        }
        if self.selected == Some(from) {
            let dest: Vec<Move> = self
                .targets
                .iter()
                .filter(|m| m.from == from && m.to == sq)
                .cloned()
                .collect();
            if dest.len() > 1 {
                self.pending_promotion = Some(dest);
            } else if let Some(m) = dest.into_iter().next() {
                return self.apply_user_move(m);
            }
        }
        Task::none()
    }

    fn undo(&mut self) {
        if self.pending_engine {
            return;
        }
        // Vs-engine undo: pop back to White to move (two plies usual).
        for _ in 0..2 {
            let Some(fen) = self.fen_stack.pop() else { break };
            if let Ok(b) = Board::from_fen(&fen) {
                self.board = b;
            }
            self.last_move = None;
            if self.board.turn() == PieceColor::White {
                break;
            }
        }
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
    }

    fn reset(&mut self) {
        self.search_id += 1; // stale engine replies are ignored
        self.pending_engine = false;
        self.board = Board::startpos();
        self.fen_stack.clear();
        self.last_move = None;
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
    }

    fn color_name(&self, c: PieceColor) -> String {
        match c {
            PieceColor::White => self.tr("app.white", &[]),
            PieceColor::Black => self.tr("app.black", &[]),
        }
    }

    fn status_text(&self) -> String {
        if self.pending_engine {
            let (depth, _) = crate::app::level_params(self.level);
            return self.tr("app.engine_thinking", &[&depth.to_string()]);
        }
        if self.board.is_checkmate() {
            let winner = self.color_name(self.board.turn().opposite());
            return self.tr("app.checkmate", &[&winner]);
        }
        if self.board.is_stalemate() {
            return self.tr("app.stalemate", &[]);
        }
        if self.board.is_draw() {
            return self.tr("app.draw", &[]);
        }
        let mut s = format!("{}: {}", self.tr("app.turn", &[]), self.color_name(self.board.turn()));
        if self.board.is_check() {
            s.push_str(&format!(" — {}", self.tr("app.check", &[])));
        }
        s
    }
}

fn spike_search(fen: String, engine_id: EngineId, level: u8) -> Option<String> {
    let mut eng = engines::create_engine(engine_id)?;
    let board = Board::from_fen(&fen).ok()?;
    let (depth, time_ms) = crate::app::level_params(level);
    let cancel = AtomicBool::new(false);
    let req = SearchRequest {
        engine_id,
        fen,
        request_id: 1,
        purpose: SearchPurpose::Opponent { level },
        multipv: 1,
        max_depth: depth,
        time_ms,
        seed: 1,
    };
    let mut ctx = SearchContext::new(Instant::now() + Duration::from_millis(time_ms.max(1)), &cancel);
    let out = eng.search(&board, &req, &mut ctx)?;
    let idx = choose_candidate(&out.ranked, &req.purpose, 1);
    out.ranked.get(idx).map(|c| c.move_uci.clone())
}

fn update(state: &mut SpikeState, message: Message) -> Task<Message> {
    match message {
        Message::Hover(x, y) => {
            state.hover = (x, y);
            Task::none()
        }
        Message::Press => {
            let Some(sq) = state.square_at_hover() else {
                return Task::none();
            };
            state.press_square = Some(sq);
            state.handle_press(sq)
        }
        Message::Release => {
            let task = match state.square_at_hover() {
                Some(sq) => state.handle_release(sq),
                None => Task::none(),
            };
            state.press_square = None;
            task
        }
        Message::NewGame => {
            state.reset();
            Task::none()
        }
        Message::Undo => {
            state.undo();
            Task::none()
        }
        Message::Promote(uci) => {
            let chosen = state
                .pending_promotion
                .as_ref()
                .and_then(|opts| opts.iter().find(|m| m.uci == uci).cloned());
            match chosen {
                Some(m) => state.apply_user_move(m),
                None => Task::none(),
            }
        }
        Message::EngineReply(id, uci) => {
            if id != state.search_id {
                return Task::none(); // stale reply from before a reset
            }
            state.pending_engine = false;
            if let Some(uci) = uci {
                if let Some(m) = state.board.legal_moves().into_iter().find(|m| m.uci == uci) {
                    state.play_recorded(m);
                }
            }
            Task::none()
        }
    }
}

fn square_color(state: &SpikeState, sq: Square) -> Color {
    let dark = (sq.file() + sq.rank()) % 2 == 0;
    let mut c = if dark { SQ_DARK } else { SQ_LIGHT };
    if let Some((f, t)) = state.last_move {
        if sq == f || sq == t {
            c = blend(c, LAST_MOVE_TINT);
        }
    }
    let is_target = state
        .targets
        .iter()
        .any(|m| m.to == sq && state.selected == Some(m.from));
    if is_target {
        c = blend(c, TARGET_TINT);
    }
    c
}

fn blend(base: Color, over: Color) -> Color {
    let a = over.a;
    Color::from_rgb(
        base.r * (1.0 - a) + over.r * a,
        base.g * (1.0 - a) + over.g * a,
        base.b * (1.0 - a) + over.b * a,
    )
}

fn cell_view(state: &SpikeState, sq: Square) -> Element<'_, Message> {
    let bg = square_color(state, sq);
    let selected = state.selected == Some(sq);
    let content: Element<'_, Message> = match state.board.piece_at(sq) {
        Some((color, kind)) => match state.handles.get(&(color, kind)) {
            Some(handle) => Image::new(handle.clone())
                .width(Length::Fixed(52.0))
                .height(Length::Fixed(52.0))
                .into(),
            None => text(kind.letter().to_string()).size(28.0).into(),
        },
        None => {
            let is_target = state
                .targets
                .iter()
                .any(|m| m.to == sq && state.selected == Some(m.from));
            if is_target {
                text("●").size(20.0).style(|_| text::Style { color: Some(ACCENT) }).into()
            } else {
                text("").into()
            }
        }
    };
    let border = if selected {
        let mut b = Border::default();
        b.color = ACCENT;
        b.width = 3.0;
        b
    } else {
        Border::default()
    };
    container(content)
        .width(Length::Fixed(CELL))
        .height(Length::Fixed(CELL))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border,
            text_color: None,
            shadow: Shadow::default(),
        })
        .into()
}

fn accent_button(label: String, message: Message) -> Element<'static, Message> {
    button(text(label).size(15.0))
        .padding([10, 18])
        .style(|_theme: &Theme, _status: button::Status| button::Style {
            background: Some(Background::Color(ACCENT)),
            text_color: Color::WHITE,
            border: Border::default(),
            shadow: Shadow::default(),
        })
        .on_press(message)
        .into()
}

fn plain_button(label: String, message: Message) -> Element<'static, Message> {
    button(text(label).size(15.0))
        .padding([10, 18])
        .on_press(message)
        .into()
}

fn view(state: &SpikeState) -> Element<'_, Message> {
    let mut rows = Vec::new();
    for row_idx in 0..8u8 {
        let mut cells = Vec::new();
        for file in 0..8u8 {
            cells.push(cell_view(state, Square::from_coords(file, 7 - row_idx)));
        }
        rows.push(row(cells).spacing(0).into());
    }
    let board_grid = column(rows).spacing(0);
    let board = mouse_area(board_grid)
        .on_move(|p| Message::Hover(p.x, p.y))
        .on_press(Message::Press)
        .on_release(Message::Release);

    let controls = row(vec![
        accent_button(format!("♟ {}", state.tr("app.new_game", &[])), Message::NewGame),
        plain_button(format!("⟲ {}", state.tr("app.undo", &[])), Message::Undo),
        text(state.status_text()).size(16.0).into(),
    ])
    .spacing(14)
    .align_y(iced::Alignment::Center);

    let mut page = column(vec![board.into(), controls.into()])
        .spacing(14)
        .padding(16);

    if let Some(options) = &state.pending_promotion {
        let keys = [
            (PieceKind::Queen, "piece.queen", "♛"),
            (PieceKind::Rook, "piece.rook", "♜"),
            (PieceKind::Bishop, "piece.bishop", "♝"),
            (PieceKind::Knight, "piece.knight", "♞"),
        ];
        let mut promo_row = Vec::new();
        for (kind, key, glyph) in keys {
            if let Some(m) = options.iter().find(|m| m.promotion == Some(kind)) {
                promo_row.push(accent_button(
                    format!("{} {}", glyph, state.tr(key, &[])),
                    Message::Promote(m.uci.clone()),
                ));
            }
        }
        page = page.push(row(promo_row).spacing(10));
    }

    container(page)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .into()
}

fn window_icon() -> Option<iced::window::Icon> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = (img.width(), img.height());
    iced::window::icon::from_rgba(img.into_raw(), width, height).ok()
}

pub fn run() -> Result<(), iced::Error> {
    iced::application("SimpleChess - Iced spike", update, view)
        .window(iced::window::Settings {
            size: Size::new(560.0, 720.0),
            min_size: Some(Size::new(540.0, 640.0)),
            icon: window_icon(),
            ..Default::default()
        })
        .theme(|state: &SpikeState| match state.theme_setting.as_str() {
            "light" => Theme::Light,
            _ => Theme::Dark,
        })
        .run()
}
