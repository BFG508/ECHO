//! Behaviour of the compiled executable and its connection handling.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::Barrier,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::support::{CIPHERTEXT, TestApp, create_body, id, proof};

fn command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_echo-server"));
    command
        .env_clear()
        .envs(std::env::vars().filter(|(name, _)| !name.starts_with("ECHO_")))
        .env("ECHO_BIND_ADDR", "127.0.0.1:0")
        .env(
            "ECHO_DSN",
            format!("sqlite:{}", directory.join("echo.sqlite").display()),
        )
        .env(
            "ECHO_RATE_LIMIT_SECRET",
            "process-test-secret-at-least-32-bytes",
        )
        .env("ECHO_CREATE_LIMIT", "1000")
        .env("ECHO_REVEAL_LIMIT", "1000");
    command
}

struct Server {
    child: Child,
    address: SocketAddr,
    log: Option<JoinHandle<String>>,
}

impl Server {
    /// Starts the server and learns its port from the startup log line.
    fn start(mut command: Command) -> Self {
        let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let mut lines = String::new();
        let address = loop {
            let start = lines.len();
            assert!(
                stderr.read_line(&mut lines).unwrap() > 0,
                "server exited: {lines}"
            );
            let event: Value = serde_json::from_str(&lines[start..]).unwrap();
            if event["event"] == "server_started" {
                break event["address"].as_str().unwrap().parse().unwrap();
            }
        };
        // Keeps the pipe empty, so that the server never blocks on it.
        let log = thread::spawn(move || {
            stderr.read_to_string(&mut lines).unwrap();
            lines
        });
        Self {
            child,
            address,
            log: Some(log),
        }
    }

    /// Stops the server and returns everything it logged.
    fn into_log(mut self) -> String {
        self.child.kill().unwrap();
        self.log.take().unwrap().join().unwrap()
    }

    fn post(&self, path: &str, body: &Value) -> (u16, String) {
        let body = body.to_string();
        exchange(
            self.address,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                self.address,
                body.len()
            ),
        )
    }

    fn reveal(&self, letter: char) -> (u16, String) {
        let path = format!("/api/echoes/{}/reveal", id(letter));
        self.post(&path, &json!({ "accessToken": proof(7).0 }))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn connect(address: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    stream
}

fn exchange(address: SocketAddr, request: &str) -> (u16, String) {
    let mut stream = connect(address);
    stream.write_all(request.as_bytes()).unwrap();
    response(stream)
}

fn response(mut stream: TcpStream) -> (u16, String) {
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply.get(9..12).and_then(|code| code.parse().ok());
    (
        status.unwrap_or_else(|| panic!("no status in {reply:?}")),
        reply,
    )
}

fn health(address: SocketAddr) -> String {
    format!("GET /api/health HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n")
}

fn run(command: &mut Command) -> Output {
    command.output().unwrap()
}

/// Two server processes share one database file. Only SQLite can arbitrate here.
#[test]
fn race_across_processes_has_one_winner() {
    let directory = tempfile::tempdir().unwrap();
    let servers = thread::scope(|scope| {
        let start = || Server::start(command(directory.path()));
        let (first, second) = (scope.spawn(start), scope.spawn(start));
        [first.join().unwrap(), second.join().unwrap()]
    });
    for letter in 'a'..='e' {
        assert_eq!(
            servers[0].post("/api/echoes", &create_body(letter, true)).0,
            201
        );
        let barrier = Barrier::new(60);
        let statuses: Vec<u16> = thread::scope(|scope| {
            let clients: Vec<_> = (0..60)
                .map(|index| {
                    let (server, barrier) = (&servers[index % 2], &barrier);
                    scope.spawn(move || {
                        barrier.wait();
                        server.reveal(letter).0
                    })
                })
                .collect();
            clients
                .into_iter()
                .map(|client| client.join().unwrap())
                .collect()
        });
        let count = |status| statuses.iter().filter(|found| **found == status).count();
        assert_eq!((count(200), count(404)), (1, 59), "{statuses:?}");
    }
}

#[test]
fn logs_contain_no_sensitive_values() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(command(directory.path()));
    server.post("/api/echoes", &create_body('L', true));
    server.reveal('L');
    server.reveal('L');
    let log = server.into_log();
    for event in ["echo_created", "echo_revealed", "request_rejected"] {
        assert!(log.contains(event), "missing {event} in {log}");
    }
    let (token, hash) = proof(7);
    let iv = "V".repeat(16);
    let (_, requests) = log.split_once("server_started").unwrap();
    for secret in [
        &id('L'),
        CIPHERTEXT,
        &iv,
        &token,
        &hash,
        "127.0.0.1",
        "/api/",
    ] {
        let requests = requests.split_once('\n').unwrap().1;
        assert!(!requests.contains(secret), "log leaks {secret}: {requests}");
    }
}

