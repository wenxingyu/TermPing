use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

const EXE: &str = env!("CARGO_BIN_EXE_termping");

struct Sandbox {
    root: tempfile::TempDir,
    env: PathBuf,
}
impl Sandbox {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let env = root.path().join("fixture.env");
        fs::write(
            &env,
            "SUMMARY_ENABLED=false\nTELEGRAM_BOT_TOKEN=\nTELEGRAM_CHAT_ID=\n",
        )
        .unwrap();
        Self { root, env }
    }
    fn path(&self) -> &Path {
        self.root.path()
    }
    fn configure(&self, cmd: &mut Command) {
        for key in [
            "CODEX_HOME",
            "OPENCODE_CONFIG_DIR",
            "ZCODE_CONFIG_DIR",
            "GROK_HOME",
            "HERDR_CONFIG_DIR",
            "DSH_HOME",
        ] {
            cmd.env_remove(key);
        }
        cmd.env("HERDR_BIN_PATH", self.path().join("no-herdr"));
        cmd.current_dir(self.path())
            .env("TERMPING_DATA_DIR", self.path())
            .env("TERMPING_ENV_PATH", &self.env)
            .env("USERPROFILE", self.path())
            .env("HOME", self.path())
            .env("CLAUDE_HOOK_NOTIFY_DELAY_MS", "0")
            .env_remove("WEBHOOK_URLS")
            .env_remove("CODEX_WEBHOOK_URLS")
            .env_remove("GEMINI_WEBHOOK_URLS")
            .env_remove("GROK_HOOK_EVENT")
            .env_remove("NOTIFICATION_ENABLED")
            .env_remove("SOUND_ENABLED")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(EXE);
        self.configure(&mut cmd);
        cmd
    }
    fn spawn(&self, args: &[&str], input: &[u8]) -> Child {
        let mut child = self.command().args(args).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child
    }
    fn run(&self, args: &[&str], input: &[u8]) -> Output {
        self.spawn(args, input).wait_with_output().unwrap()
    }
    fn set(&self, value: Value) {
        fs::write(
            self.path().join("settings.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    }
    fn quiet_channels(&self, url: Option<&str>) {
        self.set(json!({"version":2,"channels":{
            "desktop":{"enabled":false},"sound":{"enabled":false},"email":{"enabled":false},
            "telegram":{"enabled":false},"gotify":{"enabled":false},
            "webhook":{"enabled":url.is_some(),"urls":url.into_iter().collect::<Vec<_>>()}
        }}));
    }
}
fn json_output(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {:?}", String::from_utf8_lossy(&output.stdout)))
}
fn code(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn termping_cli_uses_its_own_name_and_profile() {
    let sandbox = Sandbox::new();
    let help = sandbox.run(&["--help"], b"");
    code(&help, 0);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        text.contains("TermPing") && text.contains("termping"),
        "{text}"
    );
    let mut cmd = Command::new(EXE);
    sandbox.configure(&mut cmd);
    let output = cmd
        .env_remove("TERMPING_DATA_DIR")
        .env(
            "AI_CLI_COMPLETE_NOTIFY_DATA_DIR",
            sandbox.path().join("old"),
        )
        .env("APPDATA", sandbox.path())
        .arg("paths")
        .output()
        .unwrap();
    code(&output, 0);
    assert_eq!(
        json_output(&output)["dataDir"],
        sandbox.path().join("termping").to_str().unwrap()
    );
}

#[cfg(windows)]
#[test]
fn windows_popup_renders_without_optional_text() {
    for card in [
        json!({
            "heading": "Test notification", "context": "Claude", "english": true,
            "result": "", "prompt": "", "duration": ""
        }),
        json!({
            "heading": "修复登录超时", "context": "通知卡片样式优化 · Claude 已完成", "english": false,
            "result": "已修复登录超时。", "prompt": "", "duration": "1m 0s"
        }),
    ] {
        let sandbox = Sandbox::new();
        let notice = json!({
            "protocol": 2, "card": card, "source": "claude", "dark": false, "target": null
        });
        let mut child = sandbox.spawn(
            &["--internal-desktop-popup"],
            &serde_json::to_vec(&notice).unwrap(),
        );
        let mut stdout = child.stdout.take().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut ready = [0];
            let _ = send.send(stdout.read_exact(&mut ready).map(|()| ready));
        });
        let ready = receive.recv_timeout(Duration::from_secs(10));
        let _ = child.kill();
        let status = child.wait().unwrap();
        reader.join().unwrap();
        assert_eq!(
            ready.expect("popup startup timed out").unwrap_or([0]),
            *b"1",
            "popup exited with {status}"
        );
    }
}

