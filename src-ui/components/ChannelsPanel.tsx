import { useState } from 'react';
import { Settings2 } from 'lucide-react';
import Dialog from './ui/Dialog';
import ChannelIcon from './ui/ChannelIcon';
import SoundPanel from './SoundPanel';
import { useTranslation } from 'react-i18next';
import type { AppConfig, ChannelKey } from '@/lib/types';
import { CHANNELS } from '@/lib/types';
import Panel from './ui/Panel';
import Switch from './ui/Switch';

interface Props {
  config: AppConfig;
  onFlush: () => Promise<AppConfig | null>;
  navigate: (id: string) => void;
  onUpdate: (fn: (c: AppConfig) => AppConfig) => void;
}

export default function ChannelsPanel({ config, onUpdate, onFlush, navigate }: Props) {
  const { t } = useTranslation();
  const [key, setKey] = useState<ChannelKey>();

  const [saveFailed, setSaveFailed] = useState(false);
  const toggleChannel = (key: ChannelKey) => {
    onUpdate((c) => {
      const nextEnabled = !c.channels[key].enabled;
      const nextSources = Object.fromEntries(
        Object.entries(c.sources).map(([sourceKey, sourceConfig]) => [
          sourceKey,
          {
            ...sourceConfig,
            channels: {
              ...sourceConfig.channels,
              [key]: nextEnabled,
            },
          },
        ]),
      );

      return {
        ...c,
        channels: {
          ...c.channels,
          [key]: { ...c.channels[key], enabled: nextEnabled },
        },
        sources: nextSources,
      };
    });
  };

  const inputs = {
    webhook: ['urls', 'useFeishuCard'],
    telegram: ['botToken', 'chatId', 'proxyUrl'],
    email: ['host', 'port', 'user', 'pass', 'from', 'to', 'secure'],
    gotify: ['url', 'appToken'],
  } as const;
  const colors = {
    webhook: 'green',
    desktop: 'blue',
    telegram: 'blue',
    sound: 'purple',
    email: 'orange',
    gotify: 'purple',
  };
  const close = () => {
    setSaveFailed(false);
    setKey(undefined);
  };

  return (
    <Panel title={t('section.channels.title')} subtitle={t('section.channels.sub')}>
      <div className="channel-grid">
        {CHANNELS.map((ch) => {
          const enabled = config.channels[ch.key]?.enabled;
          return (
            <div key={ch.key} className="surface-card">
              <div className="setting-row">
                <div className={`tile ${colors[ch.key]}`}>
                  <ChannelIcon channel={ch.key} size={24} />
                </div>
                <div className="flex-1">
                  <h3>{t(ch.titleKey)}</h3>
                  <small>{t(ch.descKey)}</small>
                </div>
                <Switch label={t(ch.titleKey)} checked={enabled} onChange={() => toggleChannel(ch.key)} />
              </div>
              <div className="setting-row justify-between">
                <span className={enabled ? 'dot good' : 'dot'}>{t(enabled ? 'overview.on' : 'overview.off')}</span>
                <button
                  className="link"
                  onClick={() => (ch.key === 'desktop' ? navigate('system') : setKey(ch.key))}
                >
                  <Settings2 size={16} />
                  {t('overview.configure')}
                </button>
              </div>
            </div>
          );
        })}
      </div>
      {key && key !== 'desktop' && (
        <Dialog title={t('channel.' + key)} close={close}>
          {key === 'sound' ? (
            <SoundPanel config={config} onUpdate={onUpdate} onFlush={onFlush} />
          ) : (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                const patch: Record<string, unknown> = {};
                for (const name of inputs[key]) {
                  const input = e.currentTarget.elements.namedItem(name) as HTMLInputElement;
                  if (input.type === 'checkbox') {
                    if (input.checked !== input.defaultChecked) patch[name] = input.checked;
                  } else if (input.value !== input.defaultValue) {
                    patch[name] =
                      name === 'urls'
                        ? input.value
                            .split(/\r?\n/)
                            .map((v) => v.trim())
                            .filter(Boolean)
                        : name === 'port'
                          ? Number(input.value)
                          : input.value;
                  }
                }
                onUpdate((c) => ({ ...c, channels: { ...c.channels, [key]: { ...c.channels[key], ...patch } } }));
                if (await onFlush()) close();
                else setSaveFailed(true);
              }}
            >
              <h2>{t('channel.' + key)}</h2>
              <p className="note">{t('overview.credentials')}</p>
              {inputs[key].map((name) => {
                const value = (config.channels[key] as Record<string, unknown>)[name];
                return (
                  <label key={name} className="setting-row">
                    <span className="flex-1">{t('field.' + name)}</span>
                    {name === 'urls' ? (
                      <textarea rows={3} name={name} defaultValue={Array.isArray(value) ? value.join('\n') : ''} />
                    ) : name === 'secure' || name === 'useFeishuCard' ? (
                      <input name={name} type="checkbox" defaultChecked={!!value} />
                    ) : (
                      <input
                        type={
                          name === 'port'
                            ? 'number'
                            : ['pass', 'botToken', 'appToken'].includes(name)
                              ? 'password'
                              : 'text'
                        }
                        autoComplete="off"
                        min={1}
                        max={65535}
                        required={name === 'port'}
                        name={name}
                        defaultValue={String(value ?? '')}
                      />
                    )}
                  </label>
                );
              })}
              {saveFailed && (
                <p role="alert" className="failed">
                  {t('overview.saveError')}
                </p>
              )}
              <div className="actions">
                <button type="button" className="btn" onClick={close}>
                  {t('close.cancel')}
                </button>
                <button className="btn primary">{t('btn.save')}</button>
              </div>
            </form>
          )}
        </Dialog>
      )}
    </Panel>
  );
}
