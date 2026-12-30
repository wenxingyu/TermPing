use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
pub(super) struct Workspace {
    pub target: Option<String>,
    pub folder: Option<String>,
    pub window: Option<u32>,
    #[serde(default)]
    pub ancestors: Vec<u32>,
}

pub(super) struct Candidate {
    pub id: u32,
    pub pid: Option<u32>,
    pub class: String,
    pub title: String,
}

impl Candidate {
    pub fn still_open(&self, current: Option<&Self>) -> bool {
        current.is_some_and(|other| {
            self.id == other.id && self.pid == other.pid && self.class == other.class
        })
    }
}

pub(super) fn same_display(a: &str, b: &str) -> bool {
    a.strip_suffix(".0").unwrap_or(a) == b.strip_suffix(".0").unwrap_or(b)
}

impl Workspace {
    // Prefer the originating XID, then the closest ancestor owning a window.
    // A project title can disambiguate several windows owned by one process.
    fn score(&self, item: &Candidate) -> Option<(bool, usize, bool)> {
        let class = item.class.to_ascii_lowercase();
        let editor = matches!(
            class.trim_end_matches('\0').rsplit('\0').next(),
            Some("code" | "code-oss" | "codium" | "cursor" | "code-insiders")
        );
        let terminal = [
            "term",
            "konsole",
            "kitty",
            "alacritty",
            "tilix",
            "ghostty",
            "guake",
            "yakuake",
            "tabby",
        ]
        .iter()
        .any(|s| class.contains(s));
        let direct = self.window == Some(item.id);
        let allowed = match self.target.as_deref() {
            Some("vscode") => editor,
            Some("terminal") => terminal,
            _ => editor || terminal || direct,
        };
        if !allowed {
            return None;
        }
        let rank = item
            .pid
            .filter(|pid| *pid > 1)
            .and_then(|pid| self.ancestors.iter().position(|&parent| parent == pid))
            .map_or(0, |index| self.ancestors.len() - index);
        let project = self.folder.as_ref().is_some_and(|folder| {
            !folder.is_empty() && item.title.to_lowercase().contains(&folder.to_lowercase())
        });
        (direct || rank > 0 || project).then_some((direct, rank, project))
    }

    pub fn select(&self, candidates: impl IntoIterator<Item = Candidate>) -> Option<Candidate> {
        let mut best = None;
        let mut selected = None;
        for item in candidates {
            let Some(score) = self.score(&item) else {
                continue;
            };
            if score.0 {
                return Some(item);
            }
            if Some(score) > best {
                best = Some(score);
                selected = Some(item);
            } else if Some(score) == best {
                selected = None;
            }
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: u32, pid: u32, class: &str, title: &str) -> Candidate {
        Candidate {
            id,
            pid: Some(pid),
            class: class.into(),
            title: title.into(),
        }
    }

    #[test]
    fn persistent_card_checks_identity_not_title() {
        assert!(same_display(":0", ":0.0"));
        assert!(!same_display(":1", ":0.0"));
        let original = candidate(1, 20, "kitty", "build");
        assert!(original.still_open(Some(&candidate(1, 20, "kitty", "done"))));
        assert!(!original.still_open(None));
        assert!(!original.still_open(Some(&candidate(1, 21, "kitty", "build"))));
        assert!(!original.still_open(Some(&candidate(1, 20, "code", "build"))));
    }

    #[test]
    fn origin_beats_title_and_respects_target() {
        let mut ws = Workspace {
            window: Some(3),
            ancestors: vec![10, 20],
            folder: Some("demo".into()),
            target: None,
        };
        let windows = || {
            [
                candidate(1, 20, "code\0Code\0", "Demo - Visual Studio Code"),
                candidate(2, 10, "kitty", "shell"),
                candidate(3, 30, "konsole", "shell"),
            ]
        };
        assert_eq!(ws.select(windows()).unwrap().id, 3);
        ws.target = Some("vscode".into());
        assert_eq!(ws.select(windows()).unwrap().id, 1);
        ws.window = Some(999);
        ws.target = None;
        assert_eq!(ws.select(windows()).unwrap().id, 2);
        ws.ancestors.clear();
        assert_eq!(ws.select(windows()).unwrap().id, 1);
        ws.target = Some("terminal".into());
        assert!(ws.select(windows()).is_none());
    }

    #[test]
    fn shared_pid_needs_unique_best_match() {
        let mut ws = Workspace {
            ancestors: vec![20],
            folder: Some("demo".into()),
            ..Workspace::default()
        };
        let shell = |id, title| candidate(id, 20, "gnome-terminal", title);
        assert!(ws.select([shell(1, "a"), shell(2, "b")]).is_none());
        assert_eq!(ws.select([shell(1, "a"), shell(2, "Demo")]).unwrap().id, 2);
        ws.ancestors.clear();
        assert!(ws.select([shell(1, "demo"), shell(2, "demo")]).is_none());
        assert!(ws.select([candidate(3, 20, "Firefox", "demo")]).is_none());
    }
}
