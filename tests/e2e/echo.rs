//! Browser tests of the complete application: the real server, the built client, and
//! Chromium, Firefox and WebKit driven through a thin Playwright adapter.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../red_team/corpus.rs"]
mod corpus;

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
};

use tempfile::TempDir;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

struct Server {
    process: Child,
    url: String,
    _log: BufReader<ChildStderr>,
    _directory: TempDir,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn server() -> Server {
    let client = Path::new(ROOT).join("app/dist");
    assert!(
        client.join("index.html").is_file(),
        "Build the client first: npm ci --prefix app && npm run build --prefix app"
    );
    let directory = tempfile::tempdir().unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_echo-server"))
        .env(
            "ECHO_DSN",
            format!("sqlite:{}", directory.path().join("echo.sqlite").display()),
        )
        .env("ECHO_STATIC_DIR", client)
        .env("ECHO_BIND_ADDR", "127.0.0.1:0")
        .env("ECHO_APP_ENV", "test")
        .env("ECHO_LOG_LEVEL", "info")
        .env(
            "ECHO_RATE_LIMIT_SECRET",
            "e2e-rate-limit-secret-at-least-32-bytes",
        )
        .env("ECHO_CREATE_LIMIT", "1000")
        .env("ECHO_REVEAL_LIMIT", "1000")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The first log line is written once the socket is bound and names its port. The
    // few lines that a test adds later fit in the pipe.
    let mut log = BufReader::new(process.stderr.take().unwrap());
    let mut line = String::new();
    log.read_line(&mut line).unwrap();
    let started: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(started["event"], "server_started", "{line}");
    Server {
        process,
        url: format!("http://{}", started["address"].as_str().unwrap()),
        _log: log,
        _directory: directory,
    }
}

struct Browser {
    driver: Child,
    output: BufReader<ChildStdout>,
    app: Server,
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.driver.stdin.take();
        let _ = self.driver.wait();
    }
}
impl Browser {
    fn new(name: &str) -> Self {
        let app = server();
        let mut driver = Command::new("node")
            .arg(Path::new(ROOT).join("tests/e2e/driver.mjs"))
            .arg(name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Install Node.js to run the browser tests");
        let output = BufReader::new(driver.stdout.take().unwrap());
        Self {
            driver,
            output,
            app,
        }
    }
    // Requests use fixed, single-line test data. Replies are JSON scalars.
    fn run(&mut self, request: &str) -> String {
        writeln!(self.driver.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "Playwright stopped at {}. Install it with: npm ci --prefix tests/e2e && \
             npx --prefix tests/e2e playwright install",
            request.split('\t').next().unwrap()
        );
        line.trim_end().to_owned()
    }
    fn open(&mut self, path: &str) {
        self.run("page");
        self.run(&format!("goto\t{}{path}", self.app.url));
    }
    fn create(&mut self, msg: &str, burn: bool) -> String {
        self.open("");
        self.run(&format!("fill\tlabel|Message\t{msg}"));
        let action = if burn { "check" } else { "uncheck" };
        self.run(&format!("{action}\tcheckbox|Burn after first reveal"));
        self.run("click\tbutton|Create encrypted link");
        self.run("waitFor\theading|Your echo is ready");
        let link = self.run("inputValue\ttextbox|Encrypted echo link");
        let url: String = serde_json::from_str(&link).unwrap();
        let (origin, fragment) = url.split_once('#').unwrap();
        assert!(origin == self.app.url || origin == format!("{}/", self.app.url));
        assert!(fragment.starts_with("/open/"));
        fragment.to_owned()
    }
    fn reveal(&mut self, fragment: &str) {
        self.open("");
        self.run(&format!("hash\t{fragment}"));
        self.run("click\tbutton|Reveal echo");
    }
    fn message(&mut self, msg: &str) {
        self.run("waitFor\theading|The echo says");
        let shown: String = serde_json::from_str(&self.run("textContent\tpre.message")).unwrap();
        assert_eq!(shown, msg);
    }
    /// No request left the origin or carried the secret part of the link.
    fn assert_secret_stayed_local(&mut self, fragment: &str) {
        let (_, key) = fragment.split_once('.').unwrap();
        let leaks = format!(
            "evaluate\tperformance.getEntriesByType('resource').filter(entry => \
             !entry.name.startsWith(location.origin + '/') || entry.name.includes('{key}')).length"
        );
        assert_eq!(self.run(&leaks), "0");
    }
}
fn one_time(name: &str) {
    let mut b = Browser::new(name);
    let msg = format!("ECHO cross-browser secret — {name} 👋");
    let fragment = b.create(&msg, true);
    b.run("waitFor\ttext|256-bit local secret");
    b.run("waitFor\ttext|One-time reveal");
    b.run("click\ttext|Show QR code");
    b.run("waitFor\tcanvas.qr");
    for axis in ["width", "height"] {
        assert_eq!(
            b.run(&format!(
                "evaluate\tdocument.querySelector('canvas.qr').{axis} > 100"
            )),
            "true"
        );
    }
    b.reveal(&fragment);
    b.message(&msg);
    b.run("waitFor\ttext|Retrieved and burned");
    b.assert_secret_stayed_local(&fragment);
    assert_eq!(b.run("evaluate\tlocation.hash"), "\"\"");
    b.reveal(&fragment);
    b.run("waitFor\ttext|does not exist, has expired, or has already been opened");
}
#[test]
fn chromium() {
    one_time("chromium")
}
#[test]
fn firefox() {
    one_time("firefox")
}
#[test]
fn webkit() {
    one_time("webkit")
}

#[test]
fn reusable() {
    let mut b = Browser::new("chromium");
    let msg = "Reusable prototype echo";
    let link = b.create(msg, false);
    for _ in 0..2 {
        b.reveal(&link);
        b.message(msg);
    }
}
#[test]
fn accessibility() {
    let mut b = Browser::new("chromium");
    b.open("");
    b.run("waitFor\theading|Send an echo");
    assert_eq!(b.run("evaluate\tdocument.activeElement?.id"), "\"app\"");
    for locator in [
        "label|Message",
        "label|Expires after",
        "button|Create encrypted link",
    ] {
        assert_eq!(b.run(&format!("count\t{locator}")), "1");
    }
    let unnamed = "[...document.querySelectorAll('button')].filter(el => !(el.innerText || el.getAttribute('aria-label'))).length";
    assert_eq!(b.run(&format!("evaluate\t{unnamed}")), "0");
    b.run("key\tTab");
    assert_eq!(
        b.run("evaluate\tdocument.activeElement !== document.body"),
        "true"
    );
}
#[test]
fn malformed() {
    let mut b = Browser::new("chromium");
    b.open("/#/open/not-valid");
    b.run("waitFor\theading|This echo link is malformed");
    assert_eq!(b.run("count\tpre.message"), "0");
}
#[test]
fn hostile_messages_stay_text() {
    let mut b = Browser::new("chromium");
    for payload in corpus::XSS {
        let fragment = b.create(payload, true);
        b.reveal(&fragment);
        b.message(payload);
        assert_eq!(
            b.run("evaluate\tdocument.querySelectorAll('pre.message *').length"),
            "0"
        );
        assert_eq!(
            b.run("evaluate\ttypeof globalThis.__echoXss"),
            "\"undefined\""
        );
    }
}
#[test]
fn keyboard_only_creation() {
    let mut b = Browser::new("chromium");
    b.open("");
    b.run("fill\tlabel|Message\tTyped without a mouse");
    b.run("press\tbutton|Create encrypted link\tEnter");
    b.run("waitFor\theading|Your echo is ready");
}
