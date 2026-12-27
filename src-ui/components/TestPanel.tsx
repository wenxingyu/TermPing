import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { checkTelegram, notifyTest } from '@/lib/desktop';
import { sendNativeDesktopNotification } from '@/lib/native-notification';
import Panel from './ui/Panel';

export default function TestPanel({ flush, sent }: { flush: () => Promise<unknown>; sent: () => void }) {
  const { t } = useTranslation();
  const [source, setSource] = useState('claude');
  const [duration, setDuration] = useState(10);
  const [task, setTask] = useState(t('test.defaultTask'));
  const [log, setLog] = useState('');
  const [sending, setSending] = useState(false);

  const handleSend = async () => {
    setSending(true);
    setLog(t('log.testing'));
    try {
      if (!(await flush())) {
        setLog(t('overview.saveError'));
        return;
      }
      const result = await notifyTest(source, task, duration);
      sent();
      const allowed = !result.nativeDesktop || (await sendNativeDesktopNotification(result.nativeDesktop));
      setLog(allowed ? result.output || 'Done' : `${result.output}\n${t('test.desktopPermissionDenied')}`);
    } catch (error) {
      setLog(`Error: ${error}`);
    } finally {
      setSending(false);
    }
  };

  const handleCheckTelegram = async () => {
    setSending(true);
    setLog(t('test.telegramChecking'));
    try {
      if (!(await flush())) {
        setLog(t('overview.saveError'));
        return;
      }
      setLog(JSON.stringify(await checkTelegram(), null, 2));
    } catch (error) {
      setLog(`Error: ${error}`);
    } finally {
      setSending(false);
    }
  };

  return (
    <Panel title={t('section.test.title')} titleId="notification-test" subtitle={t('section.test.sub')}>
      <div className="test-form">
        <label htmlFor="test-source" className="text-sm">
          {t('test.source')}
        </label>
        <select
          id="test-source"
          value={source}
          onChange={(e) => setSource(e.target.value)}
          className="px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm"
        >
          <option value="claude">Claude</option>
          <option value="codex">Codex</option>
          <option value="opencode">OpenCode</option>
          <option value="gemini">Gemini</option>
          <option value="zcode">ZCode</option>
          <option value="deepseek">DeepSeek Harness</option>
          <option value="grok">{t('source.grok')}</option>
          <option value="antigravity">{t('source.antigravity')}</option>
        </select>

        <label htmlFor="test-duration" className="text-sm">
          {t('test.duration')}
        </label>
        <input
          type="number"
          min={0}
          step={1}
          id="test-duration"
          value={duration}
          onChange={(e) => setDuration(Number(e.target.value))}
          className="w-20 px-2 py-1.5 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm"
        />

        <label htmlFor="test-task" className="text-sm">
          {t('test.message')}
        </label>
        <input
          type="text"
          id="test-task"
          value={task}
          onChange={(e) => setTask(e.target.value)}
          className="flex-1 min-w-[200px] px-2.5 py-2 rounded-xl border border-white/[0.16] bg-[rgba(6,10,24,0.55)] text-[var(--text)] outline-none text-sm"
        />

        <div className="actions">
          <button
            onClick={handleSend}
            disabled={sending}
            className="px-3 py-2 rounded-xl border border-white/[0.14] bg-gradient-to-br from-accent to-accent2 text-white text-sm cursor-pointer disabled:opacity-50"
          >
            {t('btn.send')}
          </button>
          <button
            type="button"
            onClick={handleCheckTelegram}
            disabled={sending}
            title={t('test.telegramCheckHint')}
            className="px-3 py-2 rounded-xl border border-white/[0.14] text-sm disabled:opacity-50"
          >
            {t('test.telegramCheck')}
          </button>
        </div>
      </div>
      <pre className="mt-2.5 p-2.5 bg-black/25 border border-white/[0.10] rounded-xl max-h-[220px] overflow-auto text-xs leading-relaxed whitespace-pre-wrap break-all">
        {log || ' '}
      </pre>
    </Panel>
  );
}
