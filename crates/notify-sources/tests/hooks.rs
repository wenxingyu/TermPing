use notify_sources::{
    accept, adapter, adapters, Clock, CompletionPolicy, Event, EventKind, HookCall, InstallContext,
    Platform, Receipt, SourceId, Transport, WatchSessions,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const EXE: &str = env!("CARGO_BIN_EXE_termping-hook");
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures");

fn context(dir: &Path, platform: Platform) -> InstallContext {
    InstallContext {
        home: dir.join("设置 with spaces"),
        data_dir: dir.join("状态 with spaces"),
        executable: EXE.into(),
        platform,
        transport: Transport::Standalone,
        overrides: BTreeMap::new(),
    }
}
fn fixture(source: SourceId) -> Vec<Value> {
    serde_json::from_slice(
        &fs::read(
            Path::new(FIXTURES)
                .join("p2")
                .join(format!("{source}.json")),
        )
        .unwrap(),
    )
    .unwrap()
}
fn write(path: &Path, value: Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}
fn installed_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn run(ctx: &InstallContext, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(EXE)
        .args(["--data-dir", ctx.data_dir.to_str().unwrap()])
        .args(args)
        .env("USERPROFILE", &ctx.home)
        .env("HOME", &ctx.home)
        .env("CLAUDE_HOOK_NOTIFY_DELAY_MS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}
fn norm(
    ctx: &InstallContext,
    id: SourceId,
    value: Value,
    at: u64,
    arg: Option<&str>,
) -> Option<Event> {
    let mut call = HookCall::new(value, Clock(at));
    call.antigravity_event = arg.map(str::to_owned);
    let adapter = adapter(id);
    let hook = adapter.parse_hook_event(call).unwrap()?;
    adapter.normalize_event(hook, ctx).unwrap()
}

#[test]
fn eight_native_installers_are_idempotent_and_preserve_other_configuration() {
    for platform in [Platform::Windows, Platform::Macos, Platform::Linux] {
        let root = tempfile::tempdir().unwrap();
        let ctx = context(root.path(), platform);
        for id in [
            SourceId::Claude,
            SourceId::Codex,
            SourceId::Gemini,
            SourceId::Opencode,
            SourceId::Zcode,
            SourceId::Deepseek,
            SourceId::Grok,
            SourceId::Antigravity,
        ] {
            let source = adapter(id);
            let path = source.settings_path(&ctx);
            let preview = source.preview_hooks(&ctx).unwrap();
            assert!(!path.exists(), "{id} preview wrote a file");
            assert!(
                !preview.contains("ai-reminder.js"),
                "{id} preview requires Node"
            );
            let third_party = json!({"type":"command","command":"another tool"});
            let before = match id {
                SourceId::Claude => Some(
                    json!({"user":42,"hooks":{"Stop":[{"matcher":"m","hooks":[third_party]}]}}),
                ),
                SourceId::Gemini => Some(
                    json!({"user":42,"hooks":{"AfterAgent":[{"matcher":"m","hooks":[third_party]}]}}),
                ),
                SourceId::Codex => Some(
                    json!({"user":42,"hooks":{"Stop":[{"matcher":"m","hooks":[third_party]}]}}),
                ),
                SourceId::Zcode => Some(
                    json!({"user":42,"hooks":{"enabled":true,"events":{"Stop":[{"hooks":[third_party]}]}}}),
                ),
                SourceId::Antigravity => {
                    Some(json!({"user":42,"ThirdParty":{"Stop":[third_party]}}))
                }
                _ => None,
            };
            if let Some(before) = &before {
                write(&path, before.clone());
            }
            let expected_bytes = fs::read(&path).ok();
            assert!(source.install_hooks(&ctx).unwrap().installed, "{id}");
            let installed = fs::read(&path).unwrap();
            if let Some(expected) = expected_bytes {
                let backup = path.with_file_name(format!(
                    "{}.notify.bak",
                    path.file_name().unwrap().to_str().unwrap()
                ));
                assert_eq!(fs::read(backup).unwrap(), expected, "{id}");
            }
            assert!(source.install_hooks(&ctx).unwrap().installed);
            assert_eq!(
                fs::read(&path).unwrap(),
                installed,
                "{id} changed on repeat"
            );
            assert!(!source.uninstall_hooks(&ctx).unwrap().installed, "{id}");
            assert!(
                !source.uninstall_hooks(&ctx).unwrap().installed,
                "{id} second uninstall"
            );
            if let Some(before) = before {
                assert_eq!(
                    installed_file(&path),
                    before,
                    "{id} changed unrelated config"
                );
            }
        }
    }
}

#[test]
fn malformed_and_foreign_configurations_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    for source in adapters().filter(|source| source.source_id() != SourceId::Herdr) {
        let path = source.settings_path(&ctx);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"foreign and malformed").unwrap();
        assert!(
            source.install_hooks(&ctx).is_err(),
            "{}",
            source.source_id()
        );
        assert_eq!(fs::read(&path).unwrap(), b"foreign and malformed");
        let _ = source.uninstall_hooks(&ctx);
        assert_eq!(fs::read(&path).unwrap(), b"foreign and malformed");
    }
}

#[test]
fn customized_deepseek_bundle_is_preserved_as_a_unit() {
    let root = tempfile::tempdir().unwrap();
    let source = adapter(SourceId::Deepseek);
    for (changed, appended) in [
        ("index.js", b"export const userOption = true;\n".as_slice()),
        ("cordis.patch.yml", b"# customized by the user\n"),
        ("package.json", b""),
    ] {
        let ctx = context(&root.path().join(changed), Platform::current());
        assert!(source.install_hooks(&ctx).unwrap().installed);
        let script = source.settings_path(&ctx);
        let path = script.with_file_name(changed);
        if changed == "package.json" {
            let mut value = installed_file(&path);
            value["userOption"] = json!(true);
            write(&path, value);
        } else {
            let mut raw = fs::read(&path).unwrap();
            raw.extend_from_slice(appended);
            fs::write(&path, raw).unwrap();
        }
        let files = [
            script.clone(),
            script.with_file_name("cordis.patch.yml"),
            script.with_file_name("package.json"),
        ];
        let before = files.each_ref().map(|path| fs::read(path).unwrap());
        assert!(!source.hook_status(&ctx).unwrap().installed);
        assert!(source.install_hooks(&ctx).is_err());
        assert!(source.uninstall_hooks(&ctx).is_err());
        assert_eq!(
            files.map(|path| fs::read(path).unwrap()),
            before,
            "{changed}"
        );
    }
}

#[test]
fn termping_does_not_claim_or_remove_hooks_from_a_different_installation() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let source = adapter(SourceId::Claude);
    let path = source.settings_path(&ctx);
    let old = root.path().join("ai-reminder.exe");
    let command = format!(r#""{}" notify --source claude --from-hook"#, old.display());
    write(
        &path,
        json!({"hooks":{"Stop":[{"matcher":"","hooks":[
            {"type":"command","command":command}
        ]}]}}),
    );
    assert!(!source.hook_status(&ctx).unwrap().installed);
    assert!(source.install_hooks(&ctx).unwrap().installed);
    source.uninstall_hooks(&ctx).unwrap();
    assert_eq!(
        installed_file(&path)["hooks"]["Stop"][0]["hooks"][0]["command"],
        command
    );
}

#[test]
fn legacy_gemini_and_claude_handlers_keep_matcher_and_options() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    for (id, event) in [(SourceId::Claude, "Stop"), (SourceId::Gemini, "AfterAgent")] {
        let source = adapter(id);
        let path = source.settings_path(&ctx);
        let legacy = root.path().join("termping");
        let command = format!(
            "\"{}\" notify --source {id} --from-hook --force",
            legacy.display()
        );
        write(
            &path,
            json!({"hooks":[{"event":event,"command":command},
            {"event":event,"matcher":"target","command":"owned by another app","timeout":7}]}),
        );
        assert!(notify_sources::managed_hook_context(id, &ctx, true)
            .unwrap()
            .is_some());
        source.install_hooks(&ctx).unwrap();
        let now = installed_file(&path);
        let blocks = now["hooks"][event].as_array().unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["matcher"], "target");
        assert_eq!(blocks[0]["hooks"][0]["timeout"], 7);
        source.uninstall_hooks(&ctx).unwrap();
        assert_eq!(
            installed_file(&path)["hooks"][event]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn gemini_detects_and_migrates_legacy_after_agent_in_both_shapes() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let source = adapter(SourceId::Gemini);
    let path = source.settings_path(&ctx);
    let legacy_script = root.path().join("termping");
    let command = format!(
        "\"{}\" notify --source gemini --from-hook --force",
        legacy_script.display()
    );
    let mut foreign = json!({"type":"command","command":"other tool","timeout":7});
    for flat_root in [false, true] {
        foreign["matcher"] = json!("custom");
        let mut own = json!({"type":"command","command":command});
        if flat_root {
            own["event"] = json!("AfterAgent");
            foreign["event"] = json!("AfterAgent");
        }
        let items = json!([own, foreign]);
        let hooks = if flat_root {
            items
        } else {
            json!({"AfterAgent":items})
        };
        write(&path, json!({"hooks":hooks,"enabledByUser":true}));
        let before = fs::read(&path).unwrap();
        assert!(source.hook_status(&ctx).unwrap().installed);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(source.install_hooks(&ctx).unwrap().installed);
        let blocks = &installed_file(&path)["hooks"]["AfterAgent"];
        assert_eq!(blocks.as_array().unwrap().len(), 2);
        assert_eq!(blocks[0]["matcher"], "custom");
        assert_eq!(blocks[0]["hooks"][0]["timeout"], 7);
        assert!(!blocks[1]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .contains(".js"));
        assert!(!source.uninstall_hooks(&ctx).unwrap().installed);
        let remaining = installed_file(&path);
        assert_eq!(
            remaining["hooks"]["AfterAgent"].as_array().unwrap().len(),
            1
        );
        assert_eq!(remaining["enabledByUser"], true);
    }
}

#[test]
fn removing_last_owned_handler_preserves_user_hook_block_metadata() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    for (id, event) in [
        (SourceId::Claude, "Stop"),
        (SourceId::Codex, "Stop"),
        (SourceId::Gemini, "AfterAgent"),
        (SourceId::Zcode, "Stop"),
    ] {
        let source = adapter(id);
        let path = source.settings_path(&ctx);
        source.install_hooks(&ctx).unwrap();
        let mut installed = installed_file(&path);
        let blocks = if id == SourceId::Zcode {
            &mut installed["hooks"]["events"][event]
        } else {
            &mut installed["hooks"][event]
        };
        blocks[0]["matcher"] = json!("custom");
        blocks[0]["extension"] = json!({"enabled":true});
        write(&path, installed.clone());
        let before = fs::read(&path).unwrap();
        assert!(!source.uninstall_hooks(&ctx).unwrap().installed, "{id}");
        let remaining = installed_file(&path);
        let blocks = if id == SourceId::Zcode {
            &remaining["hooks"]["events"][event]
        } else {
            &remaining["hooks"][event]
        };
        assert_eq!(
            blocks,
            &json!([{"matcher":"custom","extension":{"enabled":true},"hooks":[]}]),
            "{id}"
        );
        let backup = path.with_file_name(format!(
            "{}.notify.bak",
            path.file_name().unwrap().to_str().unwrap()
        ));
        assert_eq!(fs::read(backup).unwrap(), before);
    }
}