#[test]
fn logging_can_be_disabled() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(command(directory.path())
        .env("ECHO_LOG_LEVEL", "off")
        .env("ECHO_BIND_ADDR", "203.0.113.1:1"));
    // Startup failures are reported regardless of the level, but nothing else is.
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with("Server failed: cannot listen on 203.0.113.1:1"),
        "{stderr}"
    );
}

#[test]
fn cleanup_command_reports_and_removes() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(command(directory.path()).arg("cleanup"));
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "ECHO cleanup complete: 0 expired echo(es), 0 stale rate-limit bucket(s) removed.\n"
    );
}

#[test]
fn command_line_errors_have_exit_codes() {
    let directory = tempfile::tempdir().unwrap();
    let unknown = run(command(directory.path()).arg("frobnicate"));
    assert_eq!(unknown.status.code(), Some(2));

    let misconfigured = run(command(directory.path())
        .arg("cleanup")
        .env("ECHO_DSN", "mysql:host=db"));
    assert_eq!(misconfigured.status.code(), Some(1));
    let stderr = String::from_utf8(misconfigured.stderr).unwrap();
    assert!(stderr.starts_with("Cleanup failed: ECHO_DSN"), "{stderr}");
}

#[test]
fn healthcheck_command_follows_the_server() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(command(directory.path()));
    let probe = |address: &str| {
        run(command(directory.path())
            .arg("healthcheck")
            .env("ECHO_BIND_ADDR", address))
        .status
        .success()
    };
    assert!(probe(&server.address.to_string()));
    assert!(
        probe(&format!("0.0.0.0:{}", server.address.port())),
        "wildcard address"
    );
    drop(server);
    assert!(!probe("127.0.0.1:1"));
}

#[test]
fn half_closed_clients_get_their_response() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(command(directory.path()));
    let mut stream = connect(server.address);
    let body = create_body('H', true).to_string();
    write!(
        stream,
        "POST /api/echoes HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    assert_eq!(response(stream).0, 201);
}

/// Slow clients are disconnected, and until then the connection limit holds.
#[test]
fn slow_heads_time_out_and_connections_are_bounded() {
    let directory = tempfile::tempdir().unwrap();
    let mut limited = command(directory.path());
    limited.env("ECHO_MAX_CONNECTIONS", "1");
    let server = Server::start(limited);

    let started = Instant::now();
    let mut slow = connect(server.address);
    slow.write_all(b"GET /api/health HTTP/1.1\r\nHost:")
        .unwrap();
    thread::sleep(Duration::from_millis(300));
    // The only slot is taken, so this waits until the slow client is dropped.
    assert_eq!(exchange(server.address, &health(server.address)).0, 200);
    let waited = started.elapsed();
    assert!(
        waited > Duration::from_secs(8),
        "limit not enforced: {waited:?}"
    );
    assert!(
        waited < Duration::from_secs(15),
        "slow client kept its slot: {waited:?}"
    );
}

#[test]
fn malformed_http_does_not_disturb_the_server() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(command(directory.path()));
    for garbage in [
        "\r\n\r\n\r\n",
        "GET\r\n\r\n",
        "\u{16}\u{3}\u{1}\u{2}",
        "GET / HTTP/9.9\r\n\r\n",
    ] {
        let mut stream = connect(server.address);
        stream.write_all(garbage.as_bytes()).unwrap();
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.read_to_end(&mut vec![]);
    }
    assert_eq!(exchange(server.address, &health(server.address)).0, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_finishes_active_requests() {
    let app = TestApp::new(&[]).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(echo_server::server::serve(
        listener,
        app.router.clone(),
        8,
        async {
            let _ = stopped.await;
        },
    ));

    let client = tokio::task::spawn_blocking(move || {
        let body = create_body('Z', true).to_string();
        let mut stream = connect(address);
        write!(
            stream,
            "POST /api/echoes HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        thread::sleep(Duration::from_millis(200));
        stop.send(()).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_err());
        stream.write_all(body.as_bytes()).unwrap();
        response(stream).0
    });
    assert_eq!(client.await.unwrap(), 201);
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server did not stop")
        .unwrap()
        .unwrap();
}

#[cfg(unix)]
#[test]
fn sigterm_stops_the_server_cleanly() {
    let directory = tempfile::tempdir().unwrap();
    let mut server = Server::start(command(directory.path()));
    let pid = server.child.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    assert!(server.child.wait().unwrap().success());
}
