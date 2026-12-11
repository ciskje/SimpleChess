//! Slint evaluation spike (see spikes/slint-board/README.md).
//! Deliberately separate from the shipped binary: its own crate, its
//! own Cargo.lock, shakmaty used directly (spike only). Hotseat board
//! only — no engine, no settings file, no network.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use shakmaty::{Chess, Color, Piece, Position, Role, Square};

slint::include_modules!();

const SQ_LIGHT: slint::Color = slint::Color::from_rgb_u8(232, 216, 176);
const SQ_DARK: slint::Color = slint::Color::from_rgb_u8(138, 90, 51);
const LAST_MOVE: slint::Color = slint::Color::from_argb_u8(90, 255, 220, 80);

#[derive(Clone, Copy)]
struct Labels {
    new_game: &'static str,
    engine: &'static str,
    about: &'static str,
    ready: &'static str,
    moved: &'static str,
    file: &'static str,
    game: &'static str,
    view: &'static str,
    help: &'static str,
}

const EN: Labels = Labels {
    new_game: "New game",
    engine: "Engine:",
    about: "About",
    ready: "Ready (hotseat spike, no engine)",
    moved: "played",
    file: "File",
    game: "Game",
    view: "View",
    help: "Help",
};

const IT: Labels = Labels {
    new_game: "Nuova partita",
    engine: "Motore:",
    about: "Informazioni",
    ready: "Pronto (spike in due giocatori, nessun motore)",
    moved: "ha giocato",
    file: "File",
    game: "Partita",
    view: "Vista",
    help: "Aiuto",
};

fn piece_png_name(color: Color, role: Role) -> String {
    let side = if color == Color::White { "white" } else { "black" };
    let kind = match role {
        Role::King => "king",
        Role::Queen => "queen",
        Role::Rook => "rook",
        Role::Bishop => "bishop",
        Role::Knight => "knight",
        Role::Pawn => "pawn",
    };
    format!("{side}-{kind}.png")
}

fn load_piece_images() -> HashMap<(Color, Role), slint::Image> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/pieces");
    let mut map = HashMap::new();
    for color in [Color::White, Color::Black] {
        for role in [
            Role::King,
            Role::Queen,
            Role::Rook,
            Role::Bishop,
            Role::Knight,
            Role::Pawn,
        ] {
            let path = root.join(piece_png_name(color, role));
            match std::fs::read(&path).ok().and_then(|bytes| {
                image::load_from_memory(&bytes).ok().map(|img| img.to_rgba8())
            }) {
                Some(rgba) => {
                    let (w, h) = (rgba.width(), rgba.height());
                    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
                    buffer.make_mut_bytes().copy_from_slice(rgba.as_raw());
                    map.insert((color, role), slint::Image::from_rgba8(buffer));
                }
                None => {
                    eprintln!("warning: could not load {}", path.display());
                }
            }
        }
    }
    map
}

struct Spike {
    board: Chess,
    selected: Option<Square>,
    last_move: Option<(Square, Square)>,
    italian: bool,
    images: HashMap<(Color, Role), slint::Image>,
}

impl Spike {
    fn labels(&self) -> Labels {
        if self.italian { IT } else { EN }
    }

    fn refresh(&self, ui: &AppWindow) {
        let mut squares = Vec::with_capacity(64);
        for idx in 0..64u8 {
            let file = idx % 8;
            let rank = 7 - idx / 8;
            let sq = Square::new((rank as u32) * 8 + file as u32);
            let dark = (file + rank) % 2 == 0;
            let mut bg = if dark { SQ_DARK } else { SQ_LIGHT };
            if let Some((f, t)) = self.last_move {
                if sq == f || sq == t {
                    bg = slint::Color::from_rgb_u8(
                        ((bg.red() as u16 * 165 + 255 * 90) / 255) as u8,
                        ((bg.green() as u16 * 165 + 220 * 90) / 255) as u8,
                        ((bg.blue() as u16 * 165 + 80 * 90) / 255) as u8,
                    );
                    let _ = LAST_MOVE;
                }
            }
            let img = self
                .board
                .board()
                .piece_at(sq)
                .and_then(|p: Piece| self.images.get(&(p.color, p.role)).cloned())
                .unwrap_or_default();
            squares.push(SquareData {
                bg,
                img,
                sel: self.selected == Some(sq),
            });
        }
        ui.set_squares(slint::ModelRc::new(slint::VecModel::from(squares)));
    }

    fn set_status(&self, ui: &AppWindow, text: String) {
        ui.set_status(slint::SharedString::from(text));
    }

