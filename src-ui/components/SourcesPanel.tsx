import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CHANNELS, SOURCES, type AppConfig, type SourceKey } from '@/lib/types';
import Panel from './ui/Panel';
import Switch from './ui/Switch';
import SourceLogo from './ui/SourceLogo';
import Dialog from './ui/Dialog';

interface Props {
  config: AppConfig;
  onUpdate: (fn: (c: AppConfig) => AppConfig) => void;
}

export default function SourcesPanel({ config, onUpdate }: Props) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState<SourceKey>();
  const tool = SOURCES.find((src) => src.key === editing);
  const item = editing && config.sources[editing];
  type Settings = AppConfig['sources'][string];
  function change(key: SourceKey, patch: (s: Settings) => Partial<Settings>) {
    onUpdate((c) => ({ ...c, sources: { ...c.sources, [key]: { ...c.sources[key], ...patch(c.sources[key]) } } }));
  }

  return (
    <Panel title={t('section.sources.title')} subtitle={t('section.sources.sub')}>
      <div className="table-wrap source-list">
        <table>
          <thead>
            <tr>
              {['source', 'threshold', 'delivery', 'enabled', 'action'].map((k) => (
                <th key={k}>{t('overview.' + k)}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {SOURCES.map((src) => {
              const s = config.sources[src.key];
              if (!s) return null;
              const channels = CHANNELS.filter((c) => s.channels[c.key] && config.channels[c.key]?.enabled);
              return (
                <tr key={src.key}>
                  <td>
                    <div className="flex gap-2 items-center">
                      <SourceLogo source={src} />
                      {t(src.titleKey)}
                    </div>
                  </td>
                  <td>{t('overview.minutes', { count: s.minDurationMinutes })}</td>
                  <td>
                    <div className="tags">
                      {channels.map((c) => (
                        <span key={c.key}>{t(c.titleKey)}</span>
                      ))}
                      {!channels.length && '—'}
                    </div>
                  </td>
                  <td>
                    <Switch
                      label={t(src.titleKey)}
                      checked={s.enabled}
                      onChange={() => change(src.key, (v) => ({ enabled: !v.enabled }))}
                    />
                  </td>
                  <td>
                    <button className="link" onClick={() => setEditing(src.key)}>
                      {t('overview.configure')}
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {editing && item && tool && (
        <Dialog title={t(tool.titleKey)} close={() => setEditing(undefined)}>
          <h2 className="flex gap-2 items-center">
            <SourceLogo source={tool} />
            {t(tool.titleKey)}
          </h2>
          <p className="note">{t(tool.descKey)}</p>
          <label className="setting-row">
            {t('sources.threshold')}
            <input
              className="ml-auto w-24"
              type="number"
              min={0}
              step={1}
              value={item.minDurationMinutes}
              onChange={(e) => {
                const value = Math.max(0, Number(e.target.value));
                change(editing, () => ({ minDurationMinutes: value }));
              }}
            />
          </label>
          {editing === 'claude' && (
            <div className="setting-row">
              <div className="flex-1">
                {t('sources.claude.onlyInteractive')}
                <small>{t('sources.claude.onlyInteractive.desc')}</small>
              </div>
              <Switch
                label={t('sources.claude.onlyInteractive')}
                checked={item.onlyInteractive !== false}
                disabled={!item.enabled}
                onChange={() => change(editing, (s) => ({ onlyInteractive: s.onlyInteractive === false }))}
              />
            </div>
          )}
          {CHANNELS.map((ch) => {
            const enabled = config.channels[ch.key]?.enabled;
            return (
              <div key={ch.key} className="setting-row">
                <span className="flex-1">{t(ch.titleKey)}</span>
                {!enabled && <small>{t('overview.off')}</small>}
                <Switch
                  label={t(ch.titleKey)}
                  checked={!!item.channels[ch.key]}
                  disabled={!item.enabled || (editing !== 'zcode' && !enabled)}
                  onChange={() =>
                    change(editing, (s) => ({ channels: { ...s.channels, [ch.key]: !s.channels[ch.key] } }))
                  }
                />
              </div>
            );
          })}
          <div className="actions">
            <button className="btn primary" onClick={() => setEditing(undefined)}>
              {t('overview.done')}
            </button>
          </div>
        </Dialog>
      )}
    </Panel>
  );
}
