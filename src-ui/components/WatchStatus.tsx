import { useTranslation } from 'react-i18next';
import type { useWatch } from '@/hooks/useWatch';

export type WatchState = ReturnType<typeof useWatch>;

function watchLabel(watch: WatchState) {
  if (watch.busy) return 'watch.changing';
  if (watch.failed) return 'watch.changeFailed';
  if (watch.stale) return 'watch.stale';
  if (watch.enabled && !watch.running) return 'watch.reconnecting';
  return watch.running ? 'overview.running' : 'overview.stopped';
}

export default function WatchStatus({ watch }: { watch: WatchState }) {
  const { t } = useTranslation();
  const healthy = watch.running && !watch.stale && !watch.failed;
  return (
    <span role="status" className={healthy ? 'dot good' : 'dot'} aria-label={t('ui.watchToggle')}>
      {t(watchLabel(watch))}
    </span>
  );
}
