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

/// UI repaint wakeup, toolkit-neutral (PLAN.md §12 Iced preparation):
/// the GUI passes its own "request repaint" closure; this module never
/// names a concrete GUI context type.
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

pub fn accept_loop(
    listener: TcpListener,
    tx: &Sender<ConsoleMsg>,
    repaint: Option<&RepaintFn>,
) {
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let tx = tx.clone();
                let repaint = repaint.cloned();
                std::thread::spawn(move || handle_client(s, tx, repaint));
            }
            Err(_) => continue,
        }
    }
}

/// Hard cap per command line: a LAN client cannot force unbounded
/// allocation by sending a never-ending line.
const MAX_LINE_BYTES: u64 = 8192;

fn handle_client(
    mut stream: TcpStream,
    tx: Sender<ConsoleMsg>,
    repaint: Option<RepaintFn>,
) {
    let _ = stream.set_nodelay(true);
    // Idle clients are dropped instead of holding a thread forever.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let read_half = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    if stream.write_all(BANNER.as_bytes()).is_err() {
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
        let line = raw_line.trim_end_matches(['\n', '\r']).to_string();
        let (reply_tx, reply_rx) = std::sync::mpsc::channel::<String>();
        if tx
            .send(ConsoleMsg::Request { line, reply: reply_tx })
            .is_err()
        {
            break;
        }
        if let Some(repaint) = &repaint {
            repaint();
        }
        let response = reply_rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_default();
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
}