#[test]
fn installation_through_binary_accepts_spaces_and_non_ascii() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let source = adapter(SourceId::Codex);
    let path = source.settings_path(&ctx);
    write(&path, json!({"keep": "不修改"}));
    let output = run(
        &ctx,
        &["hooks", "install", "--target", "codex", "--json"],
        b"",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["ok"],
        true
    );
    assert_eq!(installed_file(&path)["keep"], "不修改");
    let output = run(&ctx, &["hooks", "uninstall", "--target", "codex"], b"");
    assert!(output.status.success());
    assert!(!source.hook_status(&ctx).unwrap().installed);
}

#[test]
fn installed_shell_hook_executes_a_native_binary_in_a_unicode_path() {
    let root = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), Platform::current());
    let folder = root.path().join("安装 path");
    fs::create_dir(&folder).unwrap();
    ctx.executable = folder.join(Path::new(EXE).file_name().unwrap());
    fs::copy(EXE, &ctx.executable).unwrap();
    let source = adapter(SourceId::Codex);
    source.install_hooks(&ctx).unwrap();
    let cfg = installed_file(&source.settings_path(&ctx));
    let command = cfg["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    #[cfg(windows)]
    let mut child = {
        use std::os::windows::process::CommandExt;
        let mut shell = Command::new("cmd.exe");
        shell
            .args(["/d", "/s", "/c"])
            .raw_arg(format!("\"{command}\""));
        shell
    };
    #[cfg(unix)]
    let mut child = {
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", command]);
        shell
    };
    let mut child = child
        .env("USERPROFILE", &ctx.home)
        .env("HOME", &ctx.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let row = fixture(SourceId::Codex).pop().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&row).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "{}");
    assert_eq!(
        fs::read_dir(ctx.data_dir.join("source-inbox"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn each_fixture_reaches_its_adapter_and_invalid_events_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    for source in adapters() {
        let id = source.source_id();
        let rows = fixture(id);
        assert!(source
            .parse_hook_event(HookCall::new(json!("invalid"), Clock(1)))
            .is_err());
        assert!(norm(&ctx, id, json!({"hook_event_name":"not-a-hook"}), 1, None).is_none());
        for (index, mut row) in rows.into_iter().enumerate() {
            if row.get("cwd").is_some() {
                row["cwd"] = json!(root.path());
            }
            if id == SourceId::Antigravity {
                row["workspacePaths"] = json!([root.path()]);
            }
            let arg =
                (id == SourceId::Antigravity).then_some(if index == 0 { "start" } else { "stop" });
            let event =
                norm(&ctx, id, row, 2000 + index as u64 * 1000, arg).expect("fixture normalized");
            assert_eq!(event.source, id);
            if event.kind == EventKind::Started {
                assert_eq!(
                    accept(&ctx, &event, CompletionPolicy::default()).unwrap(),
                    Receipt::TimingOnly
                );
                continue;
            }
            assert!(!event.output.is_empty(), "{id}");
            if index == 1
                && matches!(
                    id,
                    SourceId::Codex | SourceId::Zcode | SourceId::Grok | SourceId::Antigravity
                )
            {
                assert_eq!(event.duration_ms, Some(1000), "{id}");
            }
            if !matches!(id, SourceId::Opencode) || index != 1 {
                assert_eq!(
                    accept(&ctx, &event, CompletionPolicy::default()).unwrap(),
                    Receipt::Accepted,
                    "{id}"
                );
            }
            assert_eq!(
                accept(&ctx, &event, CompletionPolicy::default()).unwrap(),
                Receipt::Duplicate,
                "{id}"
            );
        }
    }
}

#[test]
fn lifecycle_filters_sdk_child_background_and_unfinished_events() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    for (id, override_key, value) in [
        (SourceId::Claude, "entrypoint", json!("sdk-cli")),
        (SourceId::Claude, "isSidechain", json!(true)),
        (SourceId::Claude, "agent_id", json!("child")),
        (SourceId::Codex, "thread_source", json!("subagent")),
        (SourceId::Grok, "subagentType", json!("background")),
        (SourceId::Deepseek, "reason", json!("cancelled")),
        (SourceId::Antigravity, "fullyIdle", json!(false)),
    ] {
        let mut row = fixture(id).pop().unwrap();
        row[override_key] = value;
        let phase = (id == SourceId::Antigravity).then_some("stop");
        assert!(
            norm(&ctx, id, row, 2000, phase).is_none(),
            "{id}: {override_key}"
        );
    }
    let mut busy = fixture(SourceId::Opencode).remove(0);
    busy["status"]["type"] = json!("busy");
    assert!(norm(&ctx, SourceId::Opencode, busy, 2000, None).is_none());
    let herdr = fixture(SourceId::Herdr).remove(0);
    assert!(norm(&ctx, SourceId::Opencode, herdr, 2000, None).is_none());
}

#[test]
fn captured_claude_stop_uses_transcript_to_filter_sdk_sessions() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let directory = Path::new(FIXTURES).join("p2");
    let mut payload = installed_file(&directory.join("claude-client-stop.json"));
    let transcript = directory.join(payload["transcript_path"].as_str().unwrap());
    assert!(transcript.is_file());
    payload["transcript_path"] = json!(transcript);
    payload["cwd"] = json!(root.path());
    let source = adapter(SourceId::Claude);
    for interactive_only in [true, false] {
        let mut call = HookCall::new(payload.clone(), Clock(2000));
        call.claude_only_interactive = interactive_only;
        let raw = source.parse_hook_event(call).unwrap().unwrap();
        let event = source.normalize_event(raw, &ctx).unwrap();
        if interactive_only {
            assert!(event.is_none());
        } else {
            let event = event.unwrap();
            assert_eq!(event.session_id.as_deref(), Some("claude-client-sdk"));
            assert_eq!(event.user_text, "Review the sample.");
            assert_eq!(event.output, "Reviewed the sample.");
        }
    }
}

