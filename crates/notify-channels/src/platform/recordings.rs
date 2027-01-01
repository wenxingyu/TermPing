use notify_types::NotificationKind;
use std::borrow::Cow;

struct Recording {
    source: &'static str,
    kind: NotificationKind,
    name: &'static str,
    wav: &'static [u8],
}

struct Voice {
    id: &'static str,
    clips: &'static [Recording],
}

macro_rules! recording {
    ($dir:literal, $source:literal, $kind:ident, $suffix:literal) => {
        Recording {
            source: $source,
            kind: NotificationKind::$kind,
            name: concat!($dir, $source, $suffix),
            wav: include_bytes!(concat!("../../sounds/", $dir, $source, $suffix, ".wav")),
        }
    };
}

// Keep the same seventeen recordings in each voice. A missing file fails the build.
macro_rules! voice {
    ($id:literal, $dir:literal) => {
        Voice {
            id: $id,
            clips: &[
                recording!($dir, "claude", Complete, "-done"),
                recording!($dir, "codex", Complete, "-done"),
                recording!($dir, "gemini", Complete, "-done"),
                recording!($dir, "opencode", Complete, "-done"),
                recording!($dir, "zcode", Complete, "-done"),
                recording!($dir, "deepseek", Complete, "-done"),
                recording!($dir, "grok", Complete, "-done"),
                recording!($dir, "antigravity", Complete, "-done"),
                recording!($dir, "herdr", Complete, "-done"),
                recording!($dir, "claude", Confirm, "-confirm"),
                recording!($dir, "codex", Confirm, "-confirm"),
                recording!($dir, "gemini", Confirm, "-confirm"),
                recording!($dir, "zcode", Confirm, "-confirm"),
                recording!($dir, "opencode", Confirm, "-confirm"),
                recording!($dir, "deepseek", Confirm, "-confirm"),
                recording!($dir, "grok", Confirm, "-confirm"),
                recording!($dir, "antigravity", Confirm, "-confirm"),
            ],
        }
    };
}

const VOICES: &[Voice] = &[
    voice!("xiaohe", ""),
    voice!("xiaotian", "xiaotian/"),
    voice!("jitangmei", "jitangmei/"),
    voice!("chunribu", "chunribu/"),
    voice!("mengzai", "mengzai/"),
    voice!("yunzhou", "yunzhou/"),
];

pub(super) fn recorded_voice(
    voice: &str,
    source: &str,
    kind: NotificationKind,
    english: bool,
) -> Option<&'static str> {
    if english {
        return None;
    }
    VOICES
        .iter()
        .find(|v| v.id == voice)
        .unwrap_or(&VOICES[0])
        .clips
        .iter()
        .find(|clip| clip.source == source && clip.kind == kind)
        .map(|clip| clip.name)
}

// Linux's helper accepts only the same built-in names as the main player.
pub(super) fn embedded_wav(name: &str, claude_lead_ms: u32) -> Option<Cow<'static, [u8]>> {
    match name {
        "glass" => return Some(Cow::Borrowed(include_bytes!("../../sounds/glass.wav"))),
        "drop" => return Some(Cow::Borrowed(include_bytes!("../../sounds/drop.wav"))),
        _ => {}
    }
    let clip = VOICES
        .iter()
        .flat_map(|v| v.clips)
        .find(|c| c.name == name)?;
    let (original_ms, target_ms) = match clip.source {
        "claude" if matches!(claude_lead_ms, 260 | 700) => (500, claude_lead_ms as usize),
        "codex" => (260, 500),
        "gemini" | "zcode" | "opencode" | "deepseek" | "grok" | "antigravity"
            if clip.kind == NotificationKind::Complete =>
        {
            (260, 500)
        }
        _ => return Some(Cow::Borrowed(clip.wav)),
    };
    // Mono 24 kHz PCM16 uses 48 bytes per millisecond.
    // Replace just the padding, leaving the speech and chord byte-identical.
    let audio = &clip.wav[44 + original_ms * 48..];
    let start = 44 + target_ms * 48;
    let mut wav = Vec::with_capacity(start + audio.len());
    wav.extend_from_slice(&clip.wav[..44]);
    wav.resize(start, 0);
    wav.extend_from_slice(audio);
    let size = wav.len() as u32;
    wav[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    wav[40..44].copy_from_slice(&(size - 44).to_le_bytes());
    Some(Cow::Owned(wav))
}

