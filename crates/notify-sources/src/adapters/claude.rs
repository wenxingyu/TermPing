use super::{
    apply_event_blocks, find_in_blocks, hook_completion, jsonl_head, jsonl_tail, key, migrate_flat,
    optional, owned_command, path_at, str_at, task_error, text, timestamp,
};
use crate::adapter::{command_hook, hook_event, pretty, require_object};
use crate::{
    config, Event, EventKind, HookCall, HookEvent, HookStatus, InstallContext, Origin, Result,
    SourceAdapter, SourceId,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(crate) struct Claude;
const ID: SourceId = SourceId::Claude;
const EVENTS: [&str; 2] = ["Stop", "Notification"];
const INPUT_NOTIFICATIONS: [&str; 5] = [
    "permission_prompt",
    "worker_permission_prompt",
    "elicitation_dialog",
    "elicitation_url_dialog",
    "agent_needs_input",
];

impl SourceAdapter for Claude {
    fn source_id(&self) -> SourceId {
        ID
    }
    fn settings_path(&self, ctx: &InstallContext) -> PathBuf {
        ctx.home.join(".claude/settings.json")
    }
    fn executables(&self) -> &[&str] {
        &["claude"]
    }
    fn install_hooks(&self, ctx: &InstallContext) -> Result<HookStatus> {
        edit(self, ctx, true)
    }
    fn uninstall_hooks(&self, ctx: &InstallContext) -> Result<HookStatus> {
        edit(self, ctx, false)
    }
    fn hook_status(&self, ctx: &InstallContext) -> Result<HookStatus> {
        let path = self.settings_path(ctx);
        let found = config::read_json(&path)?.is_some_and(|root| {
            let hooks = &root["hooks"];
            EVENTS
                .iter()
                .all(|event| find_in_blocks(&hooks[*event], |entry| owned_command(entry, ID, ctx)))
        });
        Ok(HookStatus::new(path, found))
    }
    fn preview_hooks(&self, ctx: &InstallContext) -> Result<String> {
        let hook = command_hook(ctx.command(ID, &["--force"])?);
        pretty(
            json!({"hooks":{"Stop":[{"hooks":[hook.clone()]}],"Notification":[{"hooks":[hook]}]}}),
        )
    }
    fn parse_hook_event(&self, call: HookCall) -> Result<Option<HookEvent>> {
        require_object(&call)?;
        Ok(match call.json["hook_event_name"].as_str() {
            Some("Stop") => hook_event(ID, call, "Stop"),
            Some("Notification") => hook_event(ID, call, "Notification"),
            _ => None,
        })
    }
    fn normalize_event(&self, hook: HookEvent, ctx: &InstallContext) -> Result<Option<Event>> {
        let notification = hook.name == "Notification";
        let call = hook.call;
        let value = &call.json;
        if value["isSidechain"] == true
            || value["agent_id"].as_str().is_some_and(|id| !id.is_empty())
        {
            return Ok(None);
        }
        let transcript = path_at(value, &["transcript_path"]);
        let head = transcript
            .as_deref()
            .and_then(|p| jsonl_head(p, 64 * 1024).ok())
            .unwrap_or_default();
        let sdk = origin(value).or_else(|| head.iter().find_map(origin));
        if call.claude_only_interactive && sdk == Some(true) {
            return Ok(None);
        }
        if notification {
            return Ok(input_event(&call, value, transcript.as_deref(), ctx));
        }

        let mut output = text(&value["last_assistant_message"]);
        let turn = if let Some(path) = transcript.as_deref() {
            let Some(turn) = stop_turn(
                path,
                call.now.0,
                prompt_id(value),
                !output.is_empty(),
                std::thread::sleep,
            ) else {
                return Ok(None);
            };
            if call.claude_only_interactive && turn.sdk && sdk.is_none() {
                return Ok(None);
            }
            turn
        } else {
            Turn::default()
        };
        if output.is_empty() {
            output.clone_from(&turn.assistant);
        }
        if output.is_empty() {
            return Ok(None);
        }
        let mut event = hook_completion(ID, value, call.now.0, output);
        event.user_text.clone_from(&turn.user);
        event.duration_ms = turn.stop_duration(&event.output, call.now.0);
        // Stop can arrive before the transcript has caught up to this prompt.
        event.session_id = event.session_id.or_else(|| turn.session_id.clone());
        event.turn_id = optional(prompt_id(value)).or_else(|| turn.turn_id());
        let session = event.session_id.clone().unwrap_or_default();
        event.session_title = turn
            .title()
            .or_else(|| registry_title(&ctx.home, &session))
            .map(bounded_title)
            .unwrap_or_default();
        finish_completion(&mut event);
        if event.kind == EventKind::Completed {
            event.delay_ms = std::env::var("CLAUDE_HOOK_NOTIFY_DELAY_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1200);
        }
        Ok(Some(event))
    }
}

fn prompt_id(value: &Value) -> &str {
    str_at(value, &["prompt_id", "promptId", "turn_id", "turnId"])
}

fn finish_completion(event: &mut Event) {
    let prefix = if is_failure(&event.output) {
        task_error(event, "Claude");
        "claude-failed"
    } else {
        event.task.get_or_insert_with(|| "Claude 完成".into());
        "claude-complete"
    };
    // Without both IDs the delivery layer falls back to its text fingerprint.
    if let (Some(session), Some(turn)) = (&event.session_id, &event.turn_id) {
        event.dedupe_key = Some(format!("{prefix}:{}", key(&[session, turn])));
    }
}

// Large tool results can push the prompt outside the normal tail. Expand
// only when needed, with a hard limit even for very long-lived sessions.
fn stop_records(path: &Path) -> Vec<Value> {
    const MAX_TAIL: u64 = 16 * 1024 * 1024;
    let mut limit = 256 * 1024;
    loop {
        let Ok(records) = jsonl_tail(path, limit) else {
            return Vec::new();
        };
        if limit >= MAX_TAIL
            || records.iter().rev().any(|record| {
                record["type"] == "user"
                    && record["isSidechain"] != true
                    && !record["agent_id"].is_string()
                    && !has_block(record, "tool_result")
            })
            || path.metadata().map_or(true, |meta| meta.len() <= limit)
        {
            return records;
        }
        limit *= 4;
    }
}

// Stop can run before the JSONL writer flushes the last assistant blocks.
// A reply in the hook is authoritative even if the file still ends in tool_use.
fn stop_turn(
    path: &Path,
    now: u64,
    expected_prompt: &str,
    has_reply: bool,
    mut wait: impl FnMut(std::time::Duration),
) -> Option<Turn> {
    let mut first_user = None;
    for delay in [0, 20, 50, 100, 200, 300] {
        if delay != 0 {
            wait(std::time::Duration::from_millis(delay));
        }
        let mut turn = Turn::default();
        for record in stop_records(path) {
            if record["isSidechain"] == true || record["agent_id"].is_string() {
                continue;
            }
            turn.observe(&record, now);
            if record["type"] == "assistant" && text(&record["message"]).is_empty() {
                // An earlier progress message is not the final answer.
                turn.assistant.clear();
                turn.assistant_at = None;
            }
        }
        // Do not attribute the previous prompt's response or timing to this Stop.
        if !expected_prompt.is_empty()
            && turn
                .prompt_id
                .as_deref()
                .is_some_and(|id| id != expected_prompt)
        {
            if !has_reply {
                continue;
            }
            turn.user.clear();
            turn.user_at = None;
        }
        if has_reply {
            return Some(turn);
        }
        if let Some(start) = turn.user_at {
            let key = (turn.turn_id(), start, turn.user.clone());
            if first_user.get_or_insert_with(|| key.clone()) != &key {
                return None;
            }
        }
        if !turn.waiting_on_tool
            && !turn.assistant.is_empty()
            && turn
                .user_at
                .is_none_or(|start| turn.assistant_at.is_some_and(|end| end >= start))
        {
            return Some(turn);
        }
    }
    None
}

fn edit(adapter: &Claude, ctx: &InstallContext, install: bool) -> Result<HookStatus> {
    let path = adapter.settings_path(ctx);
    let desired = install
        .then(|| ctx.command(ID, &["--force"]).map(command_hook))
        .transpose()?;
    config::edit_json(&path, install, |root| {
        if let Some(list) = root.get_mut("hooks").and_then(Value::as_array_mut) {
            if install {
                root["hooks"] = migrate_flat(list)?;
            } else {
                list.retain(|v| !owned_command(v, ID, ctx));
                return Ok(());
            }
        }
        if !install && root.get("hooks").is_none() {
            return Ok(());
        }
        let hooks = config::object_mut(root, "hooks")?;
        let names: Vec<_> = hooks.keys().cloned().collect();
        for event in names.into_iter().filter(|e| !EVENTS.contains(&e.as_str())) {
            if hooks[&event].is_array() {
                apply_event_blocks(hooks, &event, None, |v| owned_command(v, ID, ctx))?;
            }
        }
        for event in EVENTS {
            apply_event_blocks(hooks, event, desired.clone(), |v| owned_command(v, ID, ctx))?;
        }
        Ok(())
    })?;
    adapter.hook_status(ctx)
}

fn input_event(
    call: &HookCall,
    value: &Value,
    transcript: Option<&Path>,
    ctx: &InstallContext,
) -> Option<Event> {
    let kind = str_at(value, &["notification_type", "notificationType"]);
    if !INPUT_NOTIFICATIONS.contains(&kind) {
        return None;
    }
    let mut turn = Turn::default();
    // Notification often contains only the tool name. Track unresolved calls in
    // this turn so identical permission messages for successive calls can pass.
    let mut pending = Vec::new();
    let position = transcript.and_then(|path| Some((path, path.metadata().ok()?.len())));
    if let Some(records) = transcript.and_then(|path| jsonl_tail(path, 256 * 1024).ok()) {
        for record in records {
            if record["isSidechain"] == true || record["agent_id"].is_string() {
                continue;
            }
            if record["type"] == "user" && !has_block(&record, "tool_result") {
                pending.clear();
            }
            if let Some(blocks) = record["message"]["content"].as_array() {
                for block in blocks {
                    match block["type"].as_str() {
                        Some("tool_use") => {
                            if let Some(id) = optional(str_at(block, &["id"])) {
                                pending.push(id);
                            }
                        }
                        Some("tool_result") => {
                            pending.retain(|id| id != str_at(block, &["tool_use_id"]));
                        }
                        _ => {}
                    }
                }
            }
            turn.observe(&record, call.now.0);
        }
    }
    let session = str_at(value, &["session_id", "sessionId"]).to_owned();
    let message = optional(&text(&value["message"])).or_else(|| optional(&text(&value["title"])));
    let mut event = Event::new(ID, Origin::Hook, EventKind::NeedsInput, call.now.0);
    event.session_id = optional(&session);
    event.cwd = path_at(value, &["cwd"]);
    event.output = message.unwrap_or_default();
    event.user_text = turn.user.clone();
    event.skip_summary = true;
    event.confirmation = position.map(|(path, offset)| notify_types::ConfirmationWatch {
        path: path.to_owned(),
        offset,
        call_id: optional(str_at(value, &["tool_use_id", "toolUseId"]))
            .or_else(|| pending.last().cloned())
            .or_else(|| optional(str_at(value, &["request_id", "requestId"]))),
        asynchronous: false,
        turn_id: None,
    });
    let request = optional(str_at(
        value,
        &["request_id", "requestId", "tool_use_id", "toolUseId"],
    ))
    .or_else(|| pending.pop());
    let fingerprint = if let Some(id) = request {
        key(&[&session, kind, "request", &id])
    } else {
        let turn_token = turn.user_at.map(|at| at.to_string()).unwrap_or_default();
        key(&[&session, kind, &event.output, &turn_token])
    };
    event.dedupe_key = Some(format!("claude-input:{fingerprint}"));
    event.session_title = turn
        .title()
        .or_else(|| registry_title(&ctx.home, &session))
        .map(bounded_title)
        .unwrap_or_default();
    Some(event)
}

fn origin(record: &Value) -> Option<bool> {
    let entry = str_at(record, &["entrypoint"]).to_ascii_lowercase();
    let source = str_at(record, &["promptSource"]).to_ascii_lowercase();
    // The VS Code extension tags interactive user prompts with promptSource "sdk"
    // while keeping entrypoint "claude-vscode"; classify it as interactive.
    if entry == "claude-vscode" {
        Some(false)
    } else if entry == "sdk-cli" || source == "sdk" {
        Some(true)
    } else if entry == "cli" || source == "typed" {
        Some(false)
    } else {
        None
    }
}

fn is_failure(output: &str) -> bool {
    let first = output
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let first = first
        .trim_start_matches(['⎿', '●', ' ', '✕', '⏺'])
        .to_ascii_lowercase();
    ["api error:", "error:", "error：", "错误:", "错误："]
        .iter()
        .any(|prefix| first.starts_with(prefix))
        || [
            "request failed",
            "request error",
            "authentication failed",
            "authentication error",
            "connection failed",
            "connection error",
            "network error",
            "rate limit",
            "timed out",
            "permission denied",
        ]
        .iter()
        .any(|prefix| {
            first.strip_prefix(prefix).is_some_and(|tail| {
                tail.chars()
                    .next()
                    .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_')
            })
        })
        || [
            "负载已经达到上限",
            "rate limit",
            "overloaded",
            "over capacity",
            "internal server error",
            "请求超时",
            "timed out",
        ]
        .iter()
        .any(|marker| output.to_lowercase().contains(marker))
}

fn bounded_title(title: String) -> String {
    title.chars().take(120).collect()
}

/// Live sessions publish their display name under `~/.claude/sessions/<pid>.json`.
fn registry_title(home: &Path, session: &str) -> Option<String> {
    if session.is_empty() {
        return None;
    }
    let mut derived = None;
    for entry in std::fs::read_dir(home.join(".claude").join("sessions"))
        .ok()?
        .flatten()
    {
        if entry.path().extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if value["sessionId"].as_str() != Some(session) {
            continue;
        }
        let name = text(&value["name"]);
        if name.is_empty() {
            continue;
        }
        if value["nameSource"].as_str() == Some("derived") {
            derived.get_or_insert(name);
        } else {
            return Some(name);
        }
    }
    derived
}

#[derive(Default)]
pub(crate) struct Turn {
    sdk: bool,
    session_id: Option<String>,
    prompt_id: Option<String>,
    user_uuid: Option<String>,
    user_at: Option<u64>,
    assistant_at: Option<u64>,
    due: Option<u64>,
    waiting_on_tool: bool,
    notified: bool,
    cwd: Option<PathBuf>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    user: String,
    assistant: String,
}

fn has_block(record: &Value, kind: &str) -> bool {
    record["message"]["content"]
        .as_array()
        .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == kind))
}

