import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Bell,
  Blocks,
  BookOpen,
  ChevronDown,
  CircleArrowUp,
  ChevronsLeft,
  ChevronsRight,
  Info,
  Globe,
  LayoutDashboard,
  Plug,
  Puzzle,
  Radio,
  Settings,
  Sparkles,
  Terminal,
} from 'lucide-react';
import type { ThemeMode } from '@/lib/theme';
import ThemeSelector from './ThemeSelector';

export const pageIcons = {
  overview: LayoutDashboard,
  notifications: Bell,
  sources: Blocks,
  integrations: Plug,
  'third-party': Puzzle,
  watch: Radio,
  summary: Sparkles,
  system: Settings,
  network: Globe,
  'about-project': Info,
  guide: BookOpen,
};
const groups = [
  ['center', 'overview', 'notifications', 'sources'],
  ['services', 'integrations', 'third-party', 'watch', 'summary'],
  ['preferences', 'system', 'network', 'about-project'],
] as const;

interface Props {
  activePanel: string;
  onNavigate: (id: string) => void;
  onOpenGuide?: () => void;
  version: string;
  hasUpdate: boolean;
  theme: ThemeMode;
  onThemeChange: (value: ThemeMode) => void;
  language: string;
  onLanguageChange: (lang: string) => void;
}

export default function Sidebar({
  activePanel,
  onNavigate,
  onOpenGuide,
  version,
  hasUpdate,
  theme,
  onThemeChange,
  language,
  onLanguageChange,
}: Props) {
  const { t } = useTranslation();
  const [folded, setFolded] = useState(() => window.matchMedia('(max-width: 900px)').matches);
  useEffect(() => {
    const compact = window.matchMedia('(max-width: 900px)');
    const resize = () => setFolded(compact.matches);
    compact.addEventListener('change', resize);
    return () => compact.removeEventListener('change', resize);
  }, []);
  const closeCompactMenu = () => {
    if (window.matchMedia('(max-width: 900px)').matches) setFolded(true);
  };
  const [closed, setClosed] = useState<string[]>([]);
  return (
    <aside lang={language} className={`sidebar-shell ${folded ? 'folded' : ''}`}>
      <div className="brand">
        <span className="brand-icon">
          <Terminal size={25} strokeWidth={2.8} />
        </span>
        <div>
          <h1 className="sidebar-title">TermPing</h1>
          <p>{t('brand.subtitle')}</p>
        </div>
      </div>
      <nav>
        {groups.map(([group, ...items]) => {
          const expanded = folded || !closed.includes(group);
          return (
            <div key={group}>
              {!folded && (
                <button
                  className="nav-group"
                  aria-expanded={expanded}
                  onClick={() => setClosed(expanded ? [...closed, group] : closed.filter((g) => g !== group))}
                >
                  {t('nav.' + group)}
                  <ChevronDown size={14} />
                </button>
              )}
              {expanded &&
                items.map((id) => {
                  const Icon = pageIcons[id];
                  const label = t('nav.' + id);
                  return (
                    <button
                      key={id}
                      data-panel={id}
                      title={label}
                      aria-label={label}
                      aria-current={activePanel === id ? 'page' : undefined}
                      className={`nav-item ${activePanel === id ? 'active' : ''}`}
                      onClick={() => {
                        onNavigate(id);
                        closeCompactMenu();
                      }}
                    >
                      <Icon size={19} />
                      {!folded && <span>{label}</span>}
                    </button>
                  );
                })}
            </div>
          );
        })}
        {onOpenGuide && (
          <button
            className="nav-guide"
            title={t('nav.guide')}
            aria-current={activePanel === 'guide' ? 'page' : undefined}
            onClick={() => { onOpenGuide(); closeCompactMenu(); }}
          >
            {!folded && (
              <span>
                {t('nav.guide')} ↗<small>{t('quickStart.title')}</small>
              </span>
            )}
            <BookOpen size={folded ? 20 : 48} />
          </button>
        )}
      </nav>
      <footer>
        <div className="sidebar-tools">
          <ThemeSelector mode={theme} onChange={onThemeChange} />
          {!folded && (
            <select
              aria-label={t('ui.language')}
              value={language}
              onChange={(e) => onLanguageChange(e.target.value)}
            >
              <option value="zh-CN">中文</option>
              <option value="en">EN</option>
            </select>
          )}
        </div>
        <div className="sidebar-tools">
          {!folded && (
            <button
              className="version"
              title={hasUpdate ? t('aboutProject.update.newVersionHint') : t('nav.network')}
              onClick={() => { onNavigate('network'); closeCompactMenu(); }}
            >
              v{version}
              {hasUpdate && (
                <span className="version-update">
                  <CircleArrowUp size={14} aria-hidden="true" />
                  {t('aboutProject.update.badge')}
                </span>
              )}
            </button>
          )}
          <button title={t('nav.fold')} onClick={() => setFolded(!folded)}>
            {folded ? <ChevronsRight size={18} /> : <ChevronsLeft size={18} />}
          </button>
        </div>
      </footer>
    </aside>
  );
}