    fn apply_labels(&self, ui: &AppWindow) {
        let l = self.labels();
        ui.set_new_game_label(l.new_game.into());
        ui.set_engine_label(l.engine.into());
        ui.set_about_label(l.about.into());
        ui.set_file_label(l.file.into());
        ui.set_game_label(l.game.into());
        ui.set_view_label(l.view.into());
        ui.set_help_label(l.help.into());
        ui.set_lang_button_label((if self.italian { "English" } else { "Italiano" }).into());
    }

    fn on_square(&mut self, ui: &AppWindow, idx: i32) {
        let idx = idx as u8;
        let file = idx % 8;
        let rank = 7 - idx / 8;
        let sq = Square::new((rank as u32) * 8 + file as u32);
        if let Some(from) = self.selected {
            if let Some(mv) = self
                .board
                .legal_moves()
                .into_iter()
                .filter(|m| m.from() == Some(from) && m.to() == sq)
                .min_by_key(|m| (m.promotion() != Some(Role::Queen)) as u8)
            {
                let mover_is_white = self.board.turn() == Color::White;
                let uci = mv.to_string();
                match self.board.clone().play(&mv) {
                    Ok(next) => {
                        self.board = next;
                        self.selected = None;
                        self.last_move = Some((from, sq));
                        let l = self.labels();
                        let who = if mover_is_white {
                            if self.italian { "Bianco" } else { "White" }
                        } else if self.italian {
                            "Nero"
                        } else {
                            "Black"
                        };
                        self.set_status(ui, format!("{who} {moved} {uci}", moved = l.moved));
                        self.refresh(ui);
                        return;
                    }
                    Err(_) => {
                        self.selected = None;
                        self.refresh(ui);
                        return;
                    }
                }
            }
            self.selected = None;
            self.refresh(ui);
            return;
        }
        if let Some(piece) = self.board.board().piece_at(sq) {
            if piece.color == self.board.turn() {
                self.selected = Some(sq);
                self.refresh(ui);
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = AppWindow::new()?;
    let about = AboutWindow::new()?;
    about.set_about_text(
        "SimpleChess Slint spike — evaluation only, not shipped.\n\
         Provider/license note: Slint itself is dual-licensed (GPLv3/commercial);\n\
         see the spike README before any real port."
            .into(),
    );
    let about_weak = about.as_weak();
    about.on_closed(move || {
        if let Some(w) = about_weak.upgrade() {
            let _ = w.hide();
        }
    });

    let spike = Spike {
        board: Chess::default(),
        selected: None,
        last_move: None,
        italian: false,
        images: load_piece_images(),
    };
    spike.apply_labels(&ui);
    ui.set_engines(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from("Ember"),
        slint::SharedString::from("Qwen4"),
        slint::SharedString::from("DeepSeek"),
        slint::SharedString::from("Argon"),
        slint::SharedString::from("Spark"),
        slint::SharedString::from("Orion"),
    ])));
    spike.set_status(&ui, spike.labels().ready.to_string());
    spike.refresh(&ui);

    let ui_weak = ui.as_weak();
    let spike = Rc::new(std::cell::RefCell::new(spike));
    let spike_click = spike.clone();
    ui.on_square_clicked(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            spike_click.borrow_mut().on_square(&ui, idx);
        }
    });
    let ui_weak = ui.as_weak();
    let spike_new = spike.clone();
    ui.on_new_game(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = spike_new.borrow_mut();
            s.board = Chess::default();
            s.selected = None;
            s.last_move = None;
            let ready = s.labels().ready.to_string();
            s.set_status(&ui, ready);
            s.refresh(&ui);
        }
    });
    let ui_weak = ui.as_weak();
    let spike_lang = spike.clone();
    ui.on_toggle_lang(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = spike_lang.borrow_mut();
            s.italian = !s.italian;
            s.apply_labels(&ui);
            let ready = s.labels().ready.to_string();
            s.set_status(&ui, ready);
            s.refresh(&ui);
        }
    });
    let ui_weak = ui.as_weak();
    let spike_eng = spike.clone();
    ui.on_engine_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let s = spike_eng.borrow();
            let names = ["Ember", "Qwen4", "DeepSeek", "Argon", "Spark", "Orion"];
            let name = names.get(idx.max(0) as usize).copied().unwrap_or("Ember");
            s.set_status(&ui, format!("{} {name}", s.labels().engine));
        }
    });
    let about_rc = Rc::new(about);
    let about_for_show = about_rc.clone();
    ui.on_show_about(move || {
        let _ = about_for_show.show();
    });

    ui.run()?;
    Ok(())
}
