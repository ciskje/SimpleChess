//! Debug-build-only UI driving helpers (AGENTS.md section "Feedback
//! port"): window screenshots plus native mouse/keyboard injection.
//! Windows captures the full native window rectangle via GDI and sends
//! real OS input; other platforms fall back to Slint's content-only
//! window snapshot for screenshots and report input as unsupported.
//! No child processes are spawned.

use std::path::{Path, PathBuf};

pub const DEBUG_HELP: &str = "debug commands: shot [path] | click <x> <y> [left|right] | move <x> <y> | key <combo> | help\nfeedback commands: ping | state | fen | board | moves | eval | engines | settings | log [N] | new [white|black|random] | undo | hint | mode <vs|match|tournament|analysis|two> | load <FEN> | matchengines <white> <black> | play | startmatch | starttournament | stopmatch | quit\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DebugCmd {
    Shot { path: Option<PathBuf> },
    Click { args: String },
    Move { args: String },
    Key { combo: String },
    Help,
}

/// Parse one debug-port line into a UI-drive command. Unknown lines and
/// empty lines return `None` so they fall back to the console dispatcher.
pub fn parse_command(line: &str) -> Option<DebugCmd> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (cmd, rest) = trimmed.split_once(char::is_whitespace).unwrap_or((trimmed, ""));
    let rest = rest.trim();
    match cmd {
        "shot" => Some(DebugCmd::Shot {
            path: if rest.is_empty() {
                None
            } else {
                Some(PathBuf::from(rest.trim_matches('"')))
            },
        }),
        "click" => Some(DebugCmd::Click { args: rest.to_string() }),
        "move" => Some(DebugCmd::Move { args: rest.to_string() }),
        "key" => Some(DebugCmd::Key { combo: rest.to_string() }),
        "help" => Some(DebugCmd::Help),
        _ => None,
    }
}

fn window_title() -> String {
    format!("SimpleChess v{}", crate::version::DISPLAY)
}

fn now_unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn default_shot_path() -> PathBuf {
    std::env::temp_dir().join(format!("simplechess-shot-{}.png", now_unix_ms()))
}

fn command_log_line(cmd: &DebugCmd) -> String {
    match cmd {
        DebugCmd::Shot { path: Some(path) } => format!("shot {}", path.display()),
        DebugCmd::Shot { path: None } => "shot".to_string(),
        DebugCmd::Click { args } if args.is_empty() => "click".to_string(),
        DebugCmd::Click { args } => format!("click {args}"),
        DebugCmd::Move { args } if args.is_empty() => "move".to_string(),
        DebugCmd::Move { args } => format!("move {args}"),
        DebugCmd::Key { combo } if combo.is_empty() => "key".to_string(),
        DebugCmd::Key { combo } => format!("key {combo}"),
        DebugCmd::Help => "help".to_string(),
    }
}

/// Execute a debug UI command on the UI thread (non-Windows screenshots
/// need `take_snapshot`) and format the protocol reply.
pub fn execute_with_window(cmd: &DebugCmd, window: &slint::Window) -> String {
    execute_command(cmd, Some(window))
}

/// Windows target: execute the debug UI commands directly on the debug
/// port client thread so they work even while a native menu holds the
/// UI thread in its modal loop. Non-debug lines return `None`.
#[cfg(target_os = "windows")]
pub fn try_handle_direct(line: &str) -> Option<String> {
    let cmd = parse_command(line)?;
    Some(execute_command(&cmd, None))
}

/// Non-Windows: forward every line to the UI thread so the screenshot
/// fallback can use the Slint window snapshot.
#[cfg(not(target_os = "windows"))]
pub fn try_handle_direct(_line: &str) -> Option<String> {
    None
}

