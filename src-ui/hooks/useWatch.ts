import { useState, useCallback, useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { startWatch, stopWatch, type WatchUpdate } from '@/lib/desktop';
import type { WatchPayload } from '@/lib/types';

export function useWatch() {
  const [options,setOptions] = useState<WatchPayload>({sources:'all',intervalMs:1000,geminiQuietMs:3000,claudeQuietMs:60000});
  const [running, setRunning] = useState(false);
  const [logs, setLogs] = useState<string[]>([]);
  const pending = useRef(false);

  const appendLog = useCallback((line: string) => {
    const ts = new Date().toLocaleTimeString('en-GB', { hour12: false });
    setLogs((previous) => [...previous, `[${ts}] ${line}`].slice(-500));
  }, []);

  const apply = useCallback((status: WatchUpdate) => {
    setRunning(status.running);
    if (status.lines.length) {
      const ts = new Date().toLocaleTimeString('en-GB', { hour12: false });
      setLogs((previous) => [...previous, ...status.lines.map((line) => line.startsWith('[') && /^\[\d{4}-/.test(line) ? line : `[${ts}] ${line}`)].slice(-500));
    }
  }, []);

  useEffect(() => {
    const subscription = listen<WatchUpdate>('desktop-watch-status', ({ payload }) => apply(payload));
    return () => { void subscription.then((unlisten) => unlisten()).catch(() => {}); };
  }, [apply]);

  const start = useCallback(async () => {
    if (pending.current) return;
    pending.current = true;
    try {
      apply(await startWatch(options));
    } catch (error) {
      appendLog(`[watch] failed to start: ${error}`);
    } finally {
      pending.current = false;
    }
  }, [appendLog, apply, options]);

  const stop = useCallback(async () => {
    if (pending.current) return;
    pending.current = true;
    try {
      apply(await stopWatch());
    } catch (error) {
      appendLog(`[watch] failed to stop: ${error}`);
    } finally {
      pending.current = false;
    }
  }, [appendLog, apply]);

  const clearLogs = useCallback(() => setLogs([]), []);
  return { running, options, setOptions, logs, start, stop, clearLogs, appendLog };
}
