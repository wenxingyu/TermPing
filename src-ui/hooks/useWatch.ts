import { useState, useCallback, useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { startWatch, stopWatch, withDeadline, type WatchUpdate } from '@/lib/desktop';
import type { WatchPayload } from '@/lib/types';

export function useWatch() {
  const [options,setOptions] = useState<WatchPayload>({sources:'all',intervalMs:1000,geminiQuietMs:3000,claudeQuietMs:60000});
  const [enabled, setEnabled] = useState(false);
  const [stale, setStale] = useState(false);
  const [heartbeat, setHeartbeat] = useState(0);
  const [running, setRunning] = useState(false);
  const [logs, setLogs] = useState<string[]>([]);
  const pending = useRef(false);
  const revision = useRef(0);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  const appendLog = useCallback((line: string) => {
    const ts = new Date().toLocaleTimeString('en-GB', { hour12: false });
    setLogs((previous) => [...previous, `[${ts}] ${line}`].slice(-500));
  }, []);

  const apply = useCallback((status: WatchUpdate) => {
    if (status.revision < revision.current) return;
    if (status.revision > revision.current) {
      setFailed(false);
      setStale(false);
      setHeartbeat(status.revision);
    }
    setEnabled(status.enabled);
    revision.current = status.revision;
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

  // Only a new registration or stop advances the revision. Log events do not
  // extend the 12-second daemon lease.
  useEffect(() => {
    if (!enabled) return;
    const timer = window.setTimeout(() => setStale(true), 12000);
    return () => window.clearTimeout(timer);
  }, [enabled, heartbeat]);

  const start = useCallback(async (initialize = false) => {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setFailed(false);
    try {
      const status = await withDeadline(startWatch(options, initialize), 15000);
      if (status.options) setOptions(status.options);
      apply(status);
    } catch (error) {
      setFailed(true);
      appendLog(`[watch] failed to start: ${error}`);
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }, [appendLog, apply, options]);

  const stop = useCallback(async () => {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setFailed(false);
    try {
      apply(await withDeadline(stopWatch(), 8000));
    } catch (error) {
      setFailed(true);
      appendLog(`[watch] failed to stop: ${error}`);
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }, [appendLog, apply]);

  const clearLogs = useCallback(() => setLogs([]), []);
  return { enabled, running, busy, failed, stale, options, setOptions, logs, start, stop, clearLogs, appendLog };
}