fn execute_command(cmd: &DebugCmd, window: Option<&slint::Window>) -> String {
    crate::log::add(&format!("debug: {}", command_log_line(cmd)));
    let title = window_title();
    match cmd {
        DebugCmd::Shot { path } => {
            let path = path.clone().unwrap_or_else(default_shot_path);
            match screenshot_for_command(window, &title, &path) {
                Ok((width, height)) => {
                    let absolute = std::fs::canonicalize(&path).unwrap_or(path);
                    format!("saved {} ({}x{})\n", absolute.display(), width, height)
                }
                Err(e) => format!("error: {e}\n"),
            }
        }
        DebugCmd::Click { args } => match parse_click_args(args).and_then(
            |(x, y, right)| click(&title, x, y, right).map(|()| (x, y, right)),
        ) {
            Ok((x, y, right)) => format!(
                "clicked {} ({},{})\n",
                if right { "right" } else { "left" },
                x,
                y
            ),
            Err(e) => format!("error: {e}\n"),
        },
        DebugCmd::Move { args } => match parse_move_args(args)
            .and_then(|(x, y)| move_cursor(&title, x, y).map(|()| (x, y)))
        {
            Ok((x, y)) => format!("moved ({},{})\n", x, y),
            Err(e) => format!("error: {e}\n"),
        },
        DebugCmd::Key { combo } => match send_key(&title, combo) {
            Ok(()) => format!("sent {combo}\n"),
            Err(e) => format!("error: {e}\n"),
        },
        DebugCmd::Help => DEBUG_HELP.to_string(),
    }
}

#[cfg(target_os = "windows")]
fn screenshot_for_command(
    _window: Option<&slint::Window>,
    title: &str,
    path: &Path,
) -> Result<(u32, u32), String> {
    windows::screenshot(title, path)
}

#[cfg(not(target_os = "windows"))]
fn screenshot_for_command(
    window: Option<&slint::Window>,
    _title: &str,
    path: &Path,
) -> Result<(u32, u32), String> {
    let window = window
        .ok_or_else(|| "window snapshot requires the UI thread".to_string())?;
    screenshot(window, "", path)
}

pub fn parse_click_args(rest: &str) -> Result<(i32, i32, bool), String> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    match tokens.as_slice() {
        [x, y] => {
            let x = parse_coord(x, "x")?;
            let y = parse_coord(y, "y")?;
            Ok((x, y, false))
        }
        [x, y, button] => {
            let x = parse_coord(x, "x")?;
            let y = parse_coord(y, "y")?;
            let right = match *button {
                "left" => false,
                "right" => true,
                other => {
                    return Err(format!(
                        "invalid button '{other}' (use left or right)"
                    ))
                }
            };
            Ok((x, y, right))
        }
        _ => Err("usage: click <x> <y> [left|right]".to_string()),
    }
}

pub fn parse_move_args(rest: &str) -> Result<(i32, i32), String> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    match tokens.as_slice() {
        [x, y] => Ok((parse_coord(x, "x")?, parse_coord(y, "y")?)),
        _ => Err("usage: move <x> <y>".to_string()),
    }
}

fn parse_coord(text: &str, axis: &str) -> Result<i32, String> {
    text.parse::<i32>()
        .map_err(|_| format!("invalid {axis} coordinate '{text}'"))
}

const VK_SHIFT: u8 = 0x10;
const VK_CONTROL: u8 = 0x11;
const VK_MENU: u8 = 0x12;

#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyCombo {
    modifiers: Vec<u8>,
    key: u8,
    extended: bool,
}

fn parse_key_combo(combo: &str) -> Result<KeyCombo, String> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return Err("usage: key <combo> (e.g. ctrl+z, esc, f5)".to_string());
    }
    let parts: Vec<&str> = trimmed.split('+').collect();
    if parts.iter().any(|p| p.trim().is_empty()) {
        return Err(format!("invalid key combo '{combo}'"));
    }
    let mut modifiers = Vec::new();
    let mut key: Option<(u8, bool)> = None;
    for raw in parts {
        if key.is_some() {
            return Err(format!("invalid key combo '{combo}'"));
        }
        let token = raw.trim().to_ascii_lowercase();
        match token.as_str() {
            "ctrl" | "control" => modifiers.push(VK_CONTROL),
            "shift" => modifiers.push(VK_SHIFT),
            "alt" => modifiers.push(VK_MENU),
            _ => {
                let (vk, extended) = key_code(&token)
                    .ok_or_else(|| format!("unknown key token '{}'", raw.trim()))?;
                key = Some((vk, extended));
            }
        }
    }
    let (key, extended) = key.ok_or_else(|| format!("missing key in combo '{combo}'"))?;
    Ok(KeyCombo {
        modifiers,
        key,
        extended,
    })
}

