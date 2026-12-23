//! Feedback port: a local TCP command socket (AGENTS.md §Feedback port).
//!
//! Plain line protocol, same commands as the stdin console:
//! connect, type a command per line, read the reply, get the
//! `SimpleChess> ` prompt. Example:
//!
//! ```text
//! $ nc 192.168.1.10 8765
//! SimpleChess feedback port. Type 'help'.
//! SimpleChess> fen
//! rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
//! SimpleChess> state
//! { ...snapshot JSON... }
//! SimpleChess>
//! ```
//!
//! The listener binds a LAN/localhost address only (see
//! `App::resolve_port_spec` for defaults); it never dials out.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

pub enum ConsoleMsg {
    /// Fire-and-forget line (stdin console): reply goes to stdout.
    Line(String),
    /// Line with a reply channel (TCP client): reply goes to the client.
    Request { line: String, reply: Sender<String> },
}

pub const PROMPT: &str = "SimpleChess> ";
pub const BANNER: &str = "SimpleChess feedback port. Type 'help'.\n";

/// UI repaint wakeup, toolkit-neutral: the GUI passes its own
/// "request repaint" closure; this module never names a concrete GUI
/// context type.
pub type RepaintFn = std::sync::Arc<dyn Fn() + Send + Sync>;

/// Spawn the accept loop on an already-bound listener (bind failures
/// are reported synchronously by the caller, e.g. port taken by a
/// second instance — the GUI can then warn instead of failing silent).
pub fn spawn_with_listener(
    listener: TcpListener,
    tx: Sender<ConsoleMsg>,
    repaint: Option<RepaintFn>,
) {
    std::thread::spawn(move || accept_loop(listener, &tx, repaint.as_ref()));
}

pub fn bind_server(bind: &str) -> std::io::Result<(TcpListener, SocketAddr)> {
    let listener = TcpListener::bind(bind)?;
    let addr = listener.local_addr()?;
    Ok((listener, addr))
}

/// Maximum simultaneous feedback clients (extra connections are
/// dropped immediately instead of spawning unbounded threads).
pub const MAX_CLIENTS: usize = 8;

/// Bind address for the TCP feedback port: `--port` override wins,
/// then `SIMPLECHESS_BIND` (full addr), then `SIMPLECHESS_PORT`
/// (bare number binds localhost only; a full address is the explicit
/// LAN opt-in; `off` disables), else localhost `127.0.0.1:8765`.
pub fn resolve_port_spec(override_arg: Option<String>) -> Option<String> {
    resolve_port_spec_from(
        override_arg,
        std::env::var("SIMPLECHESS_BIND").ok(),
        std::env::var("SIMPLECHESS_PORT").ok(),
    )
}

fn resolve_port_spec_from(
    override_arg: Option<String>,
    bind: Option<String>,
    port: Option<String>,
) -> Option<String> {
    if let Some(v) = override_arg {
        return if v == "off" { None } else { Some(v) };
    }
    if let Some(v) = bind {
        return if v == "off" { None } else { Some(v) };
    }
    if let Some(v) = port {
        if v == "off" {
            return None;
        }
        return Some(if v.contains(':') {
            v
        } else {
            format!("127.0.0.1:{v}")
        });
    }
    Some("127.0.0.1:8765".to_string())
}

#[cfg(debug_assertions)]
pub const DEBUG_PORT_DEFAULT: &str = "127.0.0.1:8766";

/// Debug-build-only UI command port bind address:
/// `SIMPLECHESS_DEBUG_PORT` is `off`, a bare port number (binds
/// localhost only), or a full address (explicit LAN opt-in); unset or
/// empty uses the default localhost port.
#[cfg(debug_assertions)]
pub fn resolve_debug_port_spec() -> Option<String> {
    resolve_debug_port_spec_from(std::env::var("SIMPLECHESS_DEBUG_PORT").ok())
}

#[cfg(debug_assertions)]
fn resolve_debug_port_spec_from(env_value: Option<String>) -> Option<String> {
    match env_value {
        None => Some(DEBUG_PORT_DEFAULT.to_string()),
        Some(v) if v.is_empty() => Some(DEBUG_PORT_DEFAULT.to_string()),
        Some(v) if v == "off" => None,
        Some(v) if v.contains(':') => Some(v),
        Some(v) => Some(format!("127.0.0.1:{v}")),
    }
}

