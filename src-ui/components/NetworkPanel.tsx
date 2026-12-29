import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Activity, ArrowDownToLine, RefreshCw, Server, ShieldCheck } from 'lucide-react';
import { desktopInvoke, openProjectLink, withDeadline } from '@/lib/desktop';
import { RELEASES_URL } from '@/lib/update-check.mts';
import type { AppConfig } from '@/lib/types';
import type { useUpdateCheck } from '@/hooks/useUpdateCheck';
import Panel from './ui/Panel';
import Switch from './ui/Switch';
import GitHubLogo from './ui/GitHubLogo';

type Mode = NonNullable<AppConfig['ui']['updateProxyMode']>;
interface Props {
  config: AppConfig;
  update: (fn: (c: AppConfig) => AppConfig) => void;
  flush: () => Promise<AppConfig | null>;
  version: string;
  release: ReturnType<typeof useUpdateCheck>;
}

function validProxy(value: string) {
  try {
    const url = new URL(value);
    return /^https?:\/\/[^\s/?#@\\]+\/?$/i.test(value) && !!url.hostname && !url.username && !url.password;
  } catch { return false; }
}

export default function NetworkPanel({ config, update, flush, version, release }: Props) {
  const { t, i18n } = useTranslation();
  const { ui } = config;
  const { latest, lastChecked, phase, runUpdateCheck, installUpdate } = release;
  const [info, setInfo] = useState<{ environment: boolean; installable: boolean }>();
  const [draft, setDraft] = useState<{ mode: Mode; address: string }>();
  const [test, setTest] = useState<'testing' | 'failed' | number>();
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const original = ui.updateProxyMode ?? 'system';
  const address = draft?.address ?? ui.updateProxyUrl ?? '';
  const mode = draft?.mode ?? original;
  const settings = { updateProxyMode: mode, updateProxyUrl: mode === 'manual' ? address.trim() : '' };
  const dirty = original !== mode || (mode === 'manual' && settings.updateProxyUrl !== (ui.updateProxyUrl ?? ''));
  const invalid = mode === 'manual' && !validProxy(settings.updateProxyUrl);
  const checking = phase === 'checking' || phase === 'downloading' || phase === 'installing';
  const testing = test === 'testing';
  const failed = phase === 'error' || phase.endsWith('Failed');

  useEffect(() => {
    let active = true;
    void withDeadline(desktopInvoke<{ environment: boolean; installable: boolean }>('desktop_update_info'), 8000)
      .then(result => { if (active) setInfo(result); }).catch(() => {});
    return () => { active = false; };
  }, [lastChecked, testing, saved]);

  function change(next: Mode, value = address) {
    setDraft({ mode: next, address: value });
    setSaved(false);
    setTest(undefined);
  }

  async function saveProxy() {
    if (!dirty || invalid || saving) return;
    setSaving(true);
    update(c => ({ ...c, ui: { ...c.ui, ...settings } }));
    if (await flush()) {
      setDraft(undefined);
      setTest(undefined);
      setSaved(true);
    }
    setSaving(false);
  }

  async function testProxy() {
    setTest('testing');
    try {
      setTest(await withDeadline(desktopInvoke<number>('desktop_test_update_proxy', { settings }), 16000));
    } catch { setTest('failed'); }
  }

  return (
    <Panel title={t('nav.network')} subtitle={t('network.sub')}>
      <div className="network-settings space-y-4">
        <section className="surface-card p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3><Server size={18} />{t('network.proxy')}</h3>
            <span className="text-xs text-muted">
              {t('network.active')} · {t('network.' + (original === 'system' && info?.environment ? 'environment' : original))}
            </span>
          </div>
          <fieldset disabled={saving || testing} className="space-y-3 min-w-0">
            <legend className="sr-only">{t('network.proxy')}</legend>
            <div className="flex flex-wrap gap-2">
              {(['system', 'manual', 'direct'] as const).map(key => (
                <label key={key} className="proxy-option" data-selected={mode === key}>
                  <input type="radio" name="update-proxy" checked={mode === key} onChange={() => change(key)} />
                  {t('network.' + key)}
                </label>
              ))}
            </div>
            {mode === 'manual' && (
              <label className="block space-y-1">
                <span className="text-sm">{t('network.address')}</span>
                <input type="url" className="w-full" autoComplete="off" spellCheck={false}
                  placeholder="http://127.0.0.1:7890" value={address} aria-invalid={invalid && !!address}
                  onChange={e => change(mode, e.target.value)} />
              </label>
            )}
            <p className="text-xs text-muted" style={invalid && address ? { color: 'var(--red)' } : undefined}>
              {t('network.' + (mode === 'system' && info?.environment ? 'environmentHint' : mode + 'Hint'))}
            </p>
          </fieldset>
          <div className="flex flex-wrap items-center gap-3">
            <button type="button" className="btn" disabled={testing || invalid || saving} onClick={testProxy}>
              <Activity size={16} />{t(testing ? 'network.testing' : 'network.test')}
            </button>
            {dirty && <button type="button" className="btn primary" disabled={invalid || saving || testing}
              onClick={saveProxy}>{t('network.save')}</button>}
            <span role="status" className="text-sm" style={{ color: test === 'failed' ? 'var(--red)' : 'var(--green)' }}>
              {typeof test === 'number' ? t('network.success', { ms: test }) : test === 'failed'
                ? t('network.failure') : saved && !testing ? t('network.saved') : ''}
            </span>
          </div>
        </section>

        <section className="surface-card p-5 space-y-4" data-testid="update-check">
          <h3><ArrowDownToLine size={18} />{t('aboutProject.update.label')}</h3>
          <div className="surface-card-soft grid grid-cols-1 gap-3 sm:grid-cols-3 p-4">
            {[
              [t('aboutProject.update.currentVersion'), 'v' + version],
              [t('aboutProject.update.latestVersion'), latest ? 'v' + latest : '—'],
              [t('network.last'), lastChecked ? new Date(lastChecked).toLocaleString(i18n.language, { hour12: false }) : '—'],
            ].map(([label, value]) => (
              <div key={label}><div className="text-xs text-muted mb-1">{label}</div><strong>{value}</strong></div>
            ))}
          </div>
          {(['autoCheckUpdates', 'autoDownloadUpdates'] as const).map(key => {
            const manualOnly = key === 'autoDownloadUpdates' && info?.installable === false;
            return (
              <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3" key={key}>
                <div>
                  <div className="font-medium">{t('network.' + key)}</div>
                  <p className="text-xs text-muted mt-1">{t(manualOnly ? 'network.manualOnly' : 'network.' + key + 'Hint')}</p>
                </div>
                <Switch label={t('network.' + key)} disabled={manualOnly}
                  checked={!manualOnly && ui[key] !== false} onChange={() => {
                    update(c => ({ ...c, ui: { ...c.ui, [key]: c.ui[key] === false } }));
                    void flush();
                  }} />
              </div>
            );
          })}
          <div className="border-t border-[var(--border)] pt-4 space-y-3">
            <p role="status" className="text-sm flex items-center gap-2" style={{
              color: failed ? 'var(--red)' : ['ready', 'upToDate'].includes(phase) ? 'var(--green)' : 'var(--muted)',
            }}>
              {phase === 'ready' && <ShieldCheck size={17} />}
              {phase === 'idle' ? t('network.idle') : t('aboutProject.update.' + phase, { version: 'v' + latest })}
            </p>
            <div className="flex flex-wrap items-center gap-2">
              {phase === 'ready' && <button type="button" className="btn primary" onClick={installUpdate}>
                {t('aboutProject.update.install')}
              </button>}
              {phase === 'available' && info?.installable &&
                <button type="button" className="btn primary" disabled={dirty || saving} onClick={() => void runUpdateCheck(true)}>
                  <ArrowDownToLine size={16} />{t('network.download')}
                </button>}
              <button type="button" className={phase === 'ready' || phase === 'available' ? 'btn' : 'btn primary'}
                disabled={checking || dirty || saving} onClick={() => void runUpdateCheck()}>
                <RefreshCw size={15} className={phase === 'checking' ? 'animate-spin' : ''} />
                {t(phase === 'checking' ? 'aboutProject.update.checkingAction' : 'network.check')}
              </button>
              <button type="button" className="btn" onClick={() => void openProjectLink(RELEASES_URL)}>
                <GitHubLogo />{t('network.releases')}
              </button>
              {dirty && <span className="text-xs text-muted">{t('network.unsaved')}</span>}
            </div>
          </div>
        </section>
      </div>
    </Panel>
  );
}