fn key_code(token: &str) -> Option<(u8, bool)> {
    match token {
        "esc" | "escape" => Some((0x1B, false)),
        "enter" | "return" => Some((0x0D, false)),
        "tab" => Some((0x09, false)),
        "space" => Some((0x20, false)),
        "up" => Some((0x26, true)),
        "down" => Some((0x28, true)),
        "left" => Some((0x25, true)),
        "right" => Some((0x27, true)),
        "backspace" => Some((0x08, false)),
        "delete" => Some((0x2E, true)),
        "home" => Some((0x24, true)),
        "end" => Some((0x23, true)),
        "pageup" => Some((0x21, true)),
        "pagedown" => Some((0x22, true)),
        _ => {
            if token.len() == 1 {
                let b = token.as_bytes()[0];
                if b.is_ascii_lowercase() {
                    return Some((b.to_ascii_uppercase(), false));
                }
                if b.is_ascii_digit() {
                    return Some((b, false));
                }
                return None;
            }
            if let Some(rest) = token.strip_prefix('f') {
                if (1..=2).contains(&rest.len())
                    && rest.bytes().all(|b| b.is_ascii_digit())
                {
                    let n: u8 = rest.parse().ok()?;
                    if (1..=12).contains(&n) {
                        return Some((0x70 + n - 1, false));
                    }
                }
            }
            None
        }
    }
}

fn save_rgba_png(
    path: &Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("empty screenshot path".to_string());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!("create screenshot dir {}: {e}", parent.display())
            })?;
        }
    }
    image::save_buffer_with_format(
        path,
        rgba,
        width,
        height,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("save {}: {e}", path.display()))
}

#[cfg(target_os = "windows")]
mod windows {
    use super::{parse_key_combo, save_rgba_png};
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr;
    use std::time::Duration;

    type Hwnd = *mut c_void;
    type Hdc = *mut c_void;
    type Hbitmap = *mut c_void;
    type Hgdiobj = *mut c_void;
    type Bool = i32;
    type Dword = u32;
    type Lparam = isize;

    const SRCCOPY: Dword = 0x00CC_0020;
    const DIB_RGB_COLORS: u32 = 0;
    const MOUSEEVENTF_MOVE: Dword = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: Dword = 0x0002;
    const MOUSEEVENTF_LEFTUP: Dword = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: Dword = 0x0008;
    const MOUSEEVENTF_RIGHTUP: Dword = 0x0010;
    const KEYEVENTF_EXTENDEDKEY: Dword = 0x0001;
    const KEYEVENTF_KEYUP: Dword = 0x0002;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RgbQuad {
        blue: u8,
        green: u8,
        red: u8,
        reserved: u8,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [RgbQuad; 1],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        #[link_name = "EnumWindows"]
        fn enum_windows(
            enum_func: Option<
                unsafe extern "system" fn(Hwnd, Lparam) -> Bool,
            >,
            lparam: Lparam,
        ) -> Bool;
        #[link_name = "GetWindowThreadProcessId"]
        fn get_window_thread_process_id(
            hwnd: Hwnd,
            process_id: *mut Dword,
        ) -> Dword;
        #[link_name = "GetCurrentProcessId"]
        fn get_current_process_id() -> Dword;
        #[link_name = "GetWindowTextLengthW"]
        fn get_window_text_length_w(hwnd: Hwnd) -> i32;
        #[link_name = "GetWindowTextW"]
        fn get_window_text_w(
            hwnd: Hwnd,
            text: *mut u16,
            max_count: i32,
        ) -> i32;
        #[link_name = "GetWindowRect"]
        fn get_window_rect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        #[link_name = "GetDC"]
        fn get_dc(hwnd: Hwnd) -> Hdc;
        #[link_name = "ReleaseDC"]
        fn release_dc(hwnd: Hwnd, hdc: Hdc) -> i32;
        #[link_name = "SetForegroundWindow"]
        fn set_foreground_window(hwnd: Hwnd) -> Bool;
        #[link_name = "SetCursorPos"]
        fn set_cursor_pos(x: i32, y: i32) -> Bool;
        #[link_name = "mouse_event"]
        fn mouse_event(
            flags: Dword,
            dx: Dword,
            dy: Dword,
            data: Dword,
            extra: usize,
        );
        #[link_name = "keybd_event"]
        fn keybd_event(
            vk: u8,
            scan: u8,
            flags: Dword,
            extra: usize,
        );
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        #[link_name = "CreateCompatibleDC"]
        fn create_compatible_dc(hdc: Hdc) -> Hdc;
        #[link_name = "CreateCompatibleBitmap"]
        fn create_compatible_bitmap(
            hdc: Hdc,
            cx: i32,
            cy: i32,
        ) -> Hbitmap;
        #[link_name = "SelectObject"]
        fn select_object(hdc: Hdc, obj: Hgdiobj) -> Hgdiobj;
        #[link_name = "BitBlt"]
        fn bit_blt(
            dest: Hdc,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            src: Hdc,
            x_src: i32,
            y_src: i32,
            rop: Dword,
        ) -> Bool;
        #[link_name = "GetDIBits"]
        fn get_dibits(
            hdc: Hdc,
            hbitmap: Hbitmap,
            start: u32,
            lines: u32,
            bits: *mut c_void,
            info: *mut c_void,
            usage: u32,
        ) -> i32;
        #[link_name = "DeleteObject"]
        fn delete_object(obj: Hgdiobj) -> Bool;
        #[link_name = "DeleteDC"]
        fn delete_dc(hdc: Hdc) -> Bool;
    }