#[test]
fn standalone_binary_has_source_specific_stdout_and_cross_process_deduplication() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    write(
        &ctx.data_dir.join("settings.json"),
        json!({"sources":{"zcode":{"enabled":true},"deepseek":{"enabled":true}}}),
    );
    for (id, expected) in [
        (SourceId::Gemini, "{}"),
        (SourceId::Codex, "{}"),
        (SourceId::Deepseek, "{}"),
        (SourceId::Zcode, ""),
        (SourceId::Grok, ""),
        (SourceId::Antigravity, "{\"decision\":\"allow\"}"),
    ] {
        let mut args = vec!["notify", "--source", id.as_str(), "--from-hook"];
        if id == SourceId::Antigravity {
            args.extend(["--antigravity-event", "stop"]);
        }
        let out = run(&ctx, &args, b"{");
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            expected,
            "{id}"
        );
    }
    let row = fixture(SourceId::Codex).pop().unwrap();
    let args = ["notify", "--source", "codex", "--from-hook"];
    for _ in 0..2 {
        let out = run(&ctx, &args, &serde_json::to_vec(&row).unwrap());
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "{}");
    }
    assert_eq!(
        fs::read_dir(ctx.data_dir.join("source-inbox"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn try_again_after_claim_is_released_and_other_turns_can_claim() {
    use notify_sources::{ClaimOutcome, ClaimStore};
    let root = tempfile::tempdir().unwrap();
    let store = ClaimStore::new(root.path(), 2000);
    let ClaimOutcome::Acquired(first) = store.acquire("a", 10).unwrap() else {
        panic!("first claim");
    };
    let ClaimOutcome::Acquired(other) = store.acquire("b", 10).unwrap() else {
        panic!("parallel turn claim");
    };
    first.release();
    other.commit(11).unwrap();
    let ClaimOutcome::Acquired(retry) = store.acquire("a", 11).unwrap() else {
        panic!("retry claim");
    };
    retry.commit(20).unwrap();
    assert!(matches!(
        store.acquire("a", 21).unwrap(),
        ClaimOutcome::Duplicate
    ));
    assert!(matches!(
        store.acquire("a", 2020).unwrap(),
        ClaimOutcome::Acquired(_)
    ));
}

#[test]
fn codex_windows_command_quotes_powershell_literals_for_all_events() {
    let root = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), Platform::Windows);
    ctx.executable = r"C:\Jane's $apps\Term Ping\termping.exe".into();
    ctx.data_dir = r"C:\Jane's $data".into();
    let preview: Value =
        serde_json::from_str(&adapter(SourceId::Codex).preview_hooks(&ctx).unwrap()).unwrap();
    for name in [
        "UserPromptSubmit",
        "Stop",
        "PermissionRequest",
        "PreToolUse",
    ] {
        let hook = &preview["hooks"][name][0]["hooks"][0];
        assert_eq!(
            hook["command_windows"],
            r"& 'C:\Jane''s $apps\Term Ping\termping.exe' notify --source codex --from-hook --data-dir 'C:\Jane''s $data'"
        );
    }
}

#[test]
fn codex_confirmation_hooks_filter_tools_and_hide_command_arguments() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let mut row = json!({"session_id":"s", "hook_event_name":"PermissionRequest",
        "tool_name":"Bash", "tool_input":{"command":"secret"}, "originator":"Codex Desktop"});
    let event = norm(&ctx, SourceId::Codex, row.clone(), 2000, None).unwrap();
    assert_eq!(event.kind, EventKind::NeedsInput);
    assert!(event.codex_desktop && event.skip_summary);
    assert!(!event.output.contains("secret"));
    row["hook_event_name"] = json!("PreToolUse");
    assert!(norm(&ctx, SourceId::Codex, row.clone(), 2000, None).is_none());
    row["tool_input"] = json!({"questions":[{"question":"Continue?"}]});
    for tool in ["request_user_input", "request_user_input_async"] {
        row["tool_name"] = json!(tool);
        let event = norm(&ctx, SourceId::Codex, row.clone(), 2000, None).unwrap();
        assert_eq!(event.kind, EventKind::NeedsInput);
        assert_eq!(event.output, "Continue?");
    }
}

