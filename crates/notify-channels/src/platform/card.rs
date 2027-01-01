use notify_config::Settings;
use notify_core::format_duration;
use notify_types::{Notification, NotificationKind, Origin};
use regex::{Captures, Regex};
use std::{path::Path, sync::OnceLock};

fn desktop_english(settings: &Settings) -> bool {
    settings.ui().english()
}

fn is_claude_completion(note: &Notification) -> bool {
    note.kind == NotificationKind::Complete
        && note.source == "claude"
        && matches!(note.origin, Origin::Hook | Origin::Watch)
}

fn codex_heading(note: &Notification, project: &str, english: bool) -> String {
    let session = completion_preview(&note.session_title, 40);
    if !session.is_empty() {
        return session;
    }
    if !project.is_empty() {
        return project.to_owned();
    }
    if english {
        "Codex completed"
    } else {
        "Codex 已完成"
    }
    .into()
}

fn project_name(note: &Notification) -> String {
    note.cwd
        .as_deref()
        .filter(|_| note.origin != Origin::Cli)
        .and_then(Path::file_name)
        .map(|name| completion_preview(&name.to_string_lossy(), 40))
        .unwrap_or_default()
}

fn claude_status(kind: NotificationKind, english: bool) -> &'static str {
    match (kind, english) {
        (NotificationKind::Complete, false) => "Claude 已完成",
        (NotificationKind::Complete, true) => "Claude completed",
        (NotificationKind::Error, false) => "Claude 失败",
        (NotificationKind::Error, true) => "Claude failed",
        (NotificationKind::Confirm, false) => "Claude 需要确认",
        (NotificationKind::Confirm, true) => "Claude needs confirmation",
    }
}

fn claude_task_prompt(note: &Notification) -> String {
    let prompt = completion_preview(&note.task.user_text, 40);
    if !prompt.is_empty() {
        return prompt;
    }
    if note.kind == NotificationKind::Complete {
        let title = note.task.title.trim();
        if !title.is_empty() && title != "Claude 完成" {
            return completion_preview(title, 40);
        }
    }
    String::new()
}

fn claude_header(note: &Notification, english: bool) -> (String, String) {
    let status = claude_status(note.kind, english);
    let session = completion_preview(&note.session_title, 40);
    let task = claude_task_prompt(note);
    if !task.is_empty() {
        let context = if session.is_empty() || session == task {
            status.to_owned()
        } else {
            format!("{session} · {status}")
        };
        (task, context)
    } else if !session.is_empty() {
        (session, status.to_owned())
    } else {
        (status.to_owned(), String::new())
    }
}

pub(crate) fn desktop_titles(settings: &Settings, note: &Notification) -> (String, String) {
    let english = desktop_english(settings);
    match note.kind {
        NotificationKind::Confirm => {
            if english {
                (
                    "Confirmation needed".into(),
                    "Please confirm in the workspace".into(),
                )
            } else {
                ("确认提醒".into(), "请确认任务结果".into())
            }
        }
        NotificationKind::Error => {
            let summary: String = note
                .task
                .output
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .take(4)
                .collect::<Vec<_>>()
                .join("\n")
                .chars()
                .take(280)
                .collect();
            let body = if summary.is_empty() {
                if english {
                    "See the session for details".into()
                } else {
                    "请查看会话输出详情".into()
                }
            } else {
                summary
            };
            (note.task.title.clone(), body)
        }
        NotificationKind::Complete if is_claude_completion(note) => {
            let completion = DesktopCard::new(note, english);
            let body = completion.body();
            if completion.context.is_empty() {
                (completion.heading, body)
            } else if body.is_empty() {
                (completion.heading, completion.context)
            } else {
                (
                    completion.heading,
                    format!("{}\n{}", completion.context, body),
                )
            }
        }
        NotificationKind::Complete => {
            let duration = note
                .task
                .duration_ms
                .map(|ms| {
                    format!(
                        "{}{}",
                        if english { "Duration: " } else { "耗时：" },
                        format_duration(ms)
                    )
                })
                .unwrap_or_default();
            let title = if note.source == "codex" && note.origin != Origin::Cli {
                codex_heading(note, &project_name(note), english)
            } else {
                note.task.title.clone()
            };
            (title, duration)
        }
    }
}

