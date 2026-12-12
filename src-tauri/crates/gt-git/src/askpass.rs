//! Askpass bridge (plan 4.1): lets git ask the user for a password or passphrase without a TTY.
//!
//! Git runs `GIT_ASKPASS <prompt>`. That helper connects to a loopback listener owned by the app,
//! sends a per-session token and the prompt, and prints the answer on stdout. Answers travel over
//! the socket only: never argv, never the environment, never the command log.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// Env vars set on git child processes so the helper can find the app.
pub const ENV_ADDR: &str = "LAZIER_GIT_ASKPASS_ADDR";
pub const ENV_TOKEN: &str = "LAZIER_GIT_ASKPASS_TOKEN";

const MAX_LINE: u64 = 8 * 1024;
const OK: &str = "OK";
const NO: &str = "NO";

/// Listener side. Dropping it does not stop the accept thread; it lives for the whole process.
pub struct Server {
    pub addr: String,
    pub token: String,
}

impl Server {
    /// Start listening on an ephemeral loopback port. `handler` receives the prompt and returns the
    /// answer, or `None` when the user cancelled. It runs on a per-connection thread and may block.
    pub fn start(handler: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> std::io::Result<Server> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let addr = listener.local_addr()?.to_string();
        let token = random_token()?;
        let handler = Arc::new(handler);
        let expected = token.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (handler, expected) = (handler.clone(), expected.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &expected, &*handler);
                });
            }
        });
        Ok(Server { addr, token })
    }
}

fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Constant-time comparison: the token is a credential for the prompt channel.
fn token_matches(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn serve(stream: TcpStream, expected: &str, handler: &dyn Fn(&str) -> Option<String>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new((&stream).take(MAX_LINE));
    let (mut token, mut prompt) = (String::new(), String::new());
    reader.read_line(&mut token)?;
    reader.read_line(&mut prompt)?;
    let mut out = &stream;
    if !token_matches(token.trim_end(), expected) {
        return writeln!(out, "{NO}");
    }
    match handler(prompt.trim_end()) {
        Some(answer) => {
            let answer = answer.replace(['\r', '\n'], "");
            writeln!(out, "{OK}\n{answer}")
        }
        None => writeln!(out, "{NO}"),
    }
}

/// Helper side: what `GIT_ASKPASS` executes. Returns the process exit code.
pub fn run_helper(args: &[String]) -> i32 {
    let (Ok(addr), Ok(token)) = (std::env::var(ENV_ADDR), std::env::var(ENV_TOKEN)) else {
        return 2;
    };
    let prompt = args.join(" ").replace(['\r', '\n'], " ");
    let Ok(sock) = addr.parse::<SocketAddr>() else { return 2 };
    let Ok(mut stream) = TcpStream::connect_timeout(&sock, Duration::from_secs(5)) else {
        return 1;
    };
    if writeln!(stream, "{token}\n{prompt}").is_err() {
        return 1;
    }
    // No read timeout: the user may take a while. EOF (app closed) ends the wait.
    let mut reply = String::new();
    if BufReader::new(stream).read_to_string(&mut reply).is_err() {
        return 1;
    }
    match reply.strip_prefix(&format!("{OK}\n")) {
        Some(answer) => {
            let _ = writeln!(std::io::stdout(), "{}", answer.trim_end_matches('\n'));
            0
        }
        None => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_comparison() {
        assert!(token_matches("abc", "abc"));
        assert!(!token_matches("abc", "abd"));
        assert!(!token_matches("abc", "ab"));
    }

    #[test]
    fn tokens_are_random_and_hex() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    }
}