    struct FindCtx {
        pid: Dword,
        title: Vec<u16>,
        found: Hwnd,
    }

    unsafe extern "system" fn enum_proc(hwnd: Hwnd, lparam: Lparam) -> Bool {
        let ctx = unsafe { &mut *(lparam as *mut FindCtx) };
        let mut pid = 0u32;
        unsafe {
            get_window_thread_process_id(hwnd, &mut pid);
        }
        if pid != ctx.pid {
            return 1;
        }
        let len = unsafe { get_window_text_length_w(hwnd) };
        if len < 0 || len as usize != ctx.title.len().saturating_sub(1) {
            return 1;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = unsafe {
            get_window_text_w(hwnd, buf.as_mut_ptr(), buf.len() as i32)
        };
        if copied <= 0 || copied as usize != ctx.title.len() - 1 {
            return 1;
        }
        if buf[..copied as usize] == ctx.title[..copied as usize] {
            ctx.found = hwnd;
            return 0;
        }
        1
    }

    fn find_main_window(title: &str) -> Result<Hwnd, String> {
        let mut wide: Vec<u16> = title.encode_utf16().collect();
        wide.push(0);
        let pid = unsafe { get_current_process_id() };
        let mut ctx = FindCtx {
            pid,
            title: wide,
            found: ptr::null_mut(),
        };
        unsafe {
            enum_windows(
                Some(enum_proc),
                &mut ctx as *mut FindCtx as Lparam,
            );
        }
        if ctx.found.is_null() {
            Err(format!("main window not found (title '{title}')"))
        } else {
            Ok(ctx.found)
        }
    }

    fn window_rect(hwnd: Hwnd) -> Result<Rect, String> {
        let mut rect = Rect::default();
        if unsafe { get_window_rect(hwnd, &mut rect) } == 0 {
            return Err("GetWindowRect failed".to_string());
        }
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return Err("main window has an empty rectangle".to_string());
        }
        Ok(rect)
    }

    fn screen_point(
        rect: &Rect,
        x: i32,
        y: i32,
    ) -> Result<(i32, i32), String> {
        let sx = rect
            .left
            .checked_add(x)
            .ok_or_else(|| "x coordinate out of range".to_string())?;
        let sy = rect
            .top
            .checked_add(y)
            .ok_or_else(|| "y coordinate out of range".to_string())?;
        Ok((sx, sy))
    }