#[derive(serde::Serialize)]
#[cfg_attr(any(windows, target_os = "linux"), derive(serde::Deserialize))]
pub(crate) struct DesktopCard {
    pub(crate) heading: String,
    pub(crate) context: String,
    pub(crate) result: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) styles: Vec<(usize, crate::markdown::Style)>,
    pub(crate) prompt: String,
    pub(crate) duration: String,
    pub(crate) english: bool,
}

impl DesktopCard {
    fn new(note: &Notification, english: bool) -> Self {
        Self::with_result(
            note,
            english,
            completion_preview(&plain_reply(&note.task.output), 120),
        )
    }

    fn with_result(note: &Notification, english: bool, result: String) -> Self {
        let duration = note
            .task
            .duration_ms
            .map(format_duration)
            .unwrap_or_default();
        if note.source == "claude" {
            let (heading, context) = claude_header(note, english);
            return Self {
                heading,
                context,
                result,
                styles: Vec::new(),
                prompt: String::new(),
                duration,
                english,
            };
        }
        Self {
            heading: note.task.title.clone(),
            context: String::new(),
            result,
            styles: Vec::new(),
            prompt: completion_preview(&note.task.user_text, 65),
            duration,
            english,
        }
    }

    pub(crate) fn for_popup(note: &Notification, settings: &Settings) -> Self {
        let (result, styles) = if note.kind == NotificationKind::Complete {
            crate::markdown::preview(&note.task.output)
        } else {
            (popup_preview(&note.task.output), Vec::new())
        };
        let mut card = Self::with_result(note, desktop_english(settings), result);
        card.styles = styles;
        let source = super::super::source_name(&note.source);
        let project = project_name(note);
        if note.source == "codex"
            && note.origin != Origin::Cli
            && note.kind == NotificationKind::Complete
        {
            card.heading = codex_heading(note, &project, card.english);
            if project != card.heading {
                card.context = project;
            }
            card.prompt.clear();
            return card;
        }
        if matches!(note.source.as_str(), "claude" | "codex") && note.origin != Origin::Cli {
            let task = completion_preview(&note.task.user_text, 40);
            let session = completion_preview(&note.session_title, 40);
            let name = completion_preview(&note.task.title, 40);
            let status = match (note.kind, card.english) {
                (NotificationKind::Complete, true) => format!("{source} completed"),
                (NotificationKind::Complete, false) => format!("{source} 已完成"),
                (NotificationKind::Confirm, true) => format!("{source} needs confirmation"),
                (NotificationKind::Confirm, false) => format!("{source} 需要确认"),
                (NotificationKind::Error, true) => format!("{source} failed"),
                (NotificationKind::Error, false) => format!("{source} 失败"),
            };
            card.prompt.clear();
            if note.kind == NotificationKind::Complete {
                card.heading = [&session, &task, &name]
                    .into_iter()
                    .find(|s| {
                        !s.is_empty()
                            && !matches!(s.as_str(), "Claude 完成" | "Codex 完成" | "任务已完成")
                    })
                    .cloned()
                    .unwrap_or(status);
                if project != card.heading {
                    card.context = project;
                } else {
                    card.context.clear();
                }
                return card;
            } else {
                card.heading = status;
                if note.kind == NotificationKind::Confirm
                    && note.source == "claude"
                    && !card.english
                {
                    card.result = permission_preview(&card.result);
                }
                if card.result.is_empty() {
                    card.result = match (note.kind, card.english) {
                        (NotificationKind::Confirm, false) => "请回到工作区查看并处理请求。".into(),
                        (NotificationKind::Confirm, true) => {
                            "Review the request in your workspace.".into()
                        }
                        _ => desktop_titles(settings, note).1,
                    };
                }
            }
            let mut context = Vec::new();
            for field in [project, task, session] {
                if !field.is_empty() && field != card.heading && !context.contains(&field) {
                    context.push(field);
                }
            }
            card.context = context.join(" · ");
            return card;
        }
        let project = (!project.is_empty()).then_some(project);
        card.context = match project {
            Some(project) => format!("{source} · {project}"),
            None => source.into(),
        };
        match note.kind {
            NotificationKind::Confirm => {
                let (title, body) = desktop_titles(settings, note);
                card.heading = title;
                if card.result.is_empty() {
                    card.result = body;
                }
            }
            NotificationKind::Error => {
                if card.result.is_empty() {
                    card.result = desktop_titles(settings, note).1;
                }
                card.heading = if card.english {
                    "Task failed"
                } else {
                    "任务失败"
                }
                .into();
                if card.prompt.is_empty() {
                    card.prompt = completion_preview(&note.task.title, 65);
                }
            }
            NotificationKind::Complete if card.heading.trim().is_empty() => {
                card.heading = if card.english {
                    "Task completed"
                } else {
                    "任务已完成"
                }
                .into();
            }
            NotificationKind::Complete => (),
        }
        card
    }

