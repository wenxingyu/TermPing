use notify_config::Environment;
use notify_types::X11Origin;

fn parent(stat: &str) -> Option<u32> {
    // /proc/PID/stat: comm may contain spaces and closing parentheses.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

pub(super) fn capture(env: &Environment) -> Option<X11Origin> {
    let display = env.nonempty("DISPLAY")?.to_owned();
    let window = env.nonempty("WINDOWID").and_then(|raw| {
        match raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => raw.parse().ok(),
        }
        .filter(|id| *id != 0)
    });
    let mut ancestors = Vec::new();
    let mut pid = std::process::id();
    for _ in 0..24 {
        let Some(ppid) = std::fs::read(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|bytes| parent(&String::from_utf8_lossy(&bytes)))
        else {
            break;
        };
        if ppid <= 1 || ancestors.contains(&ppid) {
            break;
        }
        ancestors.push(ppid);
        pid = ppid;
    }
    Some(X11Origin {
        display,
        window,
        ancestors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_types::{Event, EventKind, Origin, Task};

    #[test]
    fn hook_origin_survives_queue_but_is_not_exported() {
        assert_eq!(parent("123 (shell ) worker) S 456 0"), Some(456));
        assert_eq!(parent("invalid"), None);
        assert!(capture(&Environment::default()).is_none());
        for (raw, expected) in [
            ("0x2a", Some(42)),
            ("42", Some(42)),
            ("0", None),
            ("oops", None),
        ] {
            let env = Environment::new([
                ("DISPLAY".into(), ":0".into()),
                ("WINDOWID".into(), raw.into()),
            ]);
            let mut event = Event::new(
                "claude",
                "session",
                Origin::Hook,
                EventKind::TaskCompleted(Task::default()),
            );
            event.x11_origin = capture(&env);
            let job = notify_daemon::Job::new(event, false, false, 0);
            let queued: notify_daemon::Job =
                serde_json::from_slice(&serde_json::to_vec(&job).unwrap()).unwrap();
            let note = notify_core::Session::default()
                .apply(&queued.event)
                .unwrap();
            assert_eq!(note.x11_origin, job.event.x11_origin);
            assert_eq!(note.x11_origin.as_ref().unwrap().window, expected);
            assert!(serde_json::to_value(note)
                .unwrap()
                .get("x11_origin")
                .is_none());
        }
    }
}
