import { createContext, useContext, type ReactNode } from 'react';
import type { LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import Switch from './Switch';

interface Page {
  Icon: LucideIcon;
  enabled: boolean;
  running: boolean;
  stale: boolean;
  busy: boolean;
  failed: boolean;
  toggle: () => void;
}

function watchLabel(page: Page) {
  if (page.busy) return 'watch.changing';
  if (page.failed) return 'watch.changeFailed';
  if (page.stale) return 'watch.stale';
  if (page.enabled && !page.running) return 'watch.reconnecting';
  return page.running ? 'overview.running' : 'overview.stopped';
}

export const PageContext = createContext<Page | null>(null);

interface PanelProps {
  title: string;
  titleId?: string;
  subtitle?: string;
  badge?: ReactNode;
  children: ReactNode;
}

export default function Panel({ title, titleId, subtitle, badge, children }: PanelProps) {
  const page = useContext(PageContext);
  const { t } = useTranslation();
  return (
    <section className="panel-shell">
      <div className="panel-head">
        {page && (
          <div className="tile">
            <page.Icon size={25} />
          </div>
        )}
        <div className="flex-1">
          <h2 id={titleId} tabIndex={titleId ? -1 : undefined} className="panel-title">
            {title}
          </h2>
          {subtitle && <div className="panel-subtitle">{subtitle}</div>}
        </div>
        {badge}
        {page && (
          <div className="watch-toggle">
            <span className={page.running && !page.stale && !page.failed ? 'dot good' : 'dot'}>
              {t(watchLabel(page))}
            </span>
            <Switch label={t('ui.watchToggle')} checked={page.enabled} disabled={page.busy} onChange={page.toggle} />
          </div>
        )}
      </div>
      <PageContext.Provider value={null}>{children}</PageContext.Provider>
    </section>
  );
}
