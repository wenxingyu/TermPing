import { useCallback, useEffect, useRef, useState } from 'react';
import { Channel } from '@tauri-apps/api/core';
import { desktopInvoke, withDeadline } from '@/lib/desktop';
import type { AppConfig } from '@/lib/types';

type Progress = { status: 'downloading'; version: string } | { status: 'failed' }
  | { status: 'checked'; version: string; ready: boolean };
type Phase = 'idle' | 'checking' | 'error' | 'upToDate' | 'available' | 'downloading'
  | 'ready' | 'installing' | 'installFailed' | 'downloadFailed';

function prepareUpdate(download: boolean, downloading: (version: string) => void) {
  const progress = new Channel<Progress>();
  let timer: number;
  return new Promise<Extract<Progress, { status: 'checked' }>>((resolve, reject) => {
    timer = window.setTimeout(() => reject(new Error('Check timed out')), 16000);
    progress.onmessage = message => {
      if (message.status === 'failed') return reject(new Error('Update failed'));
      if (message.status === 'checked') return resolve(message);
      downloading(message.version);
      window.clearTimeout(timer);
      timer = window.setTimeout(() => reject(new Error('Download timed out')), 310000);
    };
    void desktopInvoke('desktop_prepare_update', { progress, download }).catch(reject);
  }).finally(() => {
    progress.onmessage = () => {};
    window.clearTimeout(timer);
  });
}

export function useUpdateCheck(currentVersion: string, config: AppConfig | null, flush: () => Promise<AppConfig | null>) {
  const [phase, setPhase] = useState<Phase>('idle');
  const [latest, setLatest] = useState('');
  const [lastChecked, setLastChecked] = useState(() => {
    try { return Number(localStorage.getItem('termping-last-check')) || 0; } catch { return 0; }
  });
  const busy = useRef(false);
  const auto = !!config && config.ui.autoCheckUpdates !== false;
  const runUpdateCheck = useCallback(async (forceDownload = false) => {
    if (busy.current) return;
    busy.current = true;
    setPhase('checking');
    let downloading = false;
    try {
      const saved = await withDeadline(flush(), 8000);
      if (!saved) throw new Error('Settings not saved');
      const result = await prepareUpdate(forceDownload || saved.ui.autoDownloadUpdates !== false, version => {
        downloading = true;
        setLatest(version);
        setPhase('downloading');
      });
      setLatest(result.version);
      setPhase(result.ready ? 'ready' : result.version !== currentVersion ? 'available' : 'upToDate');
    } catch {
      setPhase(downloading ? 'downloadFailed' : 'error');
    } finally {
      const time = Date.now();
      setLastChecked(time);
      try { localStorage.setItem('termping-last-check', String(time)); } catch {}
      busy.current = false;
    }
  }, [currentVersion, flush]);

  const installUpdate = useCallback(async () => {
    if (busy.current || phase !== 'ready' || !latest) return;
    busy.current = true;
    setPhase('installing');
    try {
      if (!await flush()) throw new Error('Pending settings were not saved');
      await desktopInvoke('desktop_install_update', { version: latest });
    } catch {
      busy.current = false;
      setPhase('installFailed');
    }
  }, [flush, phase, latest]);

  useEffect(() => {
    if (!auto) return;
    void runUpdateCheck();
    const timer = window.setInterval(() => void runUpdateCheck(), 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [auto, runUpdateCheck]);

  return { latest, lastChecked, hasUpdate: !!latest && latest !== currentVersion, runUpdateCheck, phase, installUpdate };
}