struct Server {
    listener: TcpListener,
}
impl Server {
    fn bind() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self { listener }
    }
    fn url(&self) -> String {
        format!("http://{}", self.listener.local_addr().unwrap())
    }
    fn accept(&self, wait: Duration) -> Option<TcpStream> {
        let deadline = Instant::now() + wait;
        loop {
            match self.listener.accept() {
                Ok((socket, _)) => {
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(8)))
                        .unwrap();
                    return Some(socket);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("accept: {error}"),
            }
        }
    }
    fn post(&self) -> (TcpStream, String, Value) {
        let mut connection = self
            .accept(Duration::from_secs(12))
            .expect("CLI reached local sink");
        let mut reader = BufReader::new(&mut connection);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let mut len = 0;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = value.trim().parse::<usize>().unwrap();
            }
        }
        let mut raw = vec![0; len];
        reader.read_exact(&mut raw).unwrap();
        (connection, first, serde_json::from_slice(&raw).unwrap())
    }
}
fn respond(mut socket: TcpStream, status: &str, payload: &str) {
    write!(socket,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",payload.len()).unwrap();
    socket.flush().unwrap();
}
const DIRECT: &[&str] = &[
    "notify",
    "--s",
    "codex",
    "--m",
    "P1 fixture",
    "--duration-minutes=2",
    "--json",
];

#[test]
fn cli_paths_help_config_env_and_errors_keep_streams_separate() {
    let s = Sandbox::new();
    let paths = s.run(&["paths"], b"");
    code(&paths, 0);
    assert!(paths.stderr.is_empty());
    assert_eq!(json_output(&paths)["dataDir"], s.path().to_str().unwrap());
    assert_eq!(json_output(&paths)["latestWatchLogPath"], "");

    for args in [&[][..], &["help"], &["--h"]] {
        let out = s.run(args, b"");
        code(&out, 0);
        assert!(String::from_utf8_lossy(&out.stdout).contains("telegram-check"));
    }
    let missing = s.run(&["p1-not-a-command"], b"");
    code(&missing, 1);
    assert!(missing.stdout.is_empty() && !missing.stderr.is_empty());
    let config = s.run(&["config", "--set", r#"{"ui":{"language":"en"}}"#], b"");
    code(&config, 0);
    assert_eq!(json_output(&config)["ui"]["language"], "en");
    assert_eq!(json_output(&config)["version"], 2);

    let env = s.run(&["env-status", "--create-example"], b"");
    code(&env, 0);
    assert_eq!(json_output(&env)["status"], "loaded");
    let check = s.run(&["telegram-check"], b"");
    code(&check, 1);
    assert_eq!(json_output(&check)["stage"], "getMe");
    assert_eq!(json_output(&check)["tokenSource"]["source"], "missing");
    let summary = s.run(&["summary-test"], b"");
    code(&summary, 0);
    assert_eq!(json_output(&summary)["error"], "disabled");

    let bad = s.run(&["open-file", "does-not-exist"], b"");
    code(&bad, 1);
    assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
    let status = s.run(&["hooks", "status"], b"");
    code(&status, 0);
    assert_eq!(json_output(&status).as_object().unwrap().len(), 9);
    assert_eq!(json_output(&status)["herdr"]["supported"], true);
}

#[test]
fn cli_task_timer_threshold_and_force_are_compatible() {
    let s = Sandbox::new();
    s.set(json!({"version":2,"sources":{"claude":{"minDurationMinutes":63}},
        "channels":{"desktop":{"enabled":false},"sound":{"enabled":false},"webhook":{"enabled":false}}}));
    let start = s.run(&["start", "--s", "claude", "--m", "计时", "--json"], b"");
    code(&start, 0);
    assert_eq!(json_output(&start)["task"], "计时");
    let stop = s.run(&["stop", "--source=claude", "--json"], b"");
    code(&stop, 0);
    assert!(json_output(&stop)["reason"]
        .as_str()
        .unwrap()
        .contains("below threshold"));
    let again = s.run(&["stop", "--source=claude", "--json"], b"");
    code(&again, 0);
    assert!(json_output(&again)["reason"]
        .as_str()
        .unwrap()
        .contains("No duration recorded"));
    let forced = s.run(&["notify", "--force=false", "--json"], b"");
    code(&forced, 0);
    assert_eq!(
        json_output(&forced)["reason"],
        "No notification channels enabled"
    );
    let state: Value =
        serde_json::from_slice(&fs::read(s.path().join("state.json")).unwrap()).unwrap();
    assert_eq!(state["tasks"], json!({}));
}

#[test]
fn hooked_json_stdin_uses_each_native_stdout_contract() {
    let s = Sandbox::new();
    s.quiet_channels(None);
    for (source, phase, expected) in [
        ("gemini", None, "{}"),
        ("codex", None, "{}"),
        ("deepseek", None, "{}"),
        ("antigravity", Some("stop"), r#"{"decision":"allow"}"#),
        ("zcode", None, ""),
        ("grok", None, ""),
    ] {
        let mut args = vec!["notify", "--source", source, "--from-hook"];
        if let Some(phase) = phase {
            args.extend(["--antigravity-event", phase]);
        }
        let response = s.run(&args, b"{malformed");
        code(&response, 0);
        assert_eq!(
            String::from_utf8_lossy(&response.stdout).trim(),
            expected,
            "{source}"
        );
    }
}

#[test]
fn installed_codex_hook_delivers_once_per_session_and_forwards_daemon_configuration() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.quiet_channels(Some(&server.url()));
    let install_dir = s.path().join("程序 with spaces");
    fs::create_dir(&install_dir).unwrap();
    let executable = install_dir.join(Path::new(EXE).file_name().unwrap());
    fs::copy(EXE, &executable).unwrap();
    let codex_home = s.path().join("Codex 配置");
    let config = codex_home.join("hooks.json");
    let manage = |action, endpoint: Option<&Path>| {
        let mut child = Command::new(&executable);
        s.configure(&mut child);
        child
            .env("CODEX_HOME", &codex_home)
            .args(["hooks", action, "--target", "codex"]);
        if let Some(endpoint) = endpoint {
            child.arg("--daemon-endpoint").arg(endpoint);
        }
        child.output().unwrap()
    };
    let preview = manage("preview", None);
    code(&preview, 0);
    assert!(!config.exists());
    let expected = json_output(&preview);
    let installed = || serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap();
    code(&manage("install", None), 0);
    let active = installed();
    assert_eq!(active, expected);
    let stop = &active["hooks"]["Stop"][0]["hooks"][0];
    assert_eq!(stop["async"] == true, !cfg!(windows));
    assert_eq!(active["hooks"]["Stop"][0]["hooks"][0]["timeout"], 120);
    assert_eq!(
        json_output(&manage("status", None))["codex"]["installed"],
        true
    );

    let start_hook = |hooks: &Value, session: &str| {
        let command = hooks["hooks"]["Stop"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(command.contains(executable.to_str().unwrap()));
        #[cfg(windows)]
        let mut child = {
            let command = hooks["hooks"]["Stop"][0]["hooks"][0]["command_windows"]
                .as_str()
                .unwrap();
            let mut shell = Command::new("powershell.exe");
            shell.args(["-NoProfile", "-NonInteractive", "-Command", command]);
            shell
        };
        #[cfg(unix)]
        let mut child = {
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", command]);
            shell
        };
        s.configure(&mut child);
        let mut child = child.spawn().unwrap();
        let mut payload: Vec<Value> =
            serde_json::from_str(include_str!("../../../tests/fixtures/p2/codex.json")).unwrap();
        let mut stop = payload.pop().unwrap();
        stop["session_id"] = json!(session);
        stop["cwd"] = json!(s.path());
        serde_json::to_writer(child.stdin.take().unwrap(), &stop).unwrap();
        child
    };
    let attempts: Vec<_> = ["session-a", "session-b", "session-a"]
        .iter()
        .map(|session| start_hook(&active, session))
        .collect();
    for _ in 0..2 {
        let (request, _, _) = server.post();
        respond(request, "200 OK", "{}");
    }
    for child in attempts {
        let ack = child.wait_with_output().unwrap();
        code(&ack, 0);
        assert_eq!(json_output(&ack), json!({}));
    }
    assert!(server.accept(Duration::from_millis(250)).is_none());

    let endpoint = if cfg!(windows) {
        PathBuf::from(r"\\.\pipe").join(s.path().file_name().unwrap())
    } else {
        s.path().join("daemon.sock")
    };
    let daemon = manage("preview", Some(&endpoint));
    code(&daemon, 0);
    code(&manage("install", Some(&endpoint)), 0);
    let active = installed();
    assert_eq!(active, json_output(&daemon));
    let output = start_hook(&active, "daemon-session")
        .wait_with_output()
        .unwrap();
    code(&output, 1);
    assert_eq!(json_output(&output), json!({}));
    assert!(!output.stderr.is_empty());
    assert!(server.accept(Duration::from_millis(250)).is_none());
    code(&manage("uninstall", None), 0);
    assert_eq!(
        json_output(&manage("status", None))["codex"]["installed"],
        false
    );
}

#[test]
fn cli_return_codes_preserve_child_exit_and_json_stdout() {
    let s = Sandbox::new();
    s.quiet_channels(None);
    let platform: Vec<_> = if cfg!(windows) {
        vec!["cmd.exe", "/d", "/c", "exit", "7"]
    } else {
        vec!["/bin/sh", "-c", "exit 7"]
    };
    let mut args = vec!["run", "--s", "claude", "--json", "--"];
    args.extend(platform);
    let output = s.run(&args, b"");
    code(&output, 7);
    assert_eq!(json_output(&output)["skipped"], true);
}

#[test]
fn workspace_claim_allows_only_one_sender_across_processes() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.quiet_channels(Some(&server.url()));
    let children: Vec<_> = (0..4).map(|_| s.spawn(DIRECT, b"")).collect();
    let (target, _, value) = server.post();
    assert_eq!(value["msg_type"], "post");
    respond(target, "200 OK", "{}");
    let results: Vec<_> = children
        .into_iter()
        .map(|child| child.wait_with_output().unwrap())
        .collect();
    assert_eq!(
        results
            .iter()
            .filter(|o| {
                code(o, 0);
                json_output(o)["results"][0]["ok"] == true
            })
            .count(),
        1
    );
    assert!(server.accept(Duration::from_millis(250)).is_none());
}

#[test]
fn failed_delivery_and_abrupt_process_exit_release_the_claim() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.quiet_channels(Some(&server.url()));
    let first = s.spawn(DIRECT, b"");
    let (target, _, _) = server.post();
    respond(target, "400 Bad Request", "{}");
    let failure = first.wait_with_output().unwrap();
    code(&failure, 0);
    assert_eq!(json_output(&failure)["results"][0]["ok"], false);

    let mut crashed = s.spawn(DIRECT, b"");
    let (pending, _, _) = server.post();
    crashed.kill().unwrap();
    assert!(!crashed.wait().unwrap().success());
    drop(pending);

    let next = s.spawn(DIRECT, b"");
    let (target, _, _) = server.post();
    respond(target, "200 OK", "{}");
    let done = next.wait_with_output().unwrap();
    code(&done, 0);
    assert_eq!(json_output(&done)["results"][0]["ok"], true);
}

#[test]
fn idle_watch_and_hook_share_gemini_fingerprint() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.quiet_channels(Some(&server.url()));
    let file = s.path().join(".gemini/tmp/project/chats/session-test.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        &file,
        br#"{"messages":[{"type":"user","timestamp":"2024-01-01T00:00:00Z","content":"task"}]}"#,
    )
    .unwrap();
    let mut watch = s.spawn(
        &[
            "watch",
            "--source",
            "gemini",
            "--interval-ms",
            "500",
            "--gemini-quiet-ms",
            "500",
            "--quiet",
        ],
        b"",
    );
    struct Stop<'a>(&'a mut Child);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _stop = Stop(&mut watch);
    let logs = s.path().join("watch-logs");
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let following = fs::read_dir(&logs)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                fs::read_to_string(entry.path())
                    .is_ok_and(|log| log.contains("[watch][gemini] following"))
            });
        if following {
            break;
        }
        assert!(Instant::now() < deadline, "watch did not attach");
        std::thread::sleep(Duration::from_millis(20));
    }
    let hook = json!({"hook_event_name":"AfterAgent","transcript_path":file,"prompt_response":"same result"});
    let child = s.spawn(
        &["notify", "--source", "gemini", "--from-hook"],
        &serde_json::to_vec(&hook).unwrap(),
    );
    let (target, _, _) = server.post();
    respond(target, "200 OK", "{}");
    assert_eq!(
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).trim(),
        "{}"
    );
    fs::write(&file,br#"{"messages":[{"type":"user","timestamp":"2024-01-01T00:00:00Z","content":"task"},{"type":"gemini","timestamp":"2024-01-01T00:00:01Z","content":"same result"}]}"#).unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let skipped = fs::read_dir(&logs).unwrap().flatten().any(|entry| {
            fs::read_to_string(entry.path())
                .is_ok_and(|log| log.contains("duplicate notification suppressed for gemini"))
        });
        if skipped {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "watch did not suppress duplicate"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(server.accept(Duration::from_millis(150)).is_none());
}

