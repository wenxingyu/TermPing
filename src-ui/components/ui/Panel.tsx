import { createContext, useContext, type ReactNode } from 'react';
import type { LucideIcon } from 'lucide-react';

export const PageIconContext = createContext<LucideIcon | null>(null);

interface PanelProps {
  title: string;
  titleId?: string;
  subtitle?: string;
  badge?: ReactNode;
  children: ReactNode;
}

export default function Panel({ title, titleId, subtitle, badge, children }: PanelProps) {
  const Icon = useContext(PageIconContext);
  return (
    <section className="panel-shell">
      <div className="panel-head">
        {Icon && (
          <div className="tile">
            <Icon size={25} />
          </div>
        )}
        <div className="flex-1">
          <h2 id={titleId} tabIndex={titleId ? -1 : undefined} className="panel-title">
            {title}
          </h2>
          {subtitle && <div className="panel-subtitle">{subtitle}</div>}
        </div>
        {badge}
      </div>
      <PageIconContext.Provider value={null}>{children}</PageIconContext.Provider>
    </section>
  );
}
