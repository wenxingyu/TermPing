import { useRef, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { message, ask } from '@tauri-apps/plugin-dialog';
import type { AppConfig } from '@/lib/types';
import { hookStatus, openTarget } from '@/lib/desktop';
import Panel from './ui/Panel';

type WatchState = ReturnType<typeof import('@/hooks/useWatch').useWatch>;

interface Props {
  config: AppConfig;
  onUpdate: (fn: (c: AppConfig) => AppConfig) => void;
  watch: WatchState;
}

export default function WatchPanel({ config, onUpdate, watch }: Props) {
  const { t } = useTranslation();
  const logRef = useRef<HTMLPreElement>(null);
  const [openingLog, setOpeningLog] = useState(false);
  const [checkingHooks, setCheckingHooks] = useState(false);
  const checkboxClass = 'check-toggle mt-0.5';
  const isEn = (config.ui.language || 'zh-CN').toLowerCase().startsWith('en');
  const timings = [
    ['intervalMs', 'watch.polling', 500, 86400000],
    ['claudeQuietMs', 'watch.claudeDebounce', 1000, 300000],
    ['geminiQuietMs', 'watch.debounce', 500, 300000],
  ] as const;

  useEffect(() => {
    if (logRef.current) {
      logRef.current.scrollTop = logRef.current.scrollHeight;
    }
  }, [watch.logs]);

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

  async function handleOpenWatchLog() {
    if (openingLog) return;
    setOpeningLog(true);
    try {
      const payload = await openTarget({ kind: 'watch_log' });
      if (payload.logReady) return;

      await message(t('watch.logNotReady'), {
        title: t('section.watch.title'),
        kind: 'info',
      });
    } catch (error) {
      const detail = error instanceof Error ? error.message : String(error);
      await message(`${t('watch.logOpenFailed')}\n${detail}`, {
        title: t('section.watch.title'),
        kind: 'error',
      });
    } finally {
      setOpeningLog(false);
    }
  }

  return (
    <Panel title={t('section.watch.title')} subtitle={t('section.watch.sub')}>
      <div className="grid grid-cols-2 gap-3">
        {/* Left: controls */}
        <div className="surface-card p-4 flex flex-col min-h-[320px]">
          <div className="tags">
            {['Claude', 'Codex', 'Gemini'].map((name) => (
              <span key={name}>{name}</span>
            ))}
          </div>
          <div className="watch-options">
            {timings.map(([key, label, min, max]) => (
              <label key={key}>
                {t(label)}
                <input
                  type="number"
                  min={min}
                  max={max}
                  step={100}
                  className="w-28"
                  defaultValue={watch.options[key]}
                  onBlur={(event) => {
                    const input = event.currentTarget;
                    const value = input.value
                      ? Math.min(max, Math.max(min, Math.round(input.valueAsNumber)))
                      : watch.options[key];
                    input.value = String(value);
                    watch.setOptions((previous) => ({ ...previous, [key]: value }));
                  }}
                />
              </label>
            ))}
            <div className="flex items-center gap-2.5">
              <label className="text-sm">{t('watch.logRetention')}</label>
              <input
                type="number"
                min={1}
                step={1}
                value={config.ui.watchLogRetentionDays}
                onChange={(e) =>
                  onUpdate((c) => ({
                    ...c,
                    ui: { ...c.ui, watchLogRetentionDays: Number(e.target.value) || 7 },
                  }))
                }
                className="w-28"
              />
            </div>
          </div>

          <p className="text-xs text-muted">
            {isEn
              ? 'Timing changes apply the next time you start watching in this session.'
              : '时间参数在本次运行中下次启动监听时生效。'}
          </p>
          <label className="mt-2.5 flex items-start gap-3 cursor-pointer">
            <input
              type="checkbox"
              checked={config.ui.confirmAlert.enabled}
              onChange={() =>
                onUpdate((c) => ({
                  ...c,
                  ui: {
                    ...c.ui,
                    confirmAlert: { ...c.ui.confirmAlert, enabled: !c.ui.confirmAlert.enabled },
                  },
                }))
              }
              className={checkboxClass}
            />
            <span className="text-sm leading-relaxed">{t('watch.confirmEnabled')}</span>
          </label>
          <div className="text-xs text-muted mt-1 leading-relaxed">{t('watch.confirmUsageHint')}</div>

          {/* Start/Stop buttons */}
          <div className="mt-3 flex items-center gap-2.5">
            <button
              onClick={handleWatchStart}
              disabled={watch.busy || watch.enabled || checkingHooks}
              className="px-3 py-2 rounded-xl border border-white/[0.14] bg-gradient-to-br from-accent to-accent2 text-white text-sm cursor-pointer disabled:opacity-50"
            >
              {checkingHooks ? (isEn ? 'Checking...' : '检查中...') : t('btn.watchStart')}
            </button>
            <button
              onClick={() => watch.stop()}
              disabled={watch.busy || !watch.enabled}
              className="px-3 py-2 rounded-xl border border-white/[0.14] text-sm cursor-pointer disabled:opacity-50"
              style={{
                background: 'linear-gradient(180deg, rgba(255,255,255,0.045), rgba(255,255,255,0.018))',
              }}
            >
              {t('btn.watchStop')}
            </button>
          </div>
          <details className="mt-4 text-xs text-muted leading-relaxed">
            <summary className="cursor-pointer">{isEn ? 'How Watch works' : '查看监听说明'}</summary>
            {config.ui.notificationMode === 'hooks' && <p className="mt-2">{t('watch.hooksModeHint')}</p>}
            <p className="mt-2">{t('watch.hint')}</p>
          </details>
        </div>

        {/* Right: logs */}
        <div className="surface-card p-4">
          <div className="flex items-center justify-between gap-2.5 mb-2.5">
            <div className="font-semibold tracking-[0.01em] text-sm">{t('watch.logs')}</div>
            <div className="flex items-center gap-2">
              <button
                onClick={handleOpenWatchLog}
                disabled={openingLog}
                className="px-2.5 py-1 rounded-[10px] border border-white/[0.14] text-xs cursor-pointer disabled:opacity-50"
                style={{
                  background: 'linear-gradient(180deg, rgba(255,255,255,0.045), rgba(255,255,255,0.018))',
                }}
              >
                {t('btn.openWatchLog')}
              </button>
              <button
                onClick={watch.clearLogs}
                className="px-2.5 py-1 rounded-[10px] border border-white/[0.14] text-xs cursor-pointer"
                style={{
                  background: 'linear-gradient(180deg, rgba(255,255,255,0.045), rgba(255,255,255,0.018))',
                }}
              >
                {isEn ? 'Clear' : '清空'}
              </button>
            </div>
          </div>
          <pre
            ref={logRef}
            className="m-0 p-2.5 bg-black/25 border border-white/[0.10] rounded-xl text-xs leading-relaxed overflow-auto whitespace-pre-wrap break-all"
            style={{ minHeight: '280px', maxHeight: '400px' }}
          >
            {watch.logs.length === 0 ? (
              <span className="text-muted">{isEn ? 'No logs yet' : '暂无日志'}</span>
            ) : (
              watch.logs.join('\n')
            )}
          </pre>
        </div>
      </div>
    </Panel>
  );
}
