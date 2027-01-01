import { useTranslation } from 'react-i18next';
import type { AppConfig } from '@/lib/types';
import { setDockHidden } from '@/lib/window';
import { useState } from 'react';
import { ask } from '@tauri-apps/plugin-dialog';
import { hookStatus } from '@/lib/desktop';
import Switch from './ui/Switch';
import WatchStatus, { type WatchState } from './WatchStatus';
import Panel from './ui/Panel';

interface Props {
  watch: WatchState;
  config: AppConfig;
  onUpdate: (fn: (c: AppConfig) => AppConfig) => void;
  autostartEnabled: boolean;
  autostartSupported: boolean;
  autostartBusy: boolean;
  autostartError: string;
  onAutostartChange: (enabled: boolean) => void | Promise<void>;
}

export default function AdvancedPanel({
  watch,
  config,
  onUpdate,
  autostartEnabled,
  autostartSupported,
  autostartBusy,
  autostartError,
  onAutostartChange,
}: Props) {
  const { t } = useTranslation();
  const [checkingHooks, setCheckingHooks] = useState(false);

  async function checkHooksBeforeStart() {
    if (checkingHooks) return false;
    setCheckingHooks(true);
    try {
      const status = await hookStatus();

      const uninstalled: string[] = [];
      if (status.claude && !status.claude.installed) uninstalled.push('Claude Code');
      if (status.codex && !status.codex.installed) uninstalled.push('Codex');
      if (status.gemini && !status.gemini.installed) uninstalled.push('Gemini CLI');

      if (uninstalled.length === 0) return true;

      const lang = config.ui.language || 'zh-CN';
      const isEn = lang.toLowerCase().startsWith('en');

      const title = isEn ? 'Hooks Not Configured' : 'Hooks 未配置';
      const messageText = isEn
        ? `${uninstalled.join(', ')} hooks are not installed.\n\nWatch mode may send inaccurate notifications (e.g., before task completion).\n\nRecommended: Install hooks for precise, event-driven notifications.\n\nContinue anyway?`
        : `${uninstalled.join('、')} 的 hooks 尚未安装。\n\nWatch 模式可能发送不准确的通知（例如任务未完成就提醒）。\n\n建议：安装 hooks 以获得精确的事件驱动通知。\n\n仍要继续吗？`;

      const confirmed = await ask(messageText, {
        title,
        kind: 'warning',
        okLabel: isEn ? 'Continue' : '继续',
        cancelLabel: isEn ? 'Cancel' : '取消',
      });

      return confirmed;
    } catch {
      return true; // Continue if check fails
    } finally {
      setCheckingHooks(false);
    }
  }

  async function handleWatchStart() {
    const shouldContinue = await checkHooksBeforeStart();
    if (!shouldContinue) return;

    await watch.start();
  }

  const checkboxClass = 'check-toggle mt-0.5';
  const autostartStatusLabel = autostartSupported
    ? autostartEnabled
      ? t('advanced.autostartStatusOn')
      : t('advanced.autostartStatusOff')
    : autostartError
      ? `${t('advanced.autostartStatusUnknown')} (${autostartError})`
      : t('advanced.autostartStatusUnsupported');

  return (
    <Panel title={t('section.advanced.title')} subtitle={t('section.advanced.sub')}>
      <div className="preferences space-y-4">
        <div className="surface-card-soft p-4 space-y-2">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <span className="text-sm">{t('ui.watchToggle')}</span>
            <div className="watch-toggle">
              <WatchStatus watch={watch} />
              <Switch
                label={t('ui.watchToggle')}
                checked={watch.enabled}
                disabled={watch.busy || checkingHooks}
                onChange={() => void (watch.enabled ? watch.stop() : handleWatchStart())}
              />
            </div>
          </div>
          <p className="text-xs text-muted leading-relaxed">{t('advanced.watchHint')}</p>
        </div>

        <div className="surface-card-soft p-4 space-y-2">
          <label className="flex items-start gap-3 cursor-pointer">
            <input
              type="checkbox"
              checked={config.ui.saveNotificationContent !== false}
              onChange={(event) => {
                const enabled = event.target.checked;
                onUpdate((c) => ({ ...c, ui: { ...c.ui, saveNotificationContent: enabled } }));
              }}
              className={checkboxClass}
            />
            <span className="text-sm leading-relaxed">{t('advanced.saveContent')}</span>
          </label>
          <p className="pl-[30px] text-xs text-muted leading-relaxed">{t('advanced.saveContentHint')}</p>
        </div>

        {/* Feishu card format */}
        <div className="surface-card-soft p-4">
          <label className="flex items-start gap-3 cursor-pointer">
            <input
              type="checkbox"
              checked={config.channels.webhook.useFeishuCard}
              onChange={() =>
                onUpdate((c) => ({
                  ...c,
                  channels: {
                    ...c.channels,
                    webhook: { ...c.channels.webhook, useFeishuCard: !c.channels.webhook.useFeishuCard },
                  },
                }))
              }
              className={checkboxClass}
            />
            <span className="text-sm leading-relaxed">{t('advanced.useFeishuCard')}</span>
          </label>
        </div>

        {/* Close behavior */}
        <div className="surface-card-soft p-4 space-y-4">
          <div className="space-y-2">
            <label className="block text-sm">{t('advanced.closeBehavior')}</label>
            <select
              value={config.ui.closeBehavior}
              onChange={(e) =>
                onUpdate((c) => ({
                  ...c,
                  ui: { ...c.ui, closeBehavior: e.target.value as 'ask' | 'tray' | 'exit' },
                }))
              }
              className="w-full max-w-[260px] px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm"
            >
              <option value="ask">{t('close.ask')}</option>
              <option value="tray">{t('close.tray')}</option>
              <option value="exit">{t('close.exit')}</option>
            </select>
          </div>

          <div className="space-y-2">
            <label className="flex items-start gap-3 cursor-pointer">
              <input
                type="checkbox"
                checked={autostartEnabled}
                disabled={autostartBusy || !autostartSupported}
                onChange={() => void onAutostartChange(!autostartEnabled)}
                className={checkboxClass}
              />
              <span className="text-sm leading-relaxed">{t('advanced.autostart')}</span>
            </label>
            <div className="pl-[30px] text-xs text-muted leading-relaxed">{t('advanced.autostartHint')}</div>
            <div className="pl-[30px] text-xs text-muted leading-relaxed">{autostartStatusLabel}</div>
          </div>

          <div className="space-y-2">
            <label className="flex items-start gap-3 cursor-pointer">
              <input
                type="checkbox"
                checked={config.ui.silentStart}
                onChange={() =>
                  onUpdate((c) => ({
                    ...c,
                    ui: { ...c.ui, silentStart: !c.ui.silentStart },
                  }))
                }
                className={checkboxClass}
              />
              <span className="text-sm leading-relaxed">{t('advanced.silentStart')}</span>
            </label>
            <div className="pl-[30px] text-xs text-muted leading-relaxed">{t('advanced.silentStartHint')}</div>
          </div>

          <div className="space-y-2">
            <label className="flex items-start gap-3 cursor-pointer">
              <input
                type="checkbox"
                checked={config.ui.showUserGuide !== false}
                aria-describedby="show-user-guide-hint"
                onChange={(event) => {
                  const showUserGuide = event.target.checked;
                  onUpdate((c) => ({ ...c, ui: { ...c.ui, showUserGuide } }));
                }}
                className={checkboxClass}
              />
              <span className="text-sm leading-relaxed">{t('advanced.showUserGuide')}</span>
            </label>
            <div id="show-user-guide-hint" className="pl-[30px] text-xs text-muted leading-relaxed">
              {t('advanced.showUserGuideHint')}
            </div>
          </div>

          {/Mac/i.test(navigator.userAgent) && <div className="space-y-2">
            <label className="flex items-start gap-3 cursor-pointer">
              <input
                type="checkbox"
                checked={config.ui.hideDockIcon}
                onChange={() =>
                  onUpdate((c) => {
                    const next = { ...c, ui: { ...c.ui, hideDockIcon: !c.ui.hideDockIcon } };
                    void setDockHidden(next.ui.hideDockIcon);
                    return next;
                  })
                }
                className={checkboxClass}
              />
              <span className="text-sm leading-relaxed">{t('advanced.hideDockIcon')}</span>
            </label>
            <div className="pl-[30px] text-xs text-muted leading-relaxed">
              {t('advanced.hideDockIconHint')}
            </div>
          </div>}
        </div>

        {/Windows|Linux/i.test(navigator.userAgent) && (
          <fieldset className="surface-card-soft p-4 space-y-3">
            <legend className="px-1 text-sm">{t('advanced.notificationLifetime')}</legend>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              {(['complete', 'confirm', 'error'] as const).map((kind) => {
                const duration = config.channels.desktop.autoDismissSeconds?.[kind] ?? 0;
                const seconds = Number.isInteger(duration) && duration >= 0 && duration <= 3600 ? duration : 0;
                const choices = Array.from(new Set([0, 5, 10, 15, 30, 60, seconds])).sort((a, b) => a - b);
                return (
                  <label key={kind} className="block space-y-2 text-sm">
                    <span>{t('advanced.lifetime.' + kind)}</span>
                    <select
                      className="w-full px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] text-sm"
                      value={seconds}
                      onChange={(event) => {
                        const value = Number(event.target.value);
                        onUpdate((c) => ({
                          ...c,
                          channels: {
                            ...c.channels,
                            desktop: {
                              ...c.channels.desktop,
                              autoDismissSeconds: { ...c.channels.desktop.autoDismissSeconds, [kind]: value },
                            },
                          },
                        }));
                      }}
                    >
                      {choices.map((n) => (
                        <option key={n} value={n}>
                          {n ? t('advanced.lifetime.seconds', { seconds: n }) : t('advanced.lifetime.keep')}
                        </option>
                      ))}
                    </select>
                  </label>
                );
              })}
            </div>
            <p className="text-xs text-muted leading-relaxed">{t(/Linux/i.test(navigator.userAgent) ? 'advanced.lifetime.linuxHint' : 'advanced.lifetime.hint')}</p>
          </fieldset>
        )}

        {/* Auto focus on notify */}
        <div className="surface-card-soft p-4 space-y-3">
          <label className="flex items-start gap-3 cursor-pointer">
            <input
              type="checkbox"
              checked={config.ui.autoFocusOnNotify}
              onChange={() =>
                onUpdate((c) => ({
                  ...c,
                  ui: { ...c.ui, autoFocusOnNotify: !c.ui.autoFocusOnNotify },
                }))
              }
              className={checkboxClass}
            />
            <span className="text-sm leading-relaxed">{t('advanced.autoFocus')}</span>
          </label>

          {/* Focus target (visible when autoFocus enabled) */}
          {config.ui.autoFocusOnNotify && (
            <>
              <div className="space-y-2">
                <label className="block text-sm">{t('advanced.focusTarget')}</label>
                <select
                  value={config.ui.focusTarget}
                  onChange={(e) =>
                    onUpdate((c) => ({
                      ...c,
                      ui: { ...c.ui, focusTarget: e.target.value as 'auto' | 'vscode' | 'terminal' },
                    }))
                  }
                  className="w-full max-w-[260px] px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm"
                >
                  <option value="auto">{t('focus.auto')}</option>
                  <option value="vscode">{t('focus.vscode')}</option>
                  <option value="terminal">{t('focus.terminal')}</option>
                </select>
              </div>
              <div className="text-xs text-muted leading-relaxed">{t('advanced.focusHint')}</div>

              {/* Force maximize */}
              <div className="space-y-2">
                <label className="flex items-start gap-3 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={config.ui.forceMaximizeOnFocus}
                    onChange={() =>
                      onUpdate((c) => ({
                        ...c,
                        ui: { ...c.ui, forceMaximizeOnFocus: !c.ui.forceMaximizeOnFocus },
                      }))
                    }
                    className={checkboxClass}
                  />
                  <span className="text-sm leading-relaxed">{t('advanced.forceMaximize')}</span>
                </label>
                <div className="pl-[30px] text-xs text-muted leading-relaxed">{t('advanced.forceMaximizeHint')}</div>
              </div>
            </>
          )}
        </div>

        <div className="text-xs text-muted leading-relaxed">{t('advanced.closeHint')}</div>
      </div>
    </Panel>
  );
}
