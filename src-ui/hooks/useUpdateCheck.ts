import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { desktopInvoke } from '@/lib/desktop';
import { checkLatestRelease, PROJECT_URL, type UpdateCheckResult } from '@/lib/update-check.mts';

export type UpdateViewState = { status: 'checking' | 'error' } | UpdateCheckResult;
export type UpdatePhase = 'idle' | 'downloading' | 'ready' | 'installing' | 'installFailed' | 'downloadFailed';

export function useUpdateCheck(currentVersion: string, flush: () => Promise<unknown>) {
  const [updateState, setUpdateState] = useState<UpdateViewState>({ status: 'checking' });
  const [phase, setPhase] = useState<UpdatePhase>('idle');
  const [hasUpdate, setHasUpdate] = useState(false);
  const busy = useRef(false);

  const runUpdateCheck = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setUpdateState({ status: 'checking' });
    setPhase('idle');
    try {
      let failed = false;
      const version = await desktopInvoke<string | null>('desktop_prepare_update').catch(() => {
        failed = true;
        return null;
      });
      // Portable and package-manager builds keep the manual release flow.
      if (!version) {
        const result = await checkLatestRelease(currentVersion);
        setUpdateState(result);
        setHasUpdate(result.status === 'update-available');
        if (failed && result.status === 'update-available') setPhase('downloadFailed');
        return;
      }
      const available = version !== currentVersion;
      setUpdateState({
        status: available ? 'update-available' : 'up-to-date',
        currentVersion, latestVersion: version,
        releaseUrl: PROJECT_URL + '/releases/tag/v' + version,
      });
      setHasUpdate(available);
      setPhase(available ? 'ready' : 'idle');
    } catch {
      setPhase('idle');
      setUpdateState({ status: 'error' });
    } finally {
      busy.current = false;
    }
  }, [currentVersion]);

  const installUpdate = useCallback(async () => {
    if (busy.current || phase !== 'ready' || updateState.status !== 'update-available') return;
    busy.current = true;
    setPhase('installing');
    try {
      if (!await flush()) throw new Error('Pending settings were not saved');
      await desktopInvoke('desktop_install_update', { version: updateState.latestVersion });
    } catch {
      busy.current = false;
      setPhase('installFailed');
    }
  }, [flush, phase, updateState]);

  useEffect(() => {
    let active = true;
    const unlisten = listen('desktop-update-downloading', () => {
      if (active) setPhase('downloading');
    });
    void unlisten.catch(() => {}).then(() => { if (active) void runUpdateCheck(); });
    const timer = window.setInterval(() => void runUpdateCheck(), 60 * 60 * 1000);
    return () => {
      active = false;
      void unlisten.then(stop => stop()).catch(() => {});
      window.clearInterval(timer);
    };
  }, [runUpdateCheck]);

  return { updateState, hasUpdate, runUpdateCheck, phase, installUpdate };
}