impl Turn {
    fn turn_id(&self) -> Option<String> {
        self.prompt_id.as_ref().or(self.user_uuid.as_ref()).cloned()
    }

    fn stop_duration(&self, reply: &str, stopped_at: u64) -> Option<u64> {
        // Stop can supply the final reply while the transcript still contains
        // only a progress update. Never pair that update's time with the reply.
        let end = if !self.waiting_on_tool && self.assistant == reply {
            self.assistant_at?
        } else {
            stopped_at
        };
        end.checked_sub(self.user_at?)
    }

    fn title(&self) -> Option<String> {
        self.custom_title
            .as_deref()
            .or(self.ai_title.as_deref())
            .map(str::to_owned)
    }

    pub(crate) fn deadline(&self, interactive_only: bool) -> Option<u64> {
        self.due
            .filter(|_| !self.notified && !self.waiting_on_tool && !(self.sdk && interactive_only))
    }

    pub(crate) fn note_origin(&mut self, record: &Value) {
        if record["isSidechain"] != true
            && record["agent_id"].as_str().is_none()
            && origin(record) == Some(true)
        {
            self.sdk = true;
        }
    }

    fn observe(&mut self, record: &Value, now: u64) {
        if record["isSidechain"] == true || record["agent_id"].as_str().is_some() {
            return;
        }
        self.note_origin(record);
        if let Some(id) = optional(str_at(record, &["sessionId", "session_id"])) {
            self.session_id = Some(id);
        }
        if let Some(path) = path_at(record, &["cwd"]) {
            self.cwd = Some(path);
        }
        let time = timestamp(&record["timestamp"]).unwrap_or(now);
        match record["type"].as_str() {
            Some("custom-title") => self.custom_title = optional(&text(&record["customTitle"])),
            Some("ai-title") => self.ai_title = optional(&text(&record["aiTitle"])),
            Some("user") if has_block(record, "tool_result") => {
                // Watch may start mid-turn. Never use a tool result's own UUID.
                if self.prompt_id.is_none() {
                    self.prompt_id = optional(prompt_id(record));
                }
                self.waiting_on_tool = true;
                self.due = None;
            }
            Some("user") => {
                if record["isMeta"] != true {
                    // Older transcripts may only identify the original user message.
                    self.prompt_id = optional(prompt_id(record));
                    self.user_uuid = optional(str_at(record, &["uuid"]));
                }
                self.user_at = Some(time);
                self.assistant_at = None;
                self.user = text(&record["message"]);
                self.assistant.clear();
                self.waiting_on_tool = false;
                self.notified = false;
                self.due = None;
            }
            Some("assistant") if has_block(record, "tool_use") => {
                self.waiting_on_tool = true;
                self.due = None;
            }
            Some("assistant") => {
                let output = text(&record["message"]);
                if !output.is_empty() {
                    self.assistant_at = Some(time);
                    self.assistant = output;
                    self.waiting_on_tool = false;
                }
            }
            _ => (),
        }
    }