    #[cfg(windows)]
    pub(crate) fn title(&self) -> String {
        if self.context.is_empty() {
            self.heading.clone()
        } else {
            format!("{} · {}", self.heading, self.context)
        }
    }

    pub(crate) fn body(&self) -> String {
        let (result, task, duration) = if self.english {
            ("Result: ", "Task: ", "Duration: ")
        } else {
            ("结果：", "任务：", "耗时：")
        };
        [
            (result, &self.result),
            (task, &self.prompt),
            (duration, &self.duration),
        ]
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(label, text)| format!("{label}{text}"))
        .collect::<Vec<_>>()
        .join("\n")
    }
}

fn permission_preview(value: &str) -> String {
    static PERMISSION: OnceLock<Regex> = OnceLock::new();
    let pattern = PERMISSION.get_or_init(|| Regex::new(
        r"(?i)^Claude(?: Code)? (?:needs|requests) (?:your )?permission to (?:use|run) ([a-z0-9_.:-]+?)[.!]?$"
    ).unwrap());
    if let Some(captures) = pattern.captures(value) {
        return format!("请求使用 {}，请回到工作区确认是否允许。", &captures[1]);
    }
    match value {
        "Claude needs your input" | "Claude is waiting for your input" => {
            "Claude 正在等待你的回复。".into()
        }
        "Claude needs your permission" | "Claude needs your permission to proceed" => {
            "请回到工作区查看 Claude 的权限请求。".into()
        }
        _ => value.to_owned(),
    }
}

fn popup_preview(value: &str) -> String {
    let plain = plain_reply(value);
    let lines = plain
        .lines()
        .map(|line| completion_preview(line, 121))
        .filter(|line| !line.is_empty())
        .take(61)
        .collect::<Vec<_>>();
    super::super::truncate(&lines.join("\n"), 120, "…")
}

fn plain_reply(value: &str) -> std::borrow::Cow<'_, str> {
    static MARKUP: OnceLock<Regex> = OnceLock::new();
    MARKUP
        .get_or_init(|| {
            Regex::new(concat!(
                r"(?m)^[ \t]{0,3}(?:#{1,6}[ \t]+|[-*+>][ \t]+|\x60{3,}[^\n]*)",
                r"|\*\*([^*\n]+)\*\*|__([^_\n]+)__|\x60([^\x60\n]+)\x60",
                r"|!?\[([^\]\n]+)\]\([^\)\n]+\)",
            ))
            .expect("static desktop preview pattern")
        })
        .replace_all(value, |capture: &Captures<'_>| {
            capture
                .iter()
                .skip(1)
                .flatten()
                .next()
                .map_or("", |m| m.as_str())
                .to_owned()
        })
}

fn completion_preview(value: &str, limit: usize) -> String {
    let line: String = value
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .enumerate()
        .flat_map(|(index, word)| (index != 0).then_some(' ').into_iter().chain(word.chars()))
        .take(limit + 1)
        .collect();
    super::super::truncate(&line, limit, "…")
}