#[test]
fn codex_hook_distinguishes_desktop_from_editor_sessions() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let path = root.path().join("session.jsonl");
    for (originator, desktop) in [("Codex Desktop", true), ("codex_vscode", false)] {
        let mut row = fixture(SourceId::Codex).pop().unwrap();
        row["transcript_path"] = json!(path);
        fs::write(
            &path,
            json!({"type":"session_meta","payload":{"source":"vscode","originator":originator}})
                .to_string(),
        )
        .unwrap();
        let event = norm(&ctx, SourceId::Codex, row, 2000, None).unwrap();
        assert_eq!(event.codex_desktop, desktop);
    }
}

#[test]
fn concurrent_codex_candidates_only_publish_one_event() {
    use std::sync::{Arc, Barrier};
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let row = fixture(SourceId::Codex).pop().unwrap();
    let event = norm(&ctx, SourceId::Codex, row, 2000, None).unwrap();
    let count = 6;
    let barrier = Arc::new(Barrier::new(count));
    let threads: Vec<_> = (0..count)
        .map(|_| {
            let (ctx, event, barrier) = (ctx.clone(), event.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                accept(&ctx, &event, CompletionPolicy::default()).unwrap()
            })
        })
        .collect();
    let outcomes: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| **result == Receipt::Accepted)
            .count(),
        1
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| **result == Receipt::Duplicate)
            .count(),
        count - 1
    );
    assert_eq!(
        fs::read_dir(ctx.data_dir.join("source-inbox"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn watch_normalizes_claude_tool_cycle_codex_input_fork_and_gemini_merge() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let mut watch = WatchSessions::default();
    watch.claude_quiet_ms = 500;
    watch.gemini_quiet_ms = 500;
    let raw = fs::read_to_string(Path::new(FIXTURES).join("claude/tool-cycle.jsonl")).unwrap();
    let rows: Vec<Value> = raw
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    for row in &rows[..3] {
        watch.claude_record("c", row, 2000, false);
    }
    assert!(watch.flush(2800).is_empty());
    watch.claude_record("c", &rows[3], 2900, false);
    assert_eq!(watch.flush(3400)[0].output, "检查完成。");
    fn evt(kind: &str, turn: &str) -> Value {
        json!({"type":"event_msg","payload":{"type":kind,"turn_id":turn,"last_agent_message":"done"}})
    }
    watch.codex_parent_history("parent", ["inherited".into()]);
    watch.codex_record(
        "fork",
        &json!({"type":"session_meta","payload":{"id":"fork","forked_from_id":"parent"}}),
        1000,
        false,
    );
    watch.codex_record("fork", &evt("task_started", "inherited"), 1010, false);
    watch.codex_record("fork", &evt("task_complete", "inherited"), 1020, false);
    assert!(watch.flush(2000).is_empty());
    watch.codex_record("fork", &evt("task_started", "new"), 2100, false);
    let question = json!({"type":"response_item","payload":{"type":"function_call","call_id":"p1",
        "name":"request_user_input_async","arguments":{"question":"Continue"}}});
    assert_eq!(
        watch.codex_record("fork", &question, 2101, false)[0].kind,
        EventKind::NeedsInput
    );
    let ack =
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"p1"}});
    assert_eq!(
        watch.codex_record("fork", &ack, 2102, false)[0].kind,
        EventKind::InputAcknowledged
    );
    watch.codex_record("fork", &evt("task_complete", "new"), 2103, false);
    watch.codex_record("parent", &evt("task_started", "new"), 2103, false);
    let completions = watch.codex_record("parent", &evt("task_complete", "new"), 2104, false);
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].session_id.as_deref(), Some("parent"));
    watch.codex_record("fork", &evt("user_message", "new"), 2501, false);
    let events = watch.codex_record("fork", &evt("task_complete", "new"), 2502, false);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].parent_session_id.as_deref(), Some("parent"));
    for id in ["child", "guardian"] {
        watch.codex_record(
            id,
            &json!({"type":"session_meta","payload":{"id":id,
            "source":{"subagent":{"thread_spawn":{"parent_thread_id":"parent"}}}}}),
            3000,
            false,
        );
        watch.codex_record(id, &evt("task_complete", "child-turn"), 3100, false);
    }
    assert!(watch.flush(3500).is_empty());
    let mut row = fixture(SourceId::Gemini).remove(0);
    let file = PathBuf::from(row["transcript_path"].as_str().unwrap());
    let messages =
        json!([{"type":"user","timestamp":"2024-01-01T00:00:00Z","content":"Review the sample."}]);
    watch.gemini_snapshot(&file, &json!({"messages": messages}), 4000);
    let mut messages = messages;
    messages
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"gemini","timestamp":"2024-01-01T00:00:01Z",
        "content":row["prompt_response"]}));
    watch.gemini_snapshot(&file, &json!({"messages": messages}), 4100);
    let from_watch = watch.flush(4600).pop().unwrap();
    row["cwd"] = json!("different-directory");
    let from_hook = norm(&ctx, SourceId::Gemini, row, 4601, None).unwrap();
    assert_eq!(from_hook.dedupe_key, from_watch.dedupe_key);
    assert_eq!(
        accept(&ctx, &from_watch, CompletionPolicy::default()).unwrap(),
        Receipt::Accepted
    );
    assert_eq!(
        accept(&ctx, &from_hook, CompletionPolicy::default()).unwrap(),
        Receipt::Duplicate
    );
}