    pub(crate) fn ingest(&mut self, record: &Value, now: u64, quiet_ms: u64, seed: bool) {
        if record["isSidechain"] == true || record["agent_id"].as_str().is_some() {
            return;
        }
        let assistant = record["type"] == "assistant"
            && !has_block(record, "tool_use")
            && !text(&record["message"]).is_empty();
        self.observe(record, now);
        if assistant && !seed {
            self.due = Some(now.saturating_add(quiet_ms.max(500)));
        }
    }

    pub(crate) fn flush(
        &mut self,
        session: &str,
        now: u64,
        interactive_only: bool,
    ) -> Option<Event> {
        if (self.sdk && interactive_only)
            || self.notified
            || self.waiting_on_tool
            || self.due.is_none_or(|due| due > now)
        {
            return None;
        }
        self.due = None;
        let mut event = Event::new(ID, Origin::Watch, EventKind::Completed, now);
        // Watch indexes transcripts by path, while Stop supplies a session ID.
        event.session_id = self.session_id.clone().or_else(|| {
            let path = Path::new(session);
            if path.extension().is_some_and(|ext| ext == "jsonl") {
                path.file_stem()?.to_str().and_then(optional)
            } else {
                optional(session)
            }
        });
        event.turn_id = self.turn_id();
        event.session_title = self.title().map(bounded_title).unwrap_or_default();
        event.cwd = self.cwd.clone();
        event.user_text = self.user.clone();
        event.output = self.assistant.clone();
        event.duration_ms = self
            .assistant_at?
            .checked_sub(self.user_at.unwrap_or(self.assistant_at?));
        self.notified = true;
        finish_completion(&mut event);
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn stop_never_borrows_a_previous_prompts_answer_or_timing() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        let mut append = |id: &str| {
            writeln!(
                file,
                "{}",
                json!({"type":"user","promptId":id,"message":id})
            )
            .unwrap();
            writeln!(file, "{}", json!({"type":"assistant","message":id})).unwrap();
        };
        append("old");
        let early = stop_turn(&path, 1000, "new", true, |_| panic!("hook has reply")).unwrap();
        assert!(early.user.is_empty());
        assert_eq!(early.stop_duration("new", 1000), None);
        let flushed = stop_turn(&path, 1000, "new", false, |_| append("new")).unwrap();
        assert_eq!(flushed.assistant, "new");
        assert_eq!(flushed.turn_id().as_deref(), Some("new"));
    }