#[test]
fn summary_test_can_call_a_loopback_endpoint_and_returns_json() {
    let s = Sandbox::new();
    let server = Server::bind();
    fs::write(
        &s.env,
        format!(
            "SUMMARY_ENABLED=true\nSUMMARY_API_URL={}\nSUMMARY_API_KEY=fixture\n",
            server.url()
        ),
    )
    .unwrap();
    let child = s.spawn(&["summary-test"], b"");
    let (target, first, payload) = server.post();
    assert!(first.starts_with("POST /v1/chat/completions "));
    assert!(payload["messages"].is_array());
    respond(
        target,
        "200 OK",
        r#"{"choices":[{"message":{"content":"P1 summary"}}]}"#,
    );
    let result = child.wait_with_output().unwrap();
    code(&result, 0);
    assert_eq!(json_output(&result)["summary"], "P1 summary");
}

#[cfg(windows)]
#[test]
fn windows_popup_rejects_unknown_protocol() {
    let sandbox = Sandbox::new();
    let notice = json!({
        "protocol": 0,
        "card": {
            "heading": "Test notification", "context": "Claude", "english": true,
            "result": "", "prompt": "", "duration": ""
        },
        "source": "claude", "dark": false, "target": null
    });
    let output = sandbox.run(
        &["--internal-desktop-popup"],
        &serde_json::to_vec(&notice).unwrap(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
}

#[cfg(windows)]
#[test]
fn windows_nsis_replacement_preserves_hooks_and_real_uninstall_removes_them() {
    let nsis = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("tauri/NSIS");
    let compiler = nsis.join("makensis.exe");
    if !compiler.is_file() {
        eprintln!("NSIS unavailable; run after npm run dist:windows");
        return;
    }
    // Compile only the production lifecycle macros. The test installer never
    // touches the shell, installed applications, registry, or actual user profile.
    let s = Sandbox::new();
    fs::write(
        s.path().join("installer-hooks.nsh"),
        include_bytes!("../../../src-tauri/windows/installer-hooks.nsh"),
    )
    .unwrap();
    let script = s.path().join("lifecycle.nsi");
    fs::write(
        &script,
        format!(
            r#"
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "lifecycle.exe"
!include LogicLib.nsh
!include FileFunc.nsh
!addplugindir "{}"
!include "installer-hooks.nsh"
!define MAINBINARYNAME "termping-desktop"
LangString failedToKillApp 1033 "failed to stop process"
Var UpdateMode
Section
  StrCpy $INSTDIR "$EXEDIR"
  ${{GetOptions}} $CMDLINE "/UPDATE" $UpdateMode
  ${{IfNot}} ${{Errors}}
    StrCpy $UpdateMode 1
  ${{EndIf}}
  ${{GetOptions}} $CMDLINE "/INSTALL" $0
  ${{IfNot}} ${{Errors}}
    !insertmacro NSIS_HOOK_POSTINSTALL
  ${{Else}}
    !insertmacro NSIS_HOOK_PREUNINSTALL
  ${{EndIf}}
SectionEnd
"#,
            nsis.join(r"Plugins\x86-unicode\additional").display()
        ),
    )
    .unwrap();
    let build = Command::new(compiler)
        .arg("/INPUTCHARSET")
        .arg("UTF8")
        .arg(script)
        .output()
        .unwrap();
    code(&build, 0);
    fs::copy(EXE, s.path().join("termping.exe")).unwrap();
    let phase = |arg: &str| {
        let mut cmd = Command::new(s.path().join("lifecycle.exe"));
        s.configure(&mut cmd);
        code(&cmd.arg(arg).output().unwrap(), 0);
    };
    code(&s.run(&["hooks", "install", "--target", "claude"], b""), 0);
    let path = s.path().join(".claude/settings.json");
    let before = fs::read(&path).unwrap();
    phase("/UPDATE");
    assert_eq!(fs::read(&path).unwrap(), before);
    phase("/INSTALL");
    let root: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let cmd = root["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert!(cmd.contains(s.path().join("termping.exe").to_str().unwrap()));
    phase("/UNINSTALL");
    let root: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(root["hooks"]["Stop"].is_null() && root["hooks"]["Notification"].is_null());
}

#[test]
fn hooks_update_and_bulk_uninstall_refresh_and_remove_installed_sources() {
    fn replace_commands(value: &mut Value, from: &str, to: &str) {
        match value {
            Value::Object(map) => map
                .values_mut()
                .for_each(|value| replace_commands(value, from, to)),
            Value::Array(list) => list
                .iter_mut()
                .for_each(|value| replace_commands(value, from, to)),
            Value::String(text) if text.contains(from) => *text = text.replace(from, to),
            _ => (),
        }
    }
    fn commands(value: &Value) -> Vec<String> {
        fn walk(value: &Value, out: &mut Vec<String>) {
            match value {
                Value::Object(map) => {
                    for (key, value) in map {
                        if key == "command" {
                            if let Some(command) = value.as_str() {
                                out.push(command.to_owned());
                            }
                        } else {
                            walk(value, out);
                        }
                    }
                }
                Value::Array(list) => list.iter().for_each(|value| walk(value, out)),
                _ => (),
            }
        }
        let mut out = Vec::new();
        walk(value, &mut out);
        out
    }
    let s = Sandbox::new();
    code(&s.run(&["hooks", "install", "--target", "claude"], b""), 0);
    code(&s.run(&["hooks", "install", "--target", "gemini"], b""), 0);
    let claude_path = s.path().join(".claude/settings.json");
    let gemini_path = s.path().join(".gemini/settings.json");
    assert!(claude_path.is_file() && gemini_path.is_file());
    let old = if cfg!(windows) {
        r"C:\old\termping.exe"
    } else {
        "/old/termping"
    };
    let mut claude: Value = serde_json::from_slice(&fs::read(&claude_path).unwrap()).unwrap();
    replace_commands(&mut claude, EXE, old);
    // Pre-Notification Claude installations only registered Stop.
    claude["hooks"]
        .as_object_mut()
        .unwrap()
        .remove("Notification");
    claude["hooks"]["Stop"]
        .as_array_mut()
        .unwrap()
        .push(json!({"hooks":[{"type":"command","command":"other-tool keep"}]}));
    fs::write(&claude_path, serde_json::to_vec_pretty(&claude).unwrap()).unwrap();
    let mut gemini: Value = serde_json::from_slice(&fs::read(&gemini_path).unwrap()).unwrap();
    replace_commands(&mut gemini, EXE, old);
    fs::write(&gemini_path, serde_json::to_vec_pretty(&gemini).unwrap()).unwrap();

    code(&s.run(&["hooks", "update"], b""), 0);
    let claude: Value = serde_json::from_slice(&fs::read(&claude_path).unwrap()).unwrap();
    let claude_commands = commands(&claude);
    assert_eq!(commands(&claude["hooks"]["Notification"]).len(), 1);
    assert!(claude_commands
        .iter()
        .any(|command| command.contains(EXE) && command.contains("--source claude")));
    assert!(claude_commands
        .iter()
        .any(|command| command == "other-tool keep"));
    assert!(!claude_commands.iter().any(|command| command.contains(old)));
    let gemini: Value = serde_json::from_slice(&fs::read(&gemini_path).unwrap()).unwrap();
    let gemini_commands = commands(&gemini);
    assert!(gemini_commands
        .iter()
        .any(|command| command.contains(EXE) && command.contains("--source gemini")));
    assert!(!gemini_commands.iter().any(|command| command.contains(old)));

    code(&s.run(&["hooks", "uninstall"], b""), 0);
    let claude: Value = serde_json::from_slice(&fs::read(&claude_path).unwrap()).unwrap();
    let claude_commands = commands(&claude);
    assert!(claude_commands
        .iter()
        .any(|command| command == "other-tool keep"));
    assert!(!claude_commands
        .iter()
        .any(|command| command.contains("termping")));
    let gemini: Value = serde_json::from_slice(&fs::read(&gemini_path).unwrap()).unwrap();
    assert!(!commands(&gemini)
        .iter()
        .any(|command| command.contains("termping")));
    let status = s.run(&["hooks", "status", "--target", "claude"], b"");
    code(&status, 0);
    assert_eq!(json_output(&status)["claude"]["installed"], false);
    let status = s.run(&["hooks", "status", "--target", "gemini"], b"");
    code(&status, 0);
    assert_eq!(json_output(&status)["gemini"]["installed"], false);
}

#[test]
fn bulk_uninstall_removes_partial_claude_hooks_but_leaves_foreign_commands() {
    let s = Sandbox::new();
    code(&s.run(&["hooks", "install", "--target", "claude"], b""), 0);
    let path = s.path().join(".claude/settings.json");
    let mut root: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let foreign = json!([{"hooks":[{"command":"other-tool"}]}]);
    root["hooks"]["Notification"] = foreign.clone();
    fs::write(&path, serde_json::to_vec(&root).unwrap()).unwrap();
    let status = s.run(&["hooks", "status", "--target", "claude"], b"");
    assert_eq!(json_output(&status)["claude"]["installed"], false);
    let out = s.run(&["hooks", "uninstall", "--json"], b"");
    code(&out, 0);
    assert_eq!(json_output(&out)["removed"], json!(["claude"]));
    let root: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(root["hooks"], json!({"Notification":foreign}));
}

#[test]
fn hook_update_scopes_targets_and_preserves_per_source_arguments() {
    let s = Sandbox::new();
    let endpoint = if cfg!(windows) {
        r"\\.\pipe\custom-review"
    } else {
        "/tmp/custom-review.sock"
    };
    for id in ["claude", "gemini"] {
        let data = s.path().join(format!("custom {id}"));
        code(
            &s.run(
                &[
                    "hooks",
                    "install",
                    "--target",
                    id,
                    "--data-dir",
                    data.to_str().unwrap(),
                    "--daemon-endpoint",
                    endpoint,
                ],
                b"",
            ),
            0,
        );
    }
    let claude = s.path().join(".claude/settings.json");
    let gemini = s.path().join(".gemini/settings.json");
    let before = [fs::read(&claude).unwrap(), fs::read(&gemini).unwrap()];
    let out = s.run(&["hooks", "update", "--target", "claude", "--json"], b"");
    code(&out, 0);
    assert_eq!(json_output(&out)["updated"], json!(["claude"]));
    code(&s.run(&["hooks", "update", "--target", "unknown"], b""), 1);
    code(&s.run(&["hooks", "update"], b""), 0);
    assert_eq!(
        [fs::read(&claude).unwrap(), fs::read(&gemini).unwrap()],
        before
    );
    let new_data = s.path().join("explicit override");
    code(
        &s.run(
            &[
                "hooks",
                "update",
                "--target",
                "claude",
                "--data-dir",
                new_data.to_str().unwrap(),
            ],
            b"",
        ),
        0,
    );
    let updated: Value = serde_json::from_slice(&fs::read(&claude).unwrap()).unwrap();
    let cmd = updated["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert!(cmd.contains("explicit override") && cmd.contains(endpoint));
    assert_eq!(fs::read(gemini).unwrap(), before[1]);
}

#[test]
fn hook_maintenance_reports_invalid_config_and_continues_other_sources() {
    let s = Sandbox::new();
    code(&s.run(&["hooks", "install", "--target", "gemini"], b""), 0);
    let path = s.path().join(".claude/settings.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"{bad").unwrap();
    let targeted = s.run(&["hooks", "update", "--target", "gemini", "--json"], b"");
    code(&targeted, 0);
    assert_eq!(json_output(&targeted)["failed"], json!({}));
    for (action, key) in [("update", "updated"), ("uninstall", "removed")] {
        let out = s.run(&["hooks", action, "--json"], b"");
        code(&out, 1);
        let report = json_output(&out);
        assert_eq!(report["ok"], false);
        assert!(report["failed"]["claude"].is_string());
        assert_eq!(report[key], json!(["gemini"]));
        assert_eq!(fs::read(&path).unwrap(), b"{bad");
    }
}

#[test]
fn conflicting_hook_profiles_are_reported_without_rewriting_either_command() {
    let s = Sandbox::new();
    code(&s.run(&["hooks", "install", "--target", "claude"], b""), 0);
    let path = s.path().join(".claude/settings.json");
    let mut root: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let command = &mut root["hooks"]["Stop"][0]["hooks"][0]["command"];
    *command = json!(command.as_str().unwrap().replace(
        s.path().to_str().unwrap(),
        s.path().join("other").to_str().unwrap()
    ));
    let original = serde_json::to_vec(&root).unwrap();
    fs::write(&path, &original).unwrap();
    let report = s.run(&["hooks", "update", "--target", "claude", "--json"], b"");
    code(&report, 1);
    assert!(json_output(&report)["failed"]["claude"]
        .as_str()
        .unwrap()
        .contains("conflicting"));
    assert_eq!(fs::read(&path).unwrap(), original);
    let removed = s.run(&["hooks", "uninstall", "--json"], b"");
    code(&removed, 0);
    assert_eq!(json_output(&removed)["removed"], json!(["claude"]));
}

#[test]
fn claude_permission_alerts_dedupe_replays_but_deliver_distinct_tool_calls() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.set(json!({"version":2,"daemon":{"mode":"standalone"},
        "sources":{"claude":{"enabled":true,"channels":{"webhook":true}}},
        "channels":{"desktop":{"enabled":false},"sound":{"enabled":false},
        "webhook":{"enabled":true,"urls":[server.url()]}}}));
    let path = s.path().join("transcript.jsonl");
    let mut records = vec![
        json!({"type":"user","entrypoint":"cli","timestamp":1000,"message":{"content":"Run both"}}),
    ];
    let payload = serde_json::to_vec(&json!({"hook_event_name":"Notification","notification_type":"permission_prompt",
        "message":"Claude needs your permission to use Bash","session_id":"test","transcript_path":path})).unwrap();
    let args = [
        "notify",
        "--source",
        "claude",
        "--from-hook",
        "--force",
        "--json",
    ];
    for id in ["call-one", "call-two"] {
        records.push(json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","id":id}]}}));
        fs::write(
            &path,
            records
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let child = s.spawn(&args, &payload);
        let (stream, _, _) = server.post();
        respond(stream, "200 OK", "{}");
        let result = child.wait_with_output().unwrap();
        code(&result, 0);
        assert_eq!(json_output(&result)["skipped"], false);
        let replay = s.run(&args, &payload);
        assert!(json_output(&replay)["reason"]
            .as_str()
            .unwrap()
            .contains("duplicate"));
        records.push(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id}]}}),
        );
    }
}

#[test]
fn claude_stop_delivers_once_when_transcript_flushes_after_hook_start() {
    let s = Sandbox::new();
    let server = Server::bind();
    s.set(json!({"version":2,"daemon":{"mode":"standalone"},
        "sources":{"claude":{"enabled":true,"channels":{"webhook":true}}},
        "channels":{"desktop":{"enabled":false},"sound":{"enabled":false},
        "webhook":{"enabled":true,"urls":[server.url()]}}}));
    let path = s.path().join("stop.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"user","entrypoint":"cli","message":{"content":"check"}})
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"assistant","message":{"content":[{"type":"thinking"}]}})
    )
    .unwrap();
    let payload = serde_json::to_vec(
        &json!({"hook_event_name":"Stop","session_id":"test","transcript_path":path}),
    )
    .unwrap();
    let args = [
        "notify",
        "--source",
        "claude",
        "--from-hook",
        "--force",
        "--json",
    ];
    let child = s.spawn(&args, &payload);
    std::thread::sleep(Duration::from_millis(150));
    writeln!(
        file,
        "{}",
        json!({"type":"assistant","message":{"content":"final reply"}})
    )
    .unwrap();
    let (stream, _, body) = server.post();
    respond(stream, "200 OK", "{}");
    let result = child.wait_with_output().unwrap();
    code(&result, 0);
    assert_eq!(json_output(&result)["skipped"], false);
    assert!(body.to_string().contains("final reply"), "{body}");
    let replay = s.run(&args, &payload);
    assert!(json_output(&replay)["reason"]
        .as_str()
        .unwrap()
        .contains("duplicate"));
}
