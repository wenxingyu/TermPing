import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { type AppConfig, SOURCES, VOICE_IDS } from '@/lib/types';
import { desktopInvoke, DesktopError, withDeadline } from '@/lib/desktop';
import Panel from './ui/Panel';

interface Props {
  config: AppConfig;
  onUpdate: (fn: (c: AppConfig) => AppConfig) => void;
  onFlush: () => Promise<AppConfig | null>;
}

export default function SoundPanel({ config, onUpdate, onFlush }: Props) {
  const { t } = useTranslation();
  const sound = config.channels.sound;
  const tone = sound.tone === 'drop' ? 'drop' : 'glass';
  const useVoices = sound.tts && !sound.useCustom && !config.ui.language?.toLowerCase().startsWith('en');
  const voice = VOICE_IDS.find(id => id === sound.voice) ?? 'xiaohe';
  const lead = sound.claudeLeadMs === 260 || sound.claudeLeadMs === 700 ? sound.claudeLeadMs : 500;
  const [sample, setSample] = useState('claude-done');
  const samples = [
    ['claude-done', 'Claude'], ['codex-done', 'Codex'],
    ['claude-confirm', 'Claude'], ['codex-confirm', 'Codex'],
    ...SOURCES.filter(({ key }) => key !== 'claude' && key !== 'codex')
      .map(({ key, titleKey }) => [key + '-done', t(titleKey)]),
    ['herdr-done', 'Herdr'],
  ];
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState('');
  function updateSound(patch: Partial<AppConfig['channels']['sound']>) {
    setStatus('');
    onUpdate(c => ({
      ...c, channels: { ...c.channels, sound: { ...c.channels.sound, ...patch } },
    }));
  }

  async function play(previewTone: boolean) {
    if (busy) return;
    setBusy(true);
    setStatus('playing');
    try {
      if (!previewTone && !await withDeadline(onFlush(), 5000)) {
        setStatus('saveFailed');
        return;
      }
      const result = await withDeadline(
        desktopInvoke<string>('desktop_sound_test', { preview: previewTone ? tone : useVoices ? `voice:${sample}` : null }),
        previewTone || useVoices ? 10000 : 26000,
      );
      setStatus(result);
    } catch (error) {
      setStatus(error instanceof DesktopError && error.code === 'TIMEOUT' ? 'timeout' : 'failed');
    } finally {
      setBusy(false);
    }
  }

  const checkboxClass = 'check-toggle mt-0.5';

  return (
    <Panel title={t('section.sound.title')} subtitle={t('section.sound.sub')}>
      <div className="space-y-3">
        {/* TTS Toggle */}
        <label className="flex items-start gap-3 cursor-pointer">
          <input
            type="checkbox"
            checked={sound.tts}
            onChange={() => updateSound({ tts: !sound.tts })}
            className={checkboxClass}
          />
          <span className="text-sm leading-relaxed">{t('advanced.soundTts')}</span>
        </label>
        <div className="text-xs text-muted">{t('advanced.soundTtsHint')}</div>

        {useVoices && (
          <fieldset disabled={busy} className="space-y-3">
            <legend className="text-sm font-medium">{t('voice.title')}</legend>
            <div className="grid grid-cols-3 gap-2">
              {VOICE_IDS.map((id) => (
                <label
                  key={id}
                  className={`flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 ${voice === id
                    ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                    : 'border-[var(--border)] hover:border-[var(--accent)]'}`}
                >
                  <input
                    type="radio"
                    name="voice"
                    value={id}
                    checked={voice === id}
                    onChange={() => updateSound({ voice: id })}
                  />
                  <span className="text-sm">
                    {t('voice.' + id)}
                    <span className="block text-xs text-muted">{t('voice.' + id + '.style')}</span>
                  </span>
                </label>
              ))}
            </div>
            <div className="flex flex-wrap items-end gap-2">
              <label className="flex flex-1 flex-col gap-1 text-xs text-muted">
                {t('voice.sample')}
                <select value={sample} onChange={(e) => { setSample(e.target.value); setStatus(''); }}>
                  {samples.map(([id, name]) => (
                    <option key={id} value={id}>
                      {name} · {t(id.endsWith('-confirm') ? 'advanced.lifetime.confirm' : 'advanced.lifetime.complete')}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-1 text-xs text-muted">
                {t('voice.lead')}
                <select value={lead} onChange={(e) => updateSound({ claudeLeadMs: Number(e.target.value) })}>
                  {[260, 500, 700].map((ms) => <option key={ms} value={ms}>{t('voice.ms', { ms })}</option>)}
                </select>
              </label>
              <button type="button" className="btn primary" onClick={() => void play(false)}>
                {t('voice.listen')}
              </button>
            </div>
          </fieldset>
        )}

        {!sound.useCustom && (
          <div className="flex items-center gap-3">
            <label className="text-sm">
              {t('advanced.tone')}
              <select
                className="ml-3 rounded-lg border border-white/20 bg-transparent px-3 py-2"
                value={tone}
                onChange={(e) => {
                  const value = e.target.value === 'drop' ? 'drop' : 'glass';
                  updateSound({ tone: value });
                }}
              >
                <option value="glass">{t('advanced.glass')}</option>
                <option value="drop">{t('advanced.drop')}</option>
              </select>
            </label>
            <button
              type="button"
              className="text-sm text-accent cursor-pointer disabled:opacity-50"
              disabled={busy}
              onClick={() => void play(true)}
            >
              {t('advanced.previewTone')}
            </button>
          </div>
        )}

        {/* Custom Sound Toggle */}
        <label className="flex items-start gap-3 cursor-pointer">
          <input
            type="checkbox"
            checked={sound.useCustom}
            onChange={() => updateSound({ useCustom: !sound.useCustom })}
            className={checkboxClass}
          />
          <span className="text-sm leading-relaxed">{t('advanced.soundCustom')}</span>
        </label>

        {/* Custom Path */}
        {sound.useCustom && (
          <div className="space-y-2">
            <div className="flex items-center gap-2.5">
              <label className="text-sm text-[rgba(234,240,255,0.82)]">{t('advanced.soundCustomPath')}</label>
              <input
                type="text"
                value={sound.customPath}
                placeholder={t('advanced.soundCustomPlaceholder')}
                onChange={(e) =>
                  onUpdate((c) => ({
                    ...c,
                    channels: {
                      ...c.channels,
                      sound: { ...c.channels.sound, customPath: e.target.value },
                    },
                  }))
                }
                className="flex-1 min-w-0 px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm focus:border-[rgba(110,123,255,0.60)] focus:shadow-[0_0_0_4px_rgba(110,123,255,0.18)]"
              />
            </div>
            <div className="text-xs text-muted">{t('advanced.soundCustomHint')}</div>
          </div>
        )}

        {!useVoices && (
          <button
            type="button"
            disabled={busy}
            onClick={() => void play(false)}
            className="px-3 py-2 rounded-xl border border-white/[0.14] bg-gradient-to-br from-accent to-accent2 text-white text-sm cursor-pointer"
          >
            {t('btn.soundTest')}
          </button>
        )}
        {status && (
          <p role="status" className="text-xs leading-relaxed text-muted">
            {t('soundStatus.' + status)}
          </p>
        )}
      </div>
    </Panel>
  );
}