    #[test]
    fn stop_waits_for_a_complete_reply_and_ignores_progress() {
        for block in ["thinking", "tool_use"] {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            let path = file.path().to_owned();
            writeln!(
                file,
                "{}",
                json!({"type":"user","uuid":"one","message":"question"})
            )
            .unwrap();
            writeln!(file, "{}", json!({"type":"assistant","message":"working"})).unwrap();
            writeln!(
                file,
                "{}",
                json!({"type":"assistant","message":{"content":[{"type":block}]}})
            )
            .unwrap();
            let mut attempts = 0;
            let turn = stop_turn(&path, 1000, "", false, |_| {
                attempts += 1;
                match attempts {
                    1 => write!(file, "{{\"type\":\"assistant\",").unwrap(),
                    2 => writeln!(file, "\"message\":\"done\"}}").unwrap(),
                    _ => panic!("retry after final text"),
                }
            })
            .unwrap();
            assert_eq!(turn.assistant, "done");
            assert_eq!(turn.user, "question");
            assert_eq!(attempts, 2);
        }
    }

    #[test]
    fn stop_does_not_use_the_next_turn_or_notify_on_timeout() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        writeln!(
            file,
            "{}",
            json!({"type":"user","uuid":"one","message":"question"})
        )
        .unwrap();
        let mut waited = std::time::Duration::ZERO;
        assert!(stop_turn(&path, 1000, "", false, |delay| waited += delay).is_none());
        assert!(waited.as_millis() <= 700);
        assert!(stop_turn(&path, 1000, "", false, |_| {
            writeln!(
                file,
                "{}",
                json!({"type":"user","uuid":"two","message":"question"})
            )
            .unwrap();
            writeln!(
                file,
                "{}",
                json!({"type":"assistant","message":"other answer"})
            )
            .unwrap();
        })
        .is_none());
    }
}
