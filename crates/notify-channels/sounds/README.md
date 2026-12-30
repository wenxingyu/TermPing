# TermPing notification audio

The 66 Chinese recordings use six Doubao 3.0 voices. Each voice has the same
11 filenames below. Xiaohe is in this directory. Other voices use a subdirectory
named after the `channels.sound.voice` setting. The 24 kHz mono PCM16 WAVs have a
44-byte header, leading silence, speech and a closing chord. Claude recordings
start with 500 ms of silence. Playback can adjust this to 260 or 700 ms via
`channels.sound.claudeLeadMs`. Recordings for other tools have 260 ms of
added silence.

| Setting | Voice | Doubao voice ID |
| --- | --- | --- |
| `xiaohe` (default) | 小何 | `multi_female_xiaohe_taiwan_v3_uranus_bigtts` |
| `xiaotian` | 小天 | `multi_male_taocheng_v3_uranus_bigtts` |
| `jitangmei` | 鸡汤妹妹 | `multi_female_jitangmei_v3_uranus_bigtts` |
| `chunribu` | 春日部姐姐 | `multi_female_chunribu_v3_uranus_bigtts` |
| `mengzai` | 亮嗓萌仔 | `multi_male_liangsangmengzai_v3_uranus_bigtts` |
| `yunzhou` | 云舟 | `multi_male_m191_v3_uranus_bigtts` |

| File | Speech |
| --- | --- |
| `claude-done.wav` | Claude，已完成。 |
| `claude-confirm.wav` | Claude，需要确认。 |
| `codex-done.wav` | Codex，已完成。 |
| `codex-confirm.wav` | Codex，需要确认。 |
| `gemini-done.wav` | Gemini，已完成。 |
| `opencode-done.wav` | OpenCode，已完成。 |
| `zcode-done.wav` | Z Code，已完成。 |
| `deepseek-done.wav` | DeepSeek，已完成。 |
| `grok-done.wav` | Grok，已完成。 |
| `antigravity-done.wav` | Anti Gravity，已完成。 |
| `herdr-done.wav` | Herder，已完成。 |

The closing chord is adapted from KDE Ocean's
[dialog-information.oga](https://github.com/KDE/ocean-sound-theme/blob/0fb809c1857300f8088d8c960fcfc13857f28819/ocean/stereo/dialog-information.oga)
by Guilherme Marçal Silva, © 2023. The original and adapted chord are licensed
under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The sound was converted to mono PCM, trimmed, level-adjusted, faded out and
appended to the spoken notifications.
