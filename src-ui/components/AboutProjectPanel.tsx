import { useTranslation } from 'react-i18next';
import { openProjectLink } from '@/lib/desktop';
import { PROJECT_URL, RELEASES_URL } from '@/lib/update-check.mts';
import Panel from './ui/Panel';
import SourceLogo from './ui/SourceLogo';
import { SOURCES } from '@/lib/types';
import GitHubLogo from './ui/GitHubLogo';

interface Props {
  currentVersion: string;
  onUpdates: () => void;
}

export default function AboutProjectPanel({ currentVersion, onUpdates }: Props) {
  const { t } = useTranslation();
  return (
    <Panel
      title={t('section.aboutProject.title')}
      subtitle={t('section.aboutProject.sub')}
      badge={<span className="status-pill is-on">{t('aboutProject.badge')}</span>}
    >
      <div className="surface-card p-5 about-project">
        <div className="space-y-5">
          <div>
            <p className="sidebar-kicker">{t('aboutProject.projectLabel')}</p>
            <h3 className="display-font mt-3 text-[30px] leading-tight tracking-[-0.02em]">
              TermPing
            </h3>
            <p className="mt-3 max-w-[680px] text-sm leading-relaxed text-muted">
              {t('aboutProject.projectDesc')}
            </p>
          </div>

          <div className="grid gap-3 about-facts">
            <div className="surface-card-soft p-4">
              <div className="text-[11px] uppercase tracking-[0.14em] text-muted">
                {t('aboutProject.platformLabel')}
              </div>
              <div className="mt-2 text-base font-semibold">{t('aboutProject.platformValue')}</div>
            </div>
            <div className="surface-card-soft p-4 about-sources">
              <div className="text-[11px] uppercase tracking-[0.14em] text-muted">
                {t('aboutProject.sourcesLabel')}
              </div>
              <div className="mt-3 flex flex-wrap gap-2" data-testid="about-source-logos">
                {SOURCES.map((source) => (
                  <SourceLogo key={source.key} source={source} name={t(source.titleKey)} className="h-8 w-8" />
                ))}
              </div>
            </div>
            <div className="surface-card-soft p-4">
              <div className="text-[11px] uppercase tracking-[0.14em] text-muted">
                {t('aboutProject.channelsLabel')}
              </div>
              <div className="mt-2 text-base font-semibold">{t('aboutProject.channelsValue')}</div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-3 border-t border-[var(--border)] pt-5">
            <span className="mr-auto">{t('aboutProject.update.currentVersion')} <strong>v{currentVersion}</strong></span>
            <button type="button" className="btn" onClick={onUpdates}>{t('nav.network')}</button>
            <button type="button" className="btn" onClick={() => void openProjectLink(RELEASES_URL)}>
              {t('network.releases')}
            </button>
            <button type="button" className="btn" onClick={() => void openProjectLink(PROJECT_URL)}>
              <GitHubLogo />{t('aboutProject.openProject')}
            </button>
          </div>
        </div>
      </div>
    </Panel>
  );
}
