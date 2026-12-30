# TermPing notification audio

The four Chinese recordings use Doubao Xiaohe 3.0 (小何 3.0). Each file contains
260 ms of added leading silence, speech and a closing chord. All bundled WAVs
are mono PCM16 at 24 kHz with a 44-byte header.

| File | Speech |
| --- | --- |
| `claude-done.wav` | Claude，已完成。 |
| `claude-confirm.wav` | Claude，需要确认。 |
| `codex-done.wav` | Codex，已完成。 |
| `codex-confirm.wav` | Codex，需要确认。 |

The closing chord is adapted from KDE Ocean's
[dialog-information.oga](https://github.com/KDE/ocean-sound-theme/blob/0fb809c1857300f8088d8c960fcfc13857f28819/ocean/stereo/dialog-information.oga)
by Guilherme Marçal Silva, © 2023. The original and adapted chord are licensed
under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The sound was converted to mono PCM, trimmed, level-adjusted, faded out and
appended to the spoken notifications.