#[test]
fn codex_legacy_final_answer_can_be_followed_by_authoritative_completion() {
    let mut watch = WatchSessions::default();
    let session = "legacy-session";
    watch.codex_record(
        session,
        &json!({"type":"event_msg","payload":{
        "type":"task_started","turn_id":"turn-legacy"}}),
        1000,
        false,
    );
    let reply = json!({"type":"event_msg","payload":{"type":"agent_message",
        "phase":"final_answer","message":"Legacy final answer"}});
    assert!(watch.codex_record(session, &reply, 1010, false).is_empty());
    assert!(watch.flush(1809).is_empty());
    let fallback = watch.flush(1810).pop().unwrap();
    assert_eq!(fallback.output, "Legacy final answer");
    let explicit = json!({"type":"event_msg","payload":{"type":"task_complete",
        "turn_id":"turn-legacy","last_agent_message":"Authoritative answer"}});
    let events = watch.codex_record(session, &explicit, 1830, false);
    assert_eq!(events[0].output, "Authoritative answer");
    assert_eq!(events[0].dedupe_key, fallback.dedupe_key);
    assert!(watch
        .codex_record(session, &explicit, 1831, false)
        .is_empty());
}

#[test]
fn captured_codex_task_complete_uses_its_turn_and_suppresses_replays() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let mut watch = WatchSessions::default();
    let rows = include_str!("../../../tests/fixtures/p2/codex-client-task-complete.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let session = "codex-client-session";
    let mut completion = None;
    for (index, record) in rows.enumerate() {
        let now = 2000 + index as u64;
        let events = watch.codex_record(session, &record, now, false);
        if record["payload"]["type"] == "task_complete" {
            assert_eq!(events.len(), 1);
            completion = events.into_iter().next();
            assert!(watch
                .codex_record(session, &record, now + 1, false)
                .is_empty());
        } else {
            assert!(events
                .iter()
                .all(|event| event.kind != EventKind::Completed));
        }
    }
    let event = completion.unwrap();
    assert_eq!(event.kind, EventKind::Completed);
    assert_eq!(event.session_id.as_deref(), Some(session));
    assert_eq!(event.turn_id.as_deref(), Some("codex-client-turn"));
    assert_eq!(event.output, "Reviewed the sample.");
    assert!(watch.flush(100_000).is_empty());
    assert_eq!(
        accept(&ctx, &event, CompletionPolicy::default()).unwrap(),
        Receipt::Accepted
    );
    assert_eq!(
        accept(&ctx, &event, CompletionPolicy::default()).unwrap(),
        Receipt::Duplicate
    );
}

#[test]
fn antigravity_reads_only_the_final_public_reply_of_its_turn() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let mut rows = fixture(SourceId::Antigravity);
    let mut stop = rows.pop().unwrap();
    let mut start = rows.pop().unwrap();
    start["initialNumSteps"] = json!(3);
    stop.as_object_mut().unwrap().remove("finalModelOutput");
    let transcript = ctx
        .home
        .join(".gemini/antigravity/brain/safe/.system_generated/logs/transcript.jsonl");
    fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    let user = json!({"type":"USER_INPUT","source":"USER_EXPLICIT","step_index":2,"content":"private task"});
    let planner = json!({"type":"PLANNER_RESPONSE","source":"MODEL","step_index":4,
        "status":"DONE","content":"Visible reply","thinking":"private reasoning"});
    fs::write(&transcript, format!("{user}\n{planner}\n")).unwrap();
    norm(&ctx, SourceId::Antigravity, start, 1000, Some("start")).unwrap();
    let event = norm(
        &ctx,
        SourceId::Antigravity,
        stop.clone(),
        2000,
        Some("stop"),
    )
    .unwrap();
    assert_eq!(event.output, "Visible reply");
    let mut final_with_tools = planner.clone();
    final_with_tools["step_index"] = json!(5);
    final_with_tools["tool_calls"] = json!([{"name":"tool"}]);
    fs::write(
        &transcript,
        format!("{user}\n{planner}\n{final_with_tools}\n"),
    )
    .unwrap();
    assert!(norm(&ctx, SourceId::Antigravity, stop, 2000, Some("stop"))
        .unwrap()
        .output
        .is_empty());
}

#[test]
fn herdr_reconnect_preserves_configuration_and_owns_only_its_bridge() {
    let root = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), Platform::current());
    let herdr = root.path().join(if cfg!(windows) {
        "Herdr 测试.exe"
    } else {
        "Herdr 测试"
    });
    let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg(Path::new(FIXTURES).join("p2/herdr-host.rs"))
        .args(["--edition", "2021"])
        .arg("-o")
        .arg(&herdr)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    ctx.overrides.insert("HERDR_BIN_PATH".into(), herdr);
    let config_dir = root.path().join("配置 Herdr");
    fs::create_dir(&config_dir).unwrap();
    let env_path = config_dir.join("config.env");
    fs::write(&env_path, b"USER_SETTING=keep\n").unwrap();
    let state = root.path().join("plugin.state");
    fs::write(&state, b"true").unwrap();
    let adapter = adapter(SourceId::Herdr);
    assert!(
        notify_sources::managed_hook_context(SourceId::Herdr, &ctx, true)
            .unwrap()
            .is_none(),
        "a third-party plugin alone is not our bridge"
    );
    let status = adapter.install_hooks(&ctx).unwrap();
    let mut defaults = ctx.clone();
    defaults.data_dir = root.path().join("new default");
    let recovered = notify_sources::managed_hook_context(SourceId::Herdr, &defaults, true)
        .unwrap()
        .unwrap();
    assert_eq!(recovered.data_dir, ctx.data_dir);
    assert_eq!(status.details.unwrap()["configured"], true);
    assert!(fs::read_to_string(&env_path)
        .unwrap()
        .starts_with("USER_SETTING=keep\n"));
    adapter.install_hooks(&ctx).unwrap();
    adapter.uninstall_hooks(&ctx).unwrap();
    assert_eq!(fs::read(&env_path).unwrap(), b"USER_SETTING=keep\n");
    assert!(state.exists());
    fs::remove_file(&state).unwrap();
    fs::remove_file(&env_path).unwrap();
    assert!(adapter.install_hooks(&ctx).unwrap().installed);
    assert!(!adapter.uninstall_hooks(&ctx).unwrap().installed);
}

