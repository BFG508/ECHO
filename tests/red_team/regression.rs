//! Source-level security regressions: injection, script execution and unsafe code.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{fs, path::Path};

use regex_lite::Regex;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn sources(directory: &str, extension: &str) -> Vec<(String, String)> {
    fn walk(path: &Path, extension: &str, files: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(&path, extension, files);
            } else if path.extension().is_some_and(|found| found == extension) {
                files.push((
                    path.to_string_lossy().replace('\\', "/"),
                    fs::read_to_string(path).unwrap(),
                ));
            }
        }
    }
    let mut files = vec![];
    walk(&Path::new(ROOT).join(directory), extension, &mut files);
    assert!(!files.is_empty(), "no {extension} files in {directory}");
    files.sort();
    files
}

fn read(path: &str) -> String {
    fs::read_to_string(Path::new(ROOT).join(path)).unwrap()
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

/// Source text without line comments, so that prose cannot trip the checks.
fn code(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every statement is a string literal; values travel only through `bind`.
#[test]
fn sql_is_static() {
    let call = re(
        r"\b(?:query|query_as|query_scalar|query_with|query_as_with|raw_sql)\s*(?:::<[^>]*>)?\s*\(\s*(.)",
    );
    let escape_hatch = re(r"AssertSqlSafe|QueryBuilder|raw_sql|query_with|sqlx::__");
    let formatted =
        re(r#"(?s)format!\s*\(\s*"[^"]*\b(?:SELECT|INSERT|UPDATE|DELETE|PRAGMA|DROP|CREATE)\b"#);
    let mut statements = 0;
    for (file, source) in sources("rust/src", "rs") {
        let source = code(&source);
        for found in call.captures_iter(&source) {
            assert_eq!(&found[1], "\"", "{file}: dynamic SQL: {}", &found[0]);
            statements += 1;
        }
        assert!(!escape_hatch.is_match(&source), "{file}: unchecked SQL");
        assert!(!formatted.is_match(&source), "{file}: formatted SQL");
    }
    assert!(statements >= 10, "only {statements} statements recognised");
}

#[test]
fn unsafe_code_is_forbidden_everywhere() {
    let attribute = "#![forbid(unsafe_code)]";
    for root in [
        "rust/build.rs",
        "rust/src/lib.rs",
        "rust/src/main.rs",
        "tests/unit/main.rs",
        "tests/integration/main.rs",
        "tests/e2e/echo.rs",
        "tests/red_team/regression.rs",
    ] {
        assert!(read(root).contains(attribute), "{root} lacks {attribute}");
    }
    let manifest = read("rust/Cargo.toml");
    assert!(
        re(r#"(?s)\[workspace\.lints\.rust\][^\[]*unsafe_code = "forbid""#).is_match(&manifest)
    );
    assert!(re(r"(?s)\[lints\]\s*workspace = true").is_match(&manifest));

    let keyword =
        re(r"\bunsafe\b\s*(?:\{|fn\b|impl\b|trait\b|extern\b|\()|\basm!|allow\(\s*unsafe_code");
    for directory in ["rust/src", "tests/unit", "tests/integration", "tests/e2e"] {
        for (file, source) in sources(directory, "rs") {
            if !file.contains("node_modules") {
                assert!(!keyword.is_match(&source), "{file} uses unsafe code");
            }
        }
    }
}

#[test]
fn messages_are_rendered_as_text() {
    let dom = read("app/src/ui/dom.ts");
    assert!(re(r"\.textContent\s*=\s*text\b").is_match(&dom));
    assert!(!re(r"\.(?:innerHTML|outerHTML|srcdoc)\s*=\s*text\b").is_match(&dom));
    let views = read("app/src/ui/views.ts");
    assert!(re(r"messageBox\.textContent\s*=\s*message\b").is_match(&views));
}

#[test]
fn no_executable_sinks() {
    let calls =
        re(r"(?:\.insertAdjacentHTML|\bdocument\.write(?:ln)?|\beval|\bnew\s+Function)\s*\(");
    let assign = re(r"\.(innerHTML|outerHTML|srcdoc)\s*=\s*(.*)$");
    for (file, source) in sources("app/src", "ts") {
        let mut block = false;
        for (index, line) in source.lines().map(str::trim).enumerate() {
            if block || line.starts_with("/*") {
                block = !line.contains("*/");
                continue;
            }
            if line.starts_with("//") || line.starts_with('*') {
                continue;
            }
            assert!(!calls.is_match(line), "{file}:{}: {line}", index + 1);
            if let Some(found) = assign.captures(line) {
                assert!(
                    &found[1] == "innerHTML"
                        && matches!(found[2].trim_end_matches(';').trim(), "''" | "\"\"" | "``"),
                    "{file}:{}: {line}",
                    index + 1
                );
            }
        }
    }
}

/// The client loads nothing from other hosts and keeps no state in the browser.
#[test]
fn client_is_self_contained() {
    let html = read("app/public/index.html");
    let references = re(r#"(?:src|href)="([^"]*)""#);
    let mut count = 0;
    for found in references.captures_iter(&html) {
        assert!(
            found[1].starts_with('/') && !found[1].starts_with("//"),
            "{}",
            &found[1]
        );
        count += 1;
    }
    assert!(count >= 3);

    let forbidden =
        re(r"https?://|localStorage|sessionStorage|indexedDB|document\.cookie|sendBeacon");
    for (file, source) in sources("app/src", "ts") {
        assert!(!forbidden.is_match(&code(&source)), "{file}");
    }
}

#[test]
fn release_metadata_agrees() {
    let version = read("VERSION").trim().to_owned();
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    let package: serde_json::Value = serde_json::from_str(&read("app/package.json")).unwrap();
    assert_eq!(package["version"], version.as_str());
}