    fn capture_rect(left: i32, top: i32, width: i32, height: i32) -> Result<Vec<u8>, String> {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "window is too large to capture".to_string())?;
        unsafe {
            let screen_dc = get_dc(ptr::null_mut());
            if screen_dc.is_null() {
                return Err("GetDC failed".to_string());
            }
            let mem_dc = create_compatible_dc(screen_dc);
            if mem_dc.is_null() {
                release_dc(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let bitmap = create_compatible_bitmap(screen_dc, width, height);
            if bitmap.is_null() {
                delete_dc(mem_dc);
                release_dc(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleBitmap failed".to_string());
            }
            let old = select_object(mem_dc, bitmap);
            let bitblt_ok = bit_blt(
                mem_dc,
                0,
                0,
                width,
                height,
                screen_dc,
                left,
                top,
                SRCCOPY,
            );
            if !old.is_null() {
                select_object(mem_dc, old);
            }
            let result = if bitblt_ok == 0 {
                Err("BitBlt failed".to_string())
            } else {
                let mut info = BitmapInfo {
                    header: BitmapInfoHeader {
                        bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                        bi_width: width,
                        bi_height: -height,
                        bi_planes: 1,
                        bi_bit_count: 32,
                        bi_compression: 0,
                        bi_size_image: 0,
                        bi_x_pels_per_meter: 0,
                        bi_y_pels_per_meter: 0,
                        bi_clr_used: 0,
                        bi_clr_important: 0,
                    },
                    colors: [RgbQuad::default()],
                };
                let mut bgra = vec![0u8; len];
                let rows = get_dibits(
                    mem_dc,
                    bitmap,
                    0,
                    height as u32,
                    bgra.as_mut_ptr() as *mut c_void,
                    &mut info as *mut BitmapInfo as *mut c_void,
                    DIB_RGB_COLORS,
                );
                if rows == 0 {
                    Err("GetDIBits failed".to_string())
                } else {
                    let mut rgba = vec![0u8; len];
                    for (dst, src) in rgba
                        .chunks_exact_mut(4)
                        .zip(bgra.chunks_exact(4))
                    {
                        dst[0] = src[2];
                        dst[1] = src[1];
                        dst[2] = src[0];
                        dst[3] = 255;
                    }
                    Ok(rgba)
                }
            };
            delete_object(bitmap);
            delete_dc(mem_dc);
            release_dc(ptr::null_mut(), screen_dc);
            result
        }
    }

    pub fn screenshot(
        title: &str,
        path: &Path,
    ) -> Result<(u32, u32), String> {
        let hwnd = find_main_window(title)?;
        let rect = window_rect(hwnd)?;
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let rgba = capture_rect(rect.left, rect.top, width, height)?;
        save_rgba_png(path, &rgba, width as u32, height as u32)?;
        Ok((width as u32, height as u32))
    }

    pub fn click(
        title: &str,
        x: i32,
        y: i32,
        right: bool,
    ) -> Result<(), String> {
        let hwnd = find_main_window(title)?;
        let rect = window_rect(hwnd)?;
        let (sx, sy) = screen_point(&rect, x, y)?;
        let (down, up) = if right {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        } else {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        };
        unsafe {
            set_foreground_window(hwnd);
            std::thread::sleep(Duration::from_millis(80));
            if set_cursor_pos(sx, sy) == 0 {
                return Err("SetCursorPos failed".to_string());
            }
            std::thread::sleep(Duration::from_millis(30));
            mouse_event(down, 0, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(30));
            mouse_event(up, 0, 0, 0, 0);
        }
        Ok(())
    }

    pub fn move_cursor(title: &str, x: i32, y: i32) -> Result<(), String> {
        let hwnd = find_main_window(title)?;
        let rect = window_rect(hwnd)?;
        let (sx, sy) = screen_point(&rect, x, y)?;
        unsafe {
            if set_cursor_pos(sx, sy) == 0 {
                return Err("SetCursorPos failed".to_string());
            }
            mouse_event(MOUSEEVENTF_MOVE, 0, 0, 0, 0);
        }
        Ok(())
    }

    pub fn send_key(title: &str, combo: &str) -> Result<(), String> {
        let parsed = parse_key_combo(combo)?;
        let hwnd = find_main_window(title)?;
        unsafe {
            set_foreground_window(hwnd);
            std::thread::sleep(Duration::from_millis(80));
            for &modifier in &parsed.modifiers {
                keybd_event(modifier, 0, 0, 0);
            }
            let flags = if parsed.extended {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            };
            keybd_event(parsed.key, 0, flags, 0);
            std::thread::sleep(Duration::from_millis(20));
            keybd_event(parsed.key, 0, flags | KEYEVENTF_KEYUP, 0);
            for &modifier in parsed.modifiers.iter().rev() {
                keybd_event(modifier, 0, KEYEVENTF_KEYUP, 0);
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub use windows::{click, move_cursor, send_key};

#[cfg(not(target_os = "windows"))]
pub fn screenshot(
    window: &slint::Window,
    _title: &str,
    path: &Path,
) -> Result<(u32, u32), String> {
    let buffer = window
        .take_snapshot()
        .map_err(|e| format!("window snapshot failed: {e}"))?;
    let width = buffer.width();
    let height = buffer.height();
    save_rgba_png(path, buffer.as_bytes(), width, height)?;
    Ok((width, height))
}

#[cfg(not(target_os = "windows"))]
pub fn click(
    _title: &str,
    _x: i32,
    _y: i32,
    _right: bool,
) -> Result<(), String> {
    Err("click is only supported on Windows".to_string())
}

#[cfg(not(target_os = "windows"))]
pub fn move_cursor(_title: &str, _x: i32, _y: i32) -> Result<(), String> {
    Err("move is only supported on Windows".to_string())
}

#[cfg(not(target_os = "windows"))]
pub fn send_key(_title: &str, combo: &str) -> Result<(), String> {
    let parsed = parse_key_combo(combo)?;
    let _ = (parsed.modifiers.len(), parsed.key, parsed.extended);
    Err("key is only supported on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_click_and_move_args() {
        assert_eq!(parse_click_args("10 20"), Ok((10, 20, false)));
        assert_eq!(parse_click_args("10 20 left"), Ok((10, 20, false)));
        assert_eq!(parse_click_args("10 20 right"), Ok((10, 20, true)));
        assert!(parse_click_args("10").is_err());
        assert!(parse_click_args("10 x").is_err());
        assert!(parse_click_args("10 20 middle").is_err());
        assert!(parse_click_args("10 20 left extra").is_err());
        assert_eq!(parse_move_args("5 6"), Ok((5, 6)));
        assert!(parse_move_args("5").is_err());
        assert!(parse_move_args("5 y").is_err());
        assert!(parse_move_args("5 6 7").is_err());
    }

    #[test]
    fn parse_key_combos() {
        let combo = parse_key_combo("ctrl+z").unwrap();
        assert_eq!(combo.modifiers, vec![VK_CONTROL]);
        assert_eq!(combo.key, b'Z');
        assert!(!combo.extended);
        let combo = parse_key_combo("Control+Shift+F5").unwrap();
        assert_eq!(combo.modifiers, vec![VK_CONTROL, VK_SHIFT]);
        assert_eq!(combo.key, 0x74);
        let combo = parse_key_combo("alt+left").unwrap();
        assert_eq!(combo.modifiers, vec![VK_MENU]);
        assert_eq!(combo.key, 0x25);
        assert!(combo.extended);
        assert_eq!(parse_key_combo("esc").unwrap().key, 0x1B);
        assert_eq!(parse_key_combo("return").unwrap().key, 0x0D);
        assert_eq!(parse_key_combo("pagedown").unwrap().key, 0x22);
        assert_eq!(parse_key_combo("f12").unwrap().key, 0x7B);
        assert_eq!(parse_key_combo("0").unwrap().key, b'0');
        assert!(parse_key_combo("").is_err());
        assert!(parse_key_combo("ctrl").is_err());
        assert!(parse_key_combo("ctrl+bogus").is_err());
        assert!(parse_key_combo("a+b").is_err());
        assert!(parse_key_combo("ctrl++").is_err());
    }

    #[test]
    fn parse_debug_commands() {
        assert_eq!(parse_command(""), None);
        assert_eq!(parse_command("   "), None);
        assert_eq!(parse_command("state"), None);
        assert_eq!(parse_command("unknown arg"), None);
        assert_eq!(
            parse_command("shot"),
            Some(DebugCmd::Shot { path: None })
        );
        assert_eq!(
            parse_command("  shot C:/x/y.png  "),
            Some(DebugCmd::Shot {
                path: Some(PathBuf::from("C:/x/y.png"))
            })
        );
        assert_eq!(
            parse_command("shot \"C:/a b.png\""),
            Some(DebugCmd::Shot {
                path: Some(PathBuf::from("C:/a b.png"))
            })
        );
        assert_eq!(
            parse_command("click 10 20 right"),
            Some(DebugCmd::Click {
                args: "10 20 right".to_string()
            })
        );
        assert_eq!(
            parse_command("click"),
            Some(DebugCmd::Click {
                args: String::new()
            })
        );
        assert_eq!(
            parse_command("move 1 2"),
            Some(DebugCmd::Move {
                args: "1 2".to_string()
            })
        );
        assert_eq!(
            parse_command("key ctrl+z"),
            Some(DebugCmd::Key {
                combo: "ctrl+z".to_string()
            })
        );
        assert_eq!(parse_command("help"), Some(DebugCmd::Help));
        assert_eq!(parse_command(" help "), Some(DebugCmd::Help));
    }

    #[test]
    fn help_lists_debug_and_feedback_commands() {
        for needle in [
            "shot", "click", "move", "key", "help", "state", "startmatch", "quit",
        ] {
            assert!(DEBUG_HELP.contains(needle), "missing {needle}");
        }
    }
}