#[test]
fn maintenance_recovers_native_hook_arguments_after_the_executable_moves() {
    let root = tempfile::tempdir().unwrap();
    let mut old = context(root.path(), Platform::current());
    old.executable = root.path().join("previous install").join(if cfg!(windows) {
        "termping.exe"
    } else {
        "termping"
    });
    old.transport = Transport::Daemon(if cfg!(windows) {
        PathBuf::from(r"\\.\pipe\custom-notify")
    } else {
        root.path().join("custom socket")
    });
    for source in adapters().filter(|a| a.source_id() != SourceId::Herdr) {
        let id = source.source_id();
        source.install_hooks(&old).unwrap();
        let mut current = context(root.path(), Platform::current());
        // DeepSeek stores its bundle inside the selected profile.
        if id != SourceId::Deepseek {
            current.data_dir = root.path().join("new default");
        }
        let saved = notify_sources::managed_hook_context(id, &current, true)
            .unwrap()
            .unwrap();
        assert_eq!(saved.executable, current.executable, "{id}");
        assert_eq!(saved.data_dir, old.data_dir, "{id}");
        assert_eq!(saved.transport, old.transport, "{id}");
        assert!(source.install_hooks(&saved).unwrap().installed, "{id}");
    }
}

#[test]
fn claude_request_identity_takes_priority_over_the_transcript_and_message() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("session.jsonl");
    fs::write(
        &transcript,
        json!({"type":"assistant","message":{"content":[
        {"type":"tool_use","id":"unrelated"}]}})
        .to_string(),
    )
    .unwrap();
    let key = |request: &str, message: &str| {
        norm(
            &ctx,
            SourceId::Claude,
            json!({"hook_event_name":"Notification",
            "notification_type":"permission_prompt","session_id":"s","transcript_path":transcript,
            "request_id":request,"message":message}),
            1000,
            None,
        )
        .unwrap()
        .dedupe_key
        .unwrap()
    };
    assert_ne!(key("a", "Bash"), key("b", "Bash"));
    assert_eq!(key("a", "Bash"), key("a", "retry"));
    assert_ne!(key("a", "Bash"), key("", "Bash"));
}

#[test]
fn claude_vscode_sdk_prompt_source_is_treated_as_interactive() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("claude-vscode.jsonl");
    fs::write(
        &transcript,
        concat!(
            "{\"type\":\"user\",\"entrypoint\":\"claude-vscode\",\"promptSource\":\"sdk\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"检查工程\"}]}}\n",
            "{\"type\":\"assistant\",\"entrypoint\":\"claude-vscode\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"检查完成。\"}]}}\n"
        ),
    )
    .unwrap();
    let payload = json!({
        "hook_event_name": "Stop",
        "session_id": "claude-vscode-session",
        "transcript_path": transcript,
        "cwd": root.path(),
        "entrypoint": "claude-vscode",
        "stop_hook_active": false,
        "last_assistant_message": "检查完成。"
    });
    let mut call = HookCall::new(payload, Clock(2000));
    call.claude_only_interactive = true;
    let source = adapter(SourceId::Claude);
    let raw = source.parse_hook_event(call).unwrap().unwrap();
    let event = source
        .normalize_event(raw, &ctx)
        .unwrap()
        .expect("VS Code Claude session must stay interactive");
    assert_eq!(event.session_id.as_deref(), Some("claude-vscode-session"));
    assert_eq!(event.output, "检查完成。");

    let mut watch = WatchSessions::default();
    watch.claude_quiet_ms = 500;
    watch.claude_only_interactive = true;
    watch.claude_record(
        "claude-vscode-session",
        &json!({
            "type": "user",
            "entrypoint": "claude-vscode",
            "promptSource": "sdk",
            "message": {"content": [{"type": "text", "text": "检查工程"}]}
        }),
        2000,
        false,
    );
    watch.claude_record(
        "claude-vscode-session",
        &json!({
            "type": "assistant",
            "entrypoint": "claude-vscode",
            "message": {"content": [{"type": "text", "text": "检查完成。"}]}
        }),
        2100,
        false,
    );
    assert!(watch.flush(2500).is_empty());
    let events = watch.flush(2600);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].output, "检查完成。");
    assert_eq!(events[0].kind, EventKind::Completed);
}

#[test]
fn claude_session_title_comes_from_transcript_and_live_registry() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let source = adapter(SourceId::Claude);
    let transcript = root.path().join("titled.jsonl");
    fs::write(
        &transcript,
        concat!(
            "{\"type\":\"user\",\"entrypoint\":\"cli\",\"timestamp\":\"2024-01-01T00:00:00.000Z\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"排查登录超时\"}]}}\n",
            "{\"type\":\"assistant\",\"entrypoint\":\"cli\",\"timestamp\":\"2024-01-01T00:00:02.500Z\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"已定位问题。\"}]}}\n",
            "{\"type\":\"custom-title\",\"customTitle\":\"登录超时排查\",\"sessionId\":\"claude-titled\"}\n",
            "{\"type\":\"ai-title\",\"aiTitle\":\"修复登录超时\",\"sessionId\":\"claude-titled\"}\n"
        ),
    )
    .unwrap();
    let mut payload = json!({
        "hook_event_name": "Stop",
        "session_id": "claude-titled",
        "transcript_path": transcript,
        "cwd": root.path(),
        "entrypoint": "cli",
        "stop_hook_active": false,
        "last_assistant_message": "已定位问题。"
    });
    let normalize = |payload: &Value| {
        let mut call = HookCall::new(payload.clone(), Clock(2000));
        call.claude_only_interactive = true;
        source.parse_hook_event(call).unwrap().unwrap()
    };
    let event = source
        .normalize_event(normalize(&payload), &ctx)
        .unwrap()
        .unwrap();
    assert_eq!(event.session_title, "登录超时排查");
    assert_eq!(event.duration_ms, Some(2500));

    fs::write(
        &transcript,
        concat!(
            "{\"type\":\"user\",\"entrypoint\":\"cli\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"继续\"}]}}\n",
            "{\"type\":\"assistant\",\"entrypoint\":\"cli\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"完成。\"}]}}\n"
        ),
    )
    .unwrap();
    payload["session_id"] = json!("claude-registry");
    write(
        &ctx.home.join(".claude/sessions/42.json"),
        json!({"sessionId": "claude-registry", "name": "注册表中的会话", "nameSource": "auto"}),
    );
    let event = source
        .normalize_event(normalize(&payload), &ctx)
        .unwrap()
        .unwrap();
    assert_eq!(event.session_title, "注册表中的会话");

    let mut watch = WatchSessions::default();
    watch.claude_quiet_ms = 500;
    watch.claude_only_interactive = true;
    for record in [
        json!({"type": "ai-title", "aiTitle": "自动标题"}),
        json!({"type": "user", "entrypoint": "cli", "message": {"content": [{"type": "text", "text": "检查工程"}]}}),
        json!({"type": "assistant", "entrypoint": "cli", "message": {"content": [{"type": "text", "text": "检查完成。"}]}}),
        json!({"type": "custom-title", "customTitle": "手动标题"}),
    ] {
        watch.claude_record("claude-watch-title", &record, 2000, false);
    }
    let events = watch.flush(2600);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].session_title, "手动标题");
    assert_eq!(events[0].output, "检查完成。");
}

