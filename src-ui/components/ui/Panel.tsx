import { createContext, useContext, type ReactNode } from 'react';
import type { LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import Switch from './Switch';

export const PageContext = createContext<{ Icon: LucideIcon; running: boolean; toggle: () => void } | null>(null);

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
            <span className={page.running ? 'dot good' : 'dot'}>
              {t(page.running ? 'overview.running' : 'overview.stopped')}
            </span>
            <Switch label={t('ui.watchToggle')} checked={page.running} onChange={page.toggle} />
          </div>
        )}
      </div>
      <PageContext.Provider value={null}>{children}</PageContext.Provider>
    </section>
  );
}
