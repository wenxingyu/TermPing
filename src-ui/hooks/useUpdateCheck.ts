import { useCallback, useEffect, useRef, useState } from 'react';
import { Channel } from '@tauri-apps/api/core';
import { desktopInvoke, withDeadline } from '@/lib/desktop';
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
      let downloading = '';
      type Progress = { status: 'downloading' | 'checked'; version: string } | { status: 'failed' };
      // Each check owns its channel. Ignore late messages after a timeout or retry.
      const progress = new Channel<Progress>();
      let timer: number | undefined;
      let version: string | null;
      let failed = false;
      try {
        version = await new Promise<string | null>((resolve, reject) => {
          timer = window.setTimeout(() => reject(new Error('Check timed out')), 16000);
          progress.onmessage = (message) => {
            if (message.status === 'failed') return reject(new Error('Update failed'));
            if (message.status === 'checked') return resolve(message.version);
            downloading = message.version;
            setPhase('downloading');
            window.clearTimeout(timer);
            timer = window.setTimeout(() => reject(new Error('Download timed out')), 310000);
          };
          void desktopInvoke<boolean>('desktop_prepare_update', { progress })
            .then(started => { if (!started) resolve(null); }, reject);
        });
      } catch (error) {
        if (!downloading) throw error;
        failed = true;
        version = downloading;
      } finally {
        progress.onmessage = () => {};
        window.clearTimeout(timer);
      }
      if (!version) {
        const result = await withDeadline(checkLatestRelease(currentVersion), 12000);
        setUpdateState(result);
        setHasUpdate(result.status === 'update-available');
        return;
      }
      const available = version !== currentVersion;
      setUpdateState({
        status: available ? 'update-available' : 'up-to-date',
        currentVersion, latestVersion: version,
        releaseUrl: PROJECT_URL + '/releases/tag/v' + version,
      });
      setHasUpdate(available);
      setPhase(failed ? 'downloadFailed' : available ? 'ready' : 'idle');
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
    void runUpdateCheck();
    const timer = window.setInterval(() => void runUpdateCheck(), 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [runUpdateCheck]);

  return { updateState, hasUpdate, runUpdateCheck, phase, installUpdate };
}