#[cfg(test)]
mod tests {
    use super::*;
    use NotificationKind::{Complete, Confirm, Error};

    fn check_format(wav: &[u8]) {
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[4..8], &((wav.len() - 8) as u32).to_le_bytes());
        assert_eq!(&wav[8..24], b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        assert_eq!(&wav[24..28], &24000u32.to_le_bytes());
        assert_eq!(&wav[34..40], b"\x10\0data");
        assert_eq!(&wav[40..44], &((wav.len() - 44) as u32).to_le_bytes());
    }

    #[test]
    fn all_voices_cover_the_same_events_and_share_one_chord() {
        let mut names = std::collections::HashSet::new();
        let mut chord = None;
        for voice in VOICES {
            for clip in voice.clips {
                let name = recorded_voice(voice.id, clip.source, clip.kind, false).unwrap();
                assert_eq!(name, clip.name);
                assert!(names.insert(name));
                assert_eq!(recorded_voice(voice.id, clip.source, clip.kind, true), None);
                check_format(clip.wav);
                let pcm = &clip.wav[44..];
                let lead = if clip.source == "claude"
                    || (clip.kind == Confirm && clip.source != "codex")
                {
                    500
                } else {
                    260
                };
                assert!(pcm[..lead * 48].iter().all(|&byte| byte == 0));
                let tail = &pcm[pcm.len() - 720 * 48..];
                assert!(tail.iter().any(|&byte| byte != 0));
                assert_eq!(*chord.get_or_insert(tail), tail);
            }
        }
        assert_eq!(names.len(), 102);
        for tone in ["glass", "drop"] {
            check_format(&embedded_wav(tone, 500).unwrap());
        }
        assert!(embedded_wav("unknown", 500).is_none());
    }

    #[test]
    fn invalid_voice_defaults_to_xiaohe_and_unrecorded_events_use_system_speech() {
        for source in [
            "claude",
            "codex",
            "gemini",
            "opencode",
            "zcode",
            "deepseek",
            "grok",
            "antigravity",
            "herdr",
        ] {
            assert_eq!(
                recorded_voice("unknown", source, Complete, false).unwrap(),
                format!("{source}-done")
            );
        }
        assert_eq!(
            recorded_voice("xiaotian", "claude", Confirm, false),
            Some("xiaotian/claude-confirm")
        );
        assert_eq!(
            recorded_voice("xiaohe", "codex", Confirm, false),
            Some("codex-confirm")
        );
        for (source, kind) in [
            ("claude", Error),
            ("codex", Error),
            ("herdr", Confirm),
            ("other", Complete),
            ("other", Confirm),
        ] {
            assert_eq!(recorded_voice("jitangmei", source, kind, false), None);
        }
    }

    #[test]
    fn playback_changes_only_leading_silence_and_only_claude_uses_the_setting() {
        for clip in VOICES.iter().flat_map(|v| v.clips) {
            for ms in [260, 500, 700, u32::MAX] {
                let wav = embedded_wav(clip.name, ms).unwrap();
                check_format(&wav);
                match clip.source {
                    "claude" if matches!(ms, 260 | 700) => {
                        let start = 44 + ms as usize * 48;
                        assert!(wav[44..start].iter().all(|&b| b == 0));
                        assert_eq!(&wav[start..], &clip.wav[44 + 500 * 48..]);
                    }
                    "claude" | "herdr" => assert_eq!(wav.as_ref(), clip.wav),
                    _ if clip.kind == Confirm && clip.source != "codex" => {
                        assert_eq!(wav.as_ref(), clip.wav)
                    }
                    _ => {
                        assert!(wav[44..44 + 500 * 48].iter().all(|&b| b == 0));
                        assert_eq!(wav.len(), clip.wav.len() + 240 * 48);
                        assert_eq!(&wav[44 + 240 * 48..], &clip.wav[44..]);
                    }
                }
            }
        }
    }
}