/// Stdin console thread: forwards lines to the UI command channel.
pub fn spawn_stdin_console(tx: Sender<ConsoleMsg>) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) => {
                    if tx.send(ConsoleMsg::Line(l)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
}

pub fn accept_loop(
    listener: TcpListener,
    tx: &Sender<ConsoleMsg>,
    repaint: Option<&RepaintFn>,
) {
    let active = std::sync::Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                if active.load(Ordering::Relaxed) >= MAX_CLIENTS {
                    drop(s);
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let tx = tx.clone();
                let repaint = repaint.cloned();
                let counter = active.clone();
                std::thread::spawn(move || {
                    handle_client(s, tx, repaint);
                    counter.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// Hard cap per command line: a LAN client cannot force unbounded
/// allocation by sending a never-ending line.
const MAX_LINE_BYTES: u64 = 8192;

fn handle_client_with<F>(
    mut stream: TcpStream,
    banner: &str,
    mut on_line: F,
) where
    F: FnMut(String) -> Option<String>,
{
    let _ = stream.set_nodelay(true);
    // Idle clients are dropped instead of holding a thread forever.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let read_half = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    if stream.write_all(banner.as_bytes()).is_err() {
        return;
    }
    if stream.write_all(PROMPT.as_bytes()).is_err() {
        return;
    }
    let _ = stream.flush();
    let mut reader = BufReader::new(read_half);
    loop {
        // Read at most MAX_LINE_BYTES per command; a longer line is
        // delivered truncated (and will usually be an unknown command).
        let mut limited = (&mut reader).take(MAX_LINE_BYTES);
        let mut raw_line = String::new();
        match limited.read_line(&mut raw_line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        if raw_line.len() >= MAX_LINE_BYTES as usize && !raw_line.ends_with('\n') {
            // Overlong line: discard the rest up to its newline and
            // drop the whole line. Executing the tail fragment as a
            // separate command would let one physical line smuggle
            // a second command inside the first.
            loop {
                let mut rest = (&mut reader).take(MAX_LINE_BYTES);
                let mut chunk = String::new();
                match rest.read_line(&mut chunk) {
                    Ok(0) => break,
                    Ok(_) if chunk.ends_with('\n') => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            continue;
        }
        let line = raw_line.trim_end_matches(['\n', '\r']).to_string();
        let Some(response) = on_line(line) else {
            break;
        };
        if stream.write_all(response.as_bytes()).is_err() {
            break;
        }
        if !response.ends_with('\n') && stream.write_all(b"\n").is_err() {
            break;
        }
        if stream.write_all(PROMPT.as_bytes()).is_err() {
            break;
        }
        let _ = stream.flush();
    }
}

fn handle_client(
    stream: TcpStream,
    tx: Sender<ConsoleMsg>,
    repaint: Option<RepaintFn>,
) {
    handle_client_with(stream, BANNER, move |line| {
        let (reply_tx, reply_rx) = std::sync::mpsc::channel::<String>();
        if tx
            .send(ConsoleMsg::Request { line, reply: reply_tx })
            .is_err()
        {
            return None;
        }
        if let Some(repaint) = &repaint {
            repaint();
        }
        Some(
            reply_rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_default(),
        )
    });
}

#[cfg(debug_assertions)]
pub const DEBUG_BANNER: &str = "SimpleChess debug port. Type 'help'.\n";

/// Spawn the debug-only UI command listener. Debug UI commands are
/// handled directly on this client thread so they keep working while
/// a native menu owns the UI thread's modal loop; other lines fall
/// back to the console channel like the feedback port.
#[cfg(debug_assertions)]
pub fn spawn_debug_with_listener(listener: TcpListener, tx: Sender<ConsoleMsg>) {
    let active = std::sync::Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => {
                    if active.load(Ordering::Relaxed) >= MAX_CLIENTS {
                        drop(s);
                        continue;
                    }
                    active.fetch_add(1, Ordering::Relaxed);
                    let tx = tx.clone();
                    let counter = active.clone();
                    std::thread::spawn(move || {
                        handle_debug_client(s, tx);
                        counter.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
    });
}

#[cfg(debug_assertions)]
fn handle_debug_client(stream: TcpStream, tx: Sender<ConsoleMsg>) {
    handle_client_with(stream, DEBUG_BANNER, move |line| {
        if let Some(response) = crate::debug_ui::try_handle_direct(&line) {
            return Some(response);
        }
        let (reply_tx, reply_rx) = std::sync::mpsc::channel::<String>();
        if tx
            .send(ConsoleMsg::Request { line, reply: reply_tx })
            .is_err()
        {
            return None;
        }
        Some(
            reply_rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_default(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn tcp_client_gets_reply_and_prompt() {
        let (tx, rx) = std::sync::mpsc::channel::<ConsoleMsg>();
        // Fake UI thread: echo every request back.
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                if let ConsoleMsg::Request { line, reply } = msg {
                    let _ = reply.send(format!("echo:{line}\n"));
                }
            }
        });
        let (listener, addr) = bind_server("127.0.0.1:0").expect("ephemeral bind");
        let tx2 = tx.clone();
        std::thread::spawn(move || accept_loop(listener, &tx2, None));

        let mut client = TcpStream::connect(addr).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client.write_all(b"ping\n").unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut received = String::new();
        client.read_to_string(&mut received).unwrap();
        assert!(received.contains(BANNER.trim()), "banner missing: {received:?}");
        assert!(received.contains("echo:ping"), "reply missing: {received:?}");
        assert!(received.contains(PROMPT), "prompt missing: {received:?}");
    }

    #[test]
    fn overlong_line_is_discarded_not_split() {
        let (tx, rx) = std::sync::mpsc::channel::<ConsoleMsg>();
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                if let ConsoleMsg::Request { line, reply } = msg {
                    let _ = reply.send(format!("echo:{line}\n"));
                }
            }
        });
        let (listener, addr) = bind_server("127.0.0.1:0").expect("ephemeral bind");
        let tx2 = tx.clone();
        std::thread::spawn(move || accept_loop(listener, &tx2, None));
        let mut client = TcpStream::connect(addr).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut payload = vec![b'a'; 9000];
        payload.extend_from_slice(b"\nquit\n");
        client.write_all(&payload).unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut received = String::new();
        client.read_to_string(&mut received).unwrap();
        assert_eq!(received.matches("echo:quit").count(), 1, "{received:?}");
        assert!(!received.contains("echo:aaaa"), "{received:?}");
    }

    #[test]
    fn port_spec_bare_number_binds_localhost_only() {
        assert_eq!(
            resolve_port_spec_from(None, None, Some("9999".into())),
            Some("127.0.0.1:9999".into())
        );
        assert_eq!(
            resolve_port_spec_from(None, None, Some("0.0.0.0:9999".into())),
            Some("0.0.0.0:9999".into())
        );
        assert_eq!(resolve_port_spec_from(None, None, Some("off".into())), None);
        assert_eq!(
            resolve_port_spec_from(Some("off".into()), Some("0.0.0.0:1".into()), None),
            None
        );
        assert_eq!(
            resolve_port_spec_from(
                None,
                Some("192.168.1.2:8765".into()),
                Some("9999".into())
            ),
            Some("192.168.1.2:8765".into())
        );
        assert_eq!(
            resolve_port_spec_from(None, None, None),
            Some("127.0.0.1:8765".to_string())
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_port_spec_default_off_bare_number_and_address() {
        assert_eq!(
            resolve_debug_port_spec_from(None),
            Some("127.0.0.1:8766".to_string())
        );
        assert_eq!(
            resolve_debug_port_spec_from(Some(String::new())),
            Some("127.0.0.1:8766".to_string())
        );
        assert_eq!(resolve_debug_port_spec_from(Some("off".into())), None);
        assert_eq!(
            resolve_debug_port_spec_from(Some("9999".into())),
            Some("127.0.0.1:9999".to_string())
        );
        assert_eq!(
            resolve_debug_port_spec_from(Some("0.0.0.0:8766".into())),
            Some("0.0.0.0:8766".to_string())
        );
    }
}
