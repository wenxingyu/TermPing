mod fingerprint;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub use fingerprint::fingerprint_key;

/// Local X11 routing hints carried by the hook through the outbox.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct X11Origin {
    pub display: String,
    pub window: Option<u32>,
    /// Nearest parent first. Multiple windows can belong to one process.
    pub ancestors: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x11_origin: Option<X11Origin>,
    pub event_id: String,
    pub source: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_title: String,
    pub turn_id: Option<String>,
    pub parent_session_id: Option<String>,
    pub cwd: Option<PathBuf>,
    /// UTC Unix milliseconds.
    pub timestamp: u64,
    pub origin: Origin,
    #[serde(flatten)]
    pub kind: EventKind,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, Value>,
}

impl Event {
    pub fn new(
        source: impl Into<String>,
        session_id: impl Into<String>,
        origin: Origin,
        kind: EventKind,
    ) -> Self {
        Self {
            x11_origin: None,
            event_id: uuid::Uuid::new_v4().to_string(),
            source: source.into(),
            session_id: session_id.into(),
            session_title: String::new(),
            turn_id: None,
            parent_session_id: None,
            cwd: None,
            timestamp: now_ms(),
            origin,
            kind,
            extensions: BTreeMap::new(),
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Cli,
    Hook,
    Watch,
    Plugin,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event_type", content = "payload", rename_all = "snake_case")]
pub enum EventKind {
    TaskStarted(Task),
    TaskCompleted(Task),
    TaskFailed(Task),
    UserInputRequired(Input),
    SessionUpdated(SessionUpdate),
    SessionClosed(SessionClose),
    WatchActivity(Activity),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub title: String,
    pub output: String,
    pub user_text: String,
    pub duration_ms: Option<u64>,
    pub dedupe_key: Option<String>,
    pub skip_summary: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<ConfirmationWatch>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    pub request_id: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user_text: String,
    pub dedupe_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<ConfirmationWatch>,
}

/// Local transcript position immediately after a request. Never rendered in a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmationWatch {
    pub path: PathBuf,
    pub offset: u64,
    pub call_id: Option<String>,
    pub asynchronous: bool,
    pub turn_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum SessionUpdate {
    ToolStarted { call_id: String },
    ToolFinished { call_id: String },
    ChildStarted { session_id: String },
    ChildFinished { session_id: String },
    InputAcknowledged { request_id: String },
    InputResolved { request_id: String },
    TurnCancelled {},
    SessionRole { is_subagent: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionClose {
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Activity {
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    Complete,
    Error,
    Confirm,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    #[serde(skip)]
    pub x11_origin: Option<X11Origin>,
    pub event_id: String,
    pub source: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_title: String,
    pub turn_id: Option<String>,
    pub cwd: Option<PathBuf>,
    pub origin: Origin,
    pub timestamp: u64,
    pub kind: NotificationKind,
    pub task: Task,
}
