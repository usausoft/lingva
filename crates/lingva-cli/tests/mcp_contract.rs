use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use tempfile::TempDir;

struct Server {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl Server {
    fn start(workspace: &Path, config: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lingva"))
            .args(["mcp", "--workspace"])
            .arg(workspace)
            .args(config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (sender, lines) = mpsc::channel();
        let output = child.stdout.take().unwrap();
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if sender.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut server = Self {
            input: child.stdin.take(),
            child,
            lines,
            next_id: 1,
        };
        let response = server.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "lingva-contract-test", "version": "1.0"}
            }),
        );
        assert_eq!(response["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(response["result"]["serverInfo"]["name"], "lingva");
        server.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        server
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let line = self.lines.recv_timeout(Duration::from_secs(15)).unwrap();
        let response: Value = serde_json::from_str(&line).expect("stdout must be MCP JSON");
        assert_eq!(response["id"], id);
        response
    }

    fn check(&mut self, args: Value) -> Value {
        self.request(
            "tools/call",
            json!({"name": "check_localization", "arguments": args}),
        )
    }

    fn finish(mut self) {
        self.input.take();
        assert_eq!(
            self.lines.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write(root: &Path, file: &str, contents: &str) -> PathBuf {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, contents).unwrap();
    path
}

fn fixture() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "lingva.config.yaml",
        "projectId: checkout\nlocales: [en, es, fr]\ndefaultLocale: en\nfallbackLocale: es\ntranslationFiles: locales/{locale}.json\n",
    );
    write(
        root.path(),
        "locales/en.json",
        r#"{"checkout":{"continue":"Private English text","title":"Title"}}"#,
    );
    write(
        root.path(),
        "locales/es.json",
        r#"{"checkout":{"continue":"Private Spanish text"}}"#,
    );
    write(root.path(), "locales/fr.json", "{}");
    write(
        root.path(),
        "src/checkout.ts",
        "t('checkout.continue');\nt('checkout.pay');\nt(dynamicKey);\n",
    );
    root
}

fn tool_error(response: Value, reason: &str) {
    assert_eq!(response["result"]["isError"], true, "{response}");
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(reason), "{text}");
}

#[test]
fn discovers_local_tool_and_reports_source_locations_and_bundle_fallbacks() {
    let root = fixture();
    let mut server = Server::start(root.path(), &[]);
    let tools = server.request("tools/list", json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 1);
    let tool = &tools["result"]["tools"][0];
    assert_eq!(tool["name"], "check_localization");
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["annotations"]["openWorldHint"], false);

    let response = server.check(json!({
        "locale": "fr",
        "sourceFiles": ["src/checkout.ts"],
        "keys": ["checkout.title"]
    }));
    let report = &response["result"]["structuredContent"];
    assert_eq!(
        report["entries"],
        json!([
            {"key": "checkout.continue", "status": "fallback", "sourceLocale": "es",
             "locations": [{"file": "src/checkout.ts", "line": 1}]},
            {"key": "checkout.pay", "status": "missing", "locations": [{"file": "src/checkout.ts", "line": 2}]},
            {"key": "checkout.title", "status": "fallback", "sourceLocale": "en", "locations": []}
        ])
    );
    assert_eq!(
        report["dynamicCalls"],
        json!([{"file": "src/checkout.ts", "line": 3}])
    );
    assert!(
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["key"] == "checkout.title"
                && issue["code"] == "missing_locale_translation")
    );
    assert!(!response.to_string().contains("Private Spanish text"));
    assert!(!response.to_string().contains(root.path().to_str().unwrap()));

    write(
        root.path(),
        "locales/fr.json",
        r#"{"checkout":{"continue":"Continuer"}}"#,
    );
    let revised = server.check(json!({"locale": "fr", "keys": ["checkout.continue"]}));
    assert_eq!(
        revised["result"]["structuredContent"]["entries"][0]["status"],
        "resolved"
    );
    assert_eq!(
        revised["result"]["structuredContent"]["entries"][0]["sourceLocale"],
        "fr"
    );
    assert!(!root.path().join(".lingva").exists());
    server.finish();
}

#[test]
fn refuses_bad_arguments_executable_config_and_pending_recovery() {
    let root = fixture();
    let mut server = Server::start(root.path(), &[]);
    tool_error(server.check(json!({"locale": "ja"})), "Unknown locale");
    tool_error(
        server.check(json!({"locale": "fr", "sourceFiles": ["../other.ts"]})),
        "inside the workspace",
    );
    tool_error(
        server.check(json!({"locale": "fr", "sourceFiles": ["lingva.config.yaml"]})),
        "JS/TS source file",
    );
    let journal = write(root.path(), ".lingva/translation-transaction.json", "[]");
    tool_error(server.check(json!({"locale": "fr"})), "transaction");
    assert_eq!(fs::read_to_string(&journal).unwrap(), "[]");
    assert!(
        !root
            .path()
            .join(".lingva/translation-transaction.lock")
            .exists()
    );
    fs::remove_file(journal).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(write(
            root.path(),
            ".lingva/translation-transaction.lock",
            "",
        ))
        .unwrap();
    fs2::FileExt::lock_exclusive(&lock).unwrap();
    tool_error(
        server.check(json!({"locale": "fr"})),
        "transaction is active",
    );
    drop(lock);
    assert!(server.check(json!({"locale": "fr"}))["result"]["structuredContent"].is_object());

    write(
        root.path(),
        "lingva.config.ts",
        "throw new Error('must not execute');",
    );
    let mut executable = Server::start(root.path(), &["--config", "lingva.config.ts"]);
    tool_error(executable.check(json!({"locale": "fr"})), "YAML or JSON");
}

#[test]
fn reads_inline_resources_and_reports_truncation() {
    let root = tempfile::tempdir().unwrap();
    let keys = (0..120)
        .map(|index| (format!("key{index:03}"), json!("source")))
        .collect::<serde_json::Map<_, _>>();
    write(
        root.path(),
        "project.json",
        &json!({
            "projectId": "inline", "defaultLocale": "en",
            "resources": {"en": keys, "fr": {}}
        })
        .to_string(),
    );
    let mut server = Server::start(root.path(), &["--config", "project.json"]);
    let result = server.check(json!({"locale": "fr"}));
    let report = &result["result"]["structuredContent"];
    assert_eq!(report["keyCount"], 120);
    assert_eq!(report["entries"].as_array().unwrap().len(), 100);
    assert_eq!(report["entries"][0]["sourceLocale"], "en");
    assert_eq!(report["truncated"], true);
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_sources_and_externally_configured_translation_files() {
    let root = fixture();
    let external = tempfile::tempdir().unwrap();
    let source = write(external.path(), "source.ts", "t('private.external');");
    std::os::unix::fs::symlink(source, root.path().join("src/link.ts")).unwrap();
    let mut server = Server::start(root.path(), &[]);
    tool_error(
        server.check(json!({"locale": "fr", "sourceFiles": ["src/link.ts"]})),
        "symlink",
    );
    write(
        root.path(),
        "lingva.config.yaml",
        &format!(
            "projectId: outside\nlocales: [en, fr]\ntranslationFiles: '{}/{{locale}}.json'\n",
            external.path().display()
        ),
    );
    tool_error(
        server.check(json!({"locale": "fr"})),
        "inside the workspace",
    );
}