#[test]
fn claude_installs_stop_and_notification_hooks() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let source = adapter(SourceId::Claude);
    let path = source.settings_path(&ctx);
    let preview: Value = serde_json::from_str(&source.preview_hooks(&ctx).unwrap()).unwrap();
    for event in ["Stop", "Notification"] {
        let command = preview["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(command.contains("--source claude"), "{event}");
    }
    assert!(source.install_hooks(&ctx).unwrap().installed);
    let installed = installed_file(&path);
    for event in ["Stop", "Notification"] {
        let command = installed["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(command.contains("--source claude"), "{event}");
    }

    let mut partial = installed;
    partial["hooks"]
        .as_object_mut()
        .unwrap()
        .remove("Notification");
    write(&path, partial);
    assert!(!source.hook_status(&ctx).unwrap().installed);
    assert!(source.install_hooks(&ctx).unwrap().installed);

    assert!(!source.uninstall_hooks(&ctx).unwrap().installed);
    let remaining = installed_file(&path);
    assert!(remaining["hooks"].get("Notification").is_none());
    assert!(remaining["hooks"].get("Stop").is_none());
}

#[test]
fn claude_notification_hook_maps_user_input_prompts_to_needs_input() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("claude-confirm.jsonl");
    fs::write(
        &transcript,
        concat!(
            "{\"type\":\"user\",\"entrypoint\":\"cli\",\"timestamp\":\"2024-01-01T00:00:00.000Z\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"修复登录超时\"}]}}\n",
            "{\"type\":\"assistant\",\"entrypoint\":\"cli\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"tool-1\",\"name\":\"Bash\",\"input\":{}}]}}\n",
            "{\"type\":\"ai-title\",\"aiTitle\":\"登录超时排查\",\"sessionId\":\"claude-confirm\"}\n"
        ),
    )
    .unwrap();
    let payload = |kind: &str| {
        json!({
            "hook_event_name": "Notification",
            "session_id": "claude-confirm",
            "transcript_path": transcript,
            "cwd": root.path(),
            "entrypoint": "cli",
            "notification_type": kind,
            "message": "Claude needs your permission to use Bash"
        })
    };
    let source = adapter(SourceId::Claude);
    let normalize = |payload: Value| {
        let mut call = HookCall::new(payload, Clock(2000));
        call.claude_only_interactive = true;
        source.parse_hook_event(call).unwrap().unwrap()
    };
    let event = source
        .normalize_event(normalize(payload("permission_prompt")), &ctx)
        .unwrap()
        .unwrap();
    assert_eq!(event.kind, EventKind::NeedsInput);
    let watch = event.confirmation.as_ref().unwrap();
    assert_eq!(watch.path, transcript);
    assert_eq!(watch.offset, fs::metadata(&transcript).unwrap().len());
    assert_eq!(watch.call_id.as_deref(), Some("tool-1"));
    assert_eq!(event.session_id.as_deref(), Some("claude-confirm"));
    assert_eq!(event.user_text, "修复登录超时");
    assert_eq!(event.session_title, "登录超时排查");
    assert_eq!(event.output, "Claude needs your permission to use Bash");
    assert!(event
        .dedupe_key
        .as_deref()
        .unwrap()
        .starts_with("claude-input:"));
    assert_eq!(event.duration_ms, None);

    for allowed in [
        "worker_permission_prompt",
        "elicitation_dialog",
        "elicitation_url_dialog",
        "agent_needs_input",
    ] {
        assert_eq!(
            source
                .normalize_event(normalize(payload(allowed)), &ctx)
                .unwrap()
                .unwrap()
                .kind,
            EventKind::NeedsInput,
            "{allowed}"
        );
    }
    for ignored in ["idle_prompt", "agent_completed", "auth_success", ""] {
        assert!(
            source
                .normalize_event(normalize(payload(ignored)), &ctx)
                .unwrap()
                .is_none(),
            "{ignored}"
        );
    }
    let mut sdk = payload("permission_prompt");
    sdk["entrypoint"] = json!("sdk-cli");
    assert!(source
        .normalize_event(normalize(sdk), &ctx)
        .unwrap()
        .is_none());
}

#[test]
fn codex_stop_keeps_session_title_separate_from_current_turn_prompt() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("codex.jsonl");
    let records = [
        json!({"type":"turn_context","payload":{"turn_id":"old"}}),
        json!({"type":"event_msg","payload":{"type":"user_message","message":"old prompt"}}),
        json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"new"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"检查打包"}]}}),
        json!({"type":"turn_context","payload":{"turn_id":"next"}}),
        json!({"type":"event_msg","payload":{"type":"user_message","message":"next prompt"}}),
    ];
    fs::write(
        &transcript,
        records
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    let stop = |id| {
        norm(
            &ctx,
            SourceId::Codex,
            json!({"hook_event_name":"Stop","session_id":"s","turn_id":id,
        "transcript_path":transcript,"last_assistant_message":"done"}),
            2000,
            None,
        )
        .unwrap()
    };
    assert!(stop("new").session_title.is_empty());
    let home = ctx.home.join(".codex");
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("session_index.jsonl"),
        concat!(
            r#"{"id":"s","thread_name":"Old title"}"#,
            "\n",
            r#"{"id":"s","thread_name":"  构建检查  "}"#,
            "\n",
            r#"{"id":"other","thread_name":"Other project"}"#,
            "\n",
            r#"{"id":"s","thread_name":"unfinished"#,
        ),
    )
    .unwrap();
    assert_eq!(stop("new").session_title, "构建检查");
    assert_eq!(stop("new").user_text, "检查打包");
    assert_eq!(stop("unknown").user_text, "");
}

