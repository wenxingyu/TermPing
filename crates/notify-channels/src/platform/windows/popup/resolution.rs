//! Follow only new transcript lines belonging to an outstanding confirmation.
use notify_parser::{open_regular, LineCursor};
use notify_types::ConfirmationWatch;
use serde_json::Value;
use std::{
    io,
    path::{Component, Prefix},
};

pub(super) struct Tracker {
    request: ConfirmationWatch,
    claude: bool,
    cursor: Option<LineCursor>,
    stopped: bool,
}

impl Tracker {
    pub(super) fn new(request: ConfirmationWatch, claude: bool) -> Self {
        let path = &request.path;
        let local = path.is_absolute()
            && matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jsonl"));
        Self {
            request,
            claude,
            cursor: None,
            stopped: !local,
        }
    }

    pub(super) fn resolved(&mut self) -> bool {
        !self.stopped && self.poll().unwrap_or(false)
    }

    fn poll(&mut self) -> io::Result<bool> {
        let mut file = open_regular(&self.request.path)?;
        let size = file.metadata()?.len();
        if size < self.request.offset {
            self.stopped = true;
            return Ok(false);
        }
        if self.cursor.is_none() {
            self.cursor = Some(LineCursor::attach_history(
                &mut file,
                0,
                self.request.offset,
            )?);
        }
        let cursor = self.cursor.as_mut().unwrap();
        if cursor.offset() == size {
            return Ok(false);
        }
        let batch = cursor.jsonl(&mut file)?;
        if batch.reset {
            // The path now refers to a different transcript.
            self.stopped = true;
            return Ok(false);
        }
        let id = self.request.call_id.as_deref();
        Ok(batch.records.iter().any(|record| {
            if self.claude {
                claude_resolved(&record.value, id)
            } else {
                codex_resolved(&record.value, &self.request)
            }
        }))
    }
}

fn claude_resolved(record: &Value, id: Option<&str>) -> bool {
    if record["isSidechain"] == true || record["agent_id"].is_string() {
        return false;
    }
    let message = &record["message"];
    if message["role"] == "assistant" || record["type"] == "assistant" {
        return message["stop_reason"] == "end_turn";
    }
    if message["role"] != "user" && record["type"] != "user" {
        return false;
    }
    let content = &message["content"];
    content.is_string()
        || content.as_array().is_some_and(|parts| {
            let mut results = parts
                .iter()
                .filter(|part| part["type"] == "tool_result")
                .peekable();
            if results.peek().is_some() {
                return results.any(|part| part["tool_use_id"].as_str() == id);
            }
            parts.iter().any(|part| part["type"] == "text")
        })
}

fn codex_resolved(record: &Value, request: &ConfirmationWatch) -> bool {
    let payload = &record["payload"];
    match (record["type"].as_str(), payload["type"].as_str()) {
        (Some("turn_context"), _) => payload["turn_id"]
            .as_str()
            .or_else(|| payload["turnId"].as_str())
            .is_some_and(|turn| !turn.is_empty() && Some(turn) != request.turn_id.as_deref()),
        (
            Some("event_msg"),
            Some("user_message" | "task_started" | "turn_aborted" | "task_failed"),
        ) => true,
        (Some("response_item"), Some("message")) => payload["role"] == "user",
        (Some("response_item"), Some("function_call_output" | "custom_tool_call_output"))
            if !request.asynchronous =>
        {
            ["call_id", "id", "tool_call_id", "function_call_id"]
                .iter()
                .filter_map(|k| payload[*k].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
                == request.call_id.as_deref()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn claude_ignores_old_results_partial_lines_subagents_and_other_calls() {
        let mut file = tempfile::Builder::new()
            .suffix(".jsonl")
            .tempfile()
            .unwrap();
        let result = |id, side| {
            json!({"type":"user","isSidechain":side,
            "message":{"content":[{"type":"tool_result","tool_use_id":id}]}})
            .to_string()
        };
        writeln!(file, "{}", result("mine", false)).unwrap();
        let mut tracker = Tracker::new(
            ConfirmationWatch {
                path: file.path().to_owned(),
                offset: file.as_file().metadata().unwrap().len(),
                call_id: Some("mine".into()),
                asynchronous: false,
                turn_id: None,
            },
            true,
        );
        writeln!(file, "{}", result("mine", true)).unwrap();
        writeln!(file, "{}", result("other", false)).unwrap();
        write!(file, "{}", result("mine", false)).unwrap();
        assert!(!tracker.resolved());
        writeln!(file).unwrap();
        assert!(tracker.resolved());
    }

    #[test]
    fn codex_async_receipt_waits_for_an_answer_or_new_turn() {
        let mut request = ConfirmationWatch {
            path: "turn.jsonl".into(),
            offset: 0,
            call_id: Some("a".into()),
            asynchronous: false,
            turn_id: Some("current".into()),
        };
        let receipt = |id| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id}});
        assert!(!codex_resolved(&receipt("b"), &request));
        assert!(codex_resolved(&receipt("a"), &request));
        request.asynchronous = true;
        assert!(!codex_resolved(&receipt("a"), &request));
        let context = |turn| json!({"type":"turn_context","payload":{"turn_id":turn}});
        assert!(!codex_resolved(&context("current"), &request));
        assert!(codex_resolved(&context("next"), &request));
        assert!(codex_resolved(
            &json!({"type":"event_msg","payload":{"type":"user_message"}}),
            &request
        ));
    }
}