#[test]
fn claude_completion_uses_the_same_session_and_prompt_across_tool_calls() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("unrelated-name.jsonl");
    let rows = [
        json!({"type":"user","sessionId":"s","promptId":"p","uuid":"u","message":"question"}),
        json!({"type":"assistant","message":{"content":[{"type":"tool_use"}]}}),
        json!({"type":"user","uuid":"result","message":{"content":[{"type":"tool_result"}]}}),
        json!({"type":"user","isSidechain":true,"sessionId":"child","promptId":"other"}),
        json!({"type":"assistant","uuid":"reply","message":"watch answer"}),
    ];
    let mut watch = WatchSessions::default();
    watch.claude_quiet_ms = 500;
    let mut file = fs::File::create(&transcript).unwrap();
    for row in rows {
        writeln!(file, "{row}").unwrap();
        watch.claude_record(transcript.to_str().unwrap(), &row, 1000, false);
    }
    let watched = watch.flush(1500).pop().unwrap();
    assert_eq!(watched.session_id.as_deref(), Some("s"));
    assert_eq!(watched.turn_id.as_deref(), Some("p"));
    let stop = |input| norm(&ctx, SourceId::Claude, input, 2000, None).unwrap();
    let hook = stop(
        json!({"hook_event_name":"Stop","transcript_path":transcript,
        "session_id":"s","last_assistant_message":"hook answer"}),
    );
    assert_eq!(hook.turn_id, watched.turn_id);
    assert!(hook
        .dedupe_key
        .as_deref()
        .unwrap()
        .starts_with("claude-complete:"));
    assert_eq!(hook.dedupe_key, watched.dedupe_key);

    let direct = |session: &str, prompt: &str, reply: &str| {
        stop(json!({
            "hook_event_name":"Stop","session_id":session,"prompt_id":prompt,
            "last_assistant_message":reply
        }))
        .dedupe_key
    };
    assert_eq!(direct("s", "p", "changed"), watched.dedupe_key);
    assert_ne!(direct("other", "p", "watch answer"), watched.dedupe_key);
    assert_ne!(direct("s", "next", "watch answer"), watched.dedupe_key);
    assert_ne!(direct("s", "p", "Error: failed"), watched.dedupe_key);
    assert_eq!(direct("", "p", "done"), None);
    assert_eq!(direct("s", " ", "done"), None);
}

#[test]
fn claude_legacy_prompt_uuid_is_shared_and_cleared_on_the_next_prompt() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("legacy.jsonl");
    let mut file = fs::File::create(&transcript).unwrap();
    let mut watch = WatchSessions::default();
    watch.claude_quiet_ms = 500;
    for uuid in [Some("user-id"), None] {
        for row in [
            json!({"type":"user","uuid":uuid,"message":"question"}),
            json!({"type":"assistant","uuid":"answer-id","message":"done"}),
        ] {
            writeln!(file, "{row}").unwrap();
            watch.claude_record(transcript.to_str().unwrap(), &row, 1000, false);
        }
        let watched = watch.flush(1500).pop().unwrap();
        let hook = norm(
            &ctx,
            SourceId::Claude,
            json!({"hook_event_name":"Stop",
            "session_id":"legacy","transcript_path":transcript}),
            2000,
            None,
        )
        .unwrap();
        assert_eq!(watched.turn_id.as_deref(), uuid);
        assert_eq!(hook.dedupe_key.is_some(), uuid.is_some());
        assert_eq!(watched.dedupe_key, hook.dedupe_key);
    }
}

#[test]
fn claude_stop_prefers_hook_reply_over_unflushed_tool_state() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("stop.jsonl");
    let mut records = vec![
        json!({"type":"user","entrypoint":"cli","timestamp":1000,"message":"question"}),
        json!({"type":"assistant","timestamp":11000,"message":"working on it"}),
    ];
    let stop = |records: &[Value], now| {
        fs::write(
            &transcript,
            records
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        norm(
            &ctx,
            SourceId::Claude,
            json!({
                "hook_event_name":"Stop","session_id":"s","transcript_path":transcript,
                "last_assistant_message":"final answer"
            }),
            now,
            None,
        )
        .unwrap()
    };
    // A hook can have a reply even before the first assistant message is on disk.
    assert_eq!(stop(&records[..1], 57000).duration_ms, Some(56000));
    assert_eq!(stop(&[], 57000).duration_ms, None);
    // The file still ends at the 10-second progress update when Stop fires.
    assert_eq!(stop(&records, 57000).duration_ms, Some(56000));
    records.push(
        json!({"type":"assistant","timestamp":12000,"message":{"content":[{"type":"tool_use"}]}}),
    );
    records.push(
        json!({"type":"user","timestamp":45000,"message":{"content":[{"type":"tool_result"}]}}),
    );
    let event = stop(&records, 57000);
    assert_eq!(event.output, "final answer");
    assert_eq!(event.user_text, "question");
    assert_eq!(event.duration_ms, Some(56000));

    // Once the reply is on disk, a delayed hook must not inflate the time.
    records.push(json!({"type":"assistant","timestamp":57000,"message":"final answer"}));
    assert_eq!(stop(&records, 62000).duration_ms, Some(56000));
}

#[test]
fn claude_stop_recovers_start_before_large_tool_output() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), Platform::current());
    let transcript = root.path().join("long-turn.jsonl");
    let records = [
        json!({"type":"user","timestamp":1000,"message":"previous question"}),
        json!({"type":"user","timestamp":10000,"message":"current question"}),
        json!({"type":"assistant","timestamp":12000,"message":{"content":[{"type":"tool_use"}]}}),
        json!({"type":"user","timestamp":42000,"message":{"content":[{"type":"tool_result","content":"x".repeat(350_000)}]}}),
        json!({"type":"user","timestamp":43000,"isSidechain":true,"message":"child"}),
        json!({"type":"assistant","timestamp":66000,"message":"done"}),
    ];
    fs::write(&transcript, records.map(|r| r.to_string()).join("\n")).unwrap();
    let event = norm(
        &ctx,
        SourceId::Claude,
        json!({"hook_event_name":"Stop","session_id":"s",
        "transcript_path":transcript,"last_assistant_message":"done"}),
        68000,
        None,
    )
    .unwrap();
    assert_eq!(event.duration_ms, Some(56000));
    assert_eq!(event.user_text, "current question");
}
