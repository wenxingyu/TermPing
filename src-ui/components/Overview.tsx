import { createElement, type ReactNode, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Bell,
  Blocks,
  ChevronLeft,
  ChevronRight,
  CircleCheck,
  Inbox,
  Radio,
  ScrollText,
  Search,
  Send,
} from 'lucide-react';
import { desktopInvoke, withDeadline, DesktopError } from '@/lib/desktop';
import { CHANNELS, SOURCES, type AppConfig } from '@/lib/types';
import ChannelIcon from './ui/ChannelIcon';
import Dialog from './ui/Dialog';
import WatchStatus, { type WatchState } from './WatchStatus';
import Panel from './ui/Panel';
import SourceLogo from './ui/SourceLogo';
import TestPanel from './TestPanel';

interface Delivery {
  id: number;
  at: number;
  source: string;
  kind: 'complete' | 'confirm' | 'error';
  origin: string;
  test: boolean;
  duration: number | null;
  results: { channel: string; ok: boolean; stage: string }[];
}

interface Content {
  title: string;
  body: string;
  markdown?: MarkdownNode[];
}

type MarkdownNode = string | { tag: string; start?: number; children: MarkdownNode[] };

// No HTML injection, arbitrary elements, resource URLs or event attributes.
const elements = new Set(['p', 'h4', 'pre', 'blockquote', 'ul', 'li', 'strong', 'em', 'del', 'code', 'span']);
function markdown(nodes: MarkdownNode[]): ReactNode {
  return nodes.map((node, key) => {
    if (typeof node === 'string') return node;
    const { tag, children } = node;
    if (tag === 'table') {
      const rows = children.map((row, i) => {
        if (typeof row === 'string') return null;
        const Cell = row.tag === 'thead' ? 'th' : 'td';
        return <tr key={i}>{row.children.map((cell, j) =>
          <Cell key={j}>{typeof cell === 'string' ? cell : markdown(cell.children)}</Cell>
        )}</tr>;
      });
      return <div key={key} className="table-scroll"><table><thead>{rows[0]}</thead><tbody>{rows.slice(1)}</tbody></table></div>;
    }
    if (tag === 'hr') return <hr key={key} />;
    if (tag === 'ol') return <ol start={node.start} key={key}>{markdown(children)}</ol>;
    if (tag === 'label') return <span className="reference" key={key}>{markdown(children)}</span>;
    return createElement(elements.has(tag) ? tag : 'span', { key }, markdown(children));
  });
}

function NotificationContent({ id, complete }: { id: number; complete: boolean }) {
  const { t } = useTranslation();
  const [content, setContent] = useState<Content | null | 'error'>();
  useEffect(() => {
    let active = true;
    withDeadline(desktopInvoke<Content | null>('desktop_notification_content', { id }), 8000)
      .then((value) => { if (active) setContent(value); })
      .catch(() => { if (active) setContent('error'); });
    return () => { active = false; };
  }, [id]);

  if (content === 'error') return <p role="alert">{t('overview.contentError')}</p>;
  if (content === undefined) return <p role="status">{t('overview.loading')}</p>;
  if (!content?.title && !content?.body) return <p className="text-muted">{t('overview.noContent')}</p>;
  return (
    <section className="delivery-content">
      {content.title && <h3 className="font-semibold">{content.title}</h3>}
      {content.body && (complete && content.markdown?.length
        ? <div className="reply-markdown">{markdown(content.markdown)}</div>
        : <p>{content.body}</p>)}
    </section>
  );
}

interface Props {
  watch: WatchState;
  config: AppConfig;
  navigate: (id: string) => void;
  showTest: boolean;
  setShowTest: (open: boolean) => void;
  flush: () => Promise<AppConfig | null>;
}

const size = 6;
const success = (row: Delivery) => row.results.every((r) => r.ok);
const sources = (rows: Delivery[]) => new Set(rows.map((r) => r.source)).size;
const counts = (rows: Delivery[]) => [rows.length, rows.filter(success).length, sources(rows)];
const metrics = [
  ['total', Bell, 'blue'],
  ['success', CircleCheck, 'green'],
  ['active', Blocks, 'purple'],
  ['channels', Radio, 'orange'],
] as const;

function Trend({ values }: { values: number[] }) {
  const max = Math.max(...values, 1);
  const points = values.map((v, i) => `${i * 8},${32 - (28 * v) / max}`).join(' ');
  return (
    <svg className="trend" viewBox="0 0 88 38" aria-hidden="true">
      <polygon points={`0,38 ${points} 88,38`} fill="currentColor" opacity=".09" />
      <polyline points={points} stroke="currentColor" strokeWidth="2" fill="none" strokeLinejoin="round" />
    </svg>
  );
}

export default function Overview({ watch, config, navigate, showTest, setShowTest, flush }: Props) {
  const { t, i18n } = useTranslation();
  const [rows, setRows] = useState<Delivery[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState('');
  const [refresh, setRefresh] = useState(0);
  const [selected, setSelected] = useState<Delivery>();
  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState('all');
  const [page, setPage] = useState(1);

  useEffect(() => {
    let active = true;
    let busy = false;
    async function load() {
      if (busy) return;
      busy = true;
      try {
        const result = await withDeadline(desktopInvoke<Delivery[]>('desktop_notification_history'), 8000);
        if (active) {
          setRows(result);
          setLoaded(true);
          setError('');
        }
      } catch (e) {
        if (active) setError(e instanceof DesktopError && e.code === 'TIMEOUT' ? t('overview.timeout') : String(e));
      } finally {
        busy = false;
      }
    }
    // WebKitGTK can still report hidden when the tray window is restored.
    void load();
    const timer = window.setInterval(() => { if (!document.hidden) void load(); }, 10000);
    window.addEventListener('focus', load);
    document.addEventListener('visibilitychange', load);
    return () => {
      active = false;
      clearInterval(timer);
      window.removeEventListener('focus', load);
      document.removeEventListener('visibilitychange', load);
    };
  }, [refresh, t]);

  const channel = (key: string) => t('channel.' + key, { defaultValue: key });
  const source = (key: string) => t('source.' + key, { defaultValue: key });
  const title = (r: Delivery) => t('overview.' + (r.test ? 'test' : r.kind));
  const duration = (ms: number | null) =>
    ms === null ? '—' : t('overview.duration', { m: Math.floor(ms / 60000), s: Math.floor(ms / 1000) % 60 });
  const status = (ok: boolean) => (
    <span className={ok ? 'dot good' : 'dot bad'}>{t(ok ? 'overview.success' : 'overview.failed')}</span>
  );
  const filtered = rows.filter(
    (r) =>
      (filter === 'all' || success(r) === (filter === 'ok')) &&
      [title(r), source(r.source), r.origin, ...r.results.map((result) => channel(result.channel))]
        .join(' ')
        .toLowerCase()
        .includes(search.toLowerCase().trim()),
  );
  const pages = Math.max(1, Math.ceil(filtered.length / size));
  const current = Math.min(page, pages);
  const first = Math.max(1, Math.min(current - 2, pages - 4));
  const enabled = CHANNELS.filter((c) => config.channels[c.key]?.enabled).length;
  const totals = [...counts(rows), enabled];
  const now = Date.now();
  const buckets = Array.from({ length: 12 }, (_, i) =>
    counts(rows.filter((r) => Math.floor((now - r.at) / 7200000) === 11 - i)),
  );

  return (
    <Panel title={t('nav.overview')} subtitle={t('overview.sub')} badge={<WatchStatus watch={watch} />}>
      <div className="metrics">
        {metrics.map(([key, Icon, color], i) => (
          <div className={`metric ${color}`} key={key}>
            <div className="tile">
              <Icon size={24} />
            </div>
            <div>
              <small>{t('overview.' + key)}</small>
              <strong>{!loaded && i < 3 ? '—' : totals[i]}</strong>
            </div>
            {i < 3 ? (
              <Trend values={buckets.map((b) => b[i])} />
            ) : (
              <div className="segments">
                {CHANNELS.map((c, index) => (
                  <i key={c.key} className={index < enabled ? 'filled' : ''} />
                ))}
              </div>
            )}
          </div>
        ))}
      </div>
      <div className="toolbar">
        <button className="btn primary" onClick={() => setShowTest(true)}>
          <Send size={17} />
          {t('section.test.title')}
        </button>
        <button className="btn" onClick={() => navigate('watch')}>
          <ScrollText size={17} />
          {t('watch.logs')}
        </button>
        <label className="search">
          <Search size={17} />
          <input
            type="search"
            placeholder={t('overview.search')}
            aria-label={t('overview.search')}
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setPage(1);
            }}
          />
        </label>
        <select
          aria-label={t('overview.status')}
          value={filter}
          onChange={(e) => {
            setFilter(e.target.value);
            setPage(1);
          }}
        >
          <option value="all">{t('overview.all')}</option>
          <option value="ok">{t('overview.success')}</option>
          <option value="failed">{t('overview.failed')}</option>
        </select>
      </div>
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              {['event', 'source', 'elapsed', 'delivery', 'status', 'time'].map((key) => (
                <th key={key}>{t('overview.' + key)}</th>
              ))}
              <th />
            </tr>
          </thead>
          <tbody>
            {filtered.slice((current - 1) * size, current * size).map((r) => {
              const tool = SOURCES.find((s) => s.key === r.source);
              return (
                <tr key={r.id} onClick={() => setSelected(r)}>
                  <td>
                    <b>{title(r)}</b>
                    <small>{r.origin.toUpperCase()}</small>
                  </td>
                  <td>
                    <div className="flex items-center gap-2">
                      {tool && <SourceLogo source={tool} />}
                      {source(r.source)}
                    </div>
                  </td>
                  <td>{duration(r.duration)}</td>
                  <td>
                    <div className="flex gap-2 text-muted">
                      {r.results.map((item, i) => (
                        <span key={i} title={channel(item.channel)} className={item.ok ? '' : 'failed'}>
                          <ChannelIcon channel={item.channel} />
                        </span>
                      ))}
                    </div>
                  </td>
                  <td>{status(success(r))}</td>
                  <td className="text-muted">
                    {new Date(r.at).toLocaleTimeString(i18n.language, { hour12: false })}
                  </td>
                  <td>
                    <button aria-label={t('overview.details')}>
                      <ChevronRight size={17} />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {error ? (
          <div className="empty" role="alert">
            {error}
            <button className="btn" onClick={() => setRefresh((v) => v + 1)}>
              {t('overview.retry')}
            </button>
          </div>
        ) : (
          !filtered.length && (
            <div className="empty">
              <Inbox size={35} />
              {t(!loaded ? 'overview.loading' : rows.length ? 'overview.noMatch' : 'overview.empty')}
            </div>
          )
        )}
      </div>
      <div className="pagination">
        {loaded && t('overview.count', { count: filtered.length })}
        <button
          className="btn"
          aria-label={t('overview.prev')}
          disabled={current === 1}
          onClick={() => setPage(current - 1)}
        >
          <ChevronLeft size={15} />
        </button>
        {Array.from({ length: Math.min(5, pages) }, (_, i) => first + i).map((n) => (
          <button key={n} className={n === current ? 'btn primary' : 'btn'} onClick={() => setPage(n)}>
            {n}
          </button>
        ))}
        <button
          className="btn"
          aria-label={t('overview.next')}
          disabled={current === pages}
          onClick={() => setPage(current + 1)}
        >
          <ChevronRight size={15} />
        </button>
      </div>
      {showTest && (
        <Dialog title={t('section.test.title')} close={() => setShowTest(false)}>
          <TestPanel
            flush={flush}
            sent={() => {
              setSearch('');
              setFilter('all');
              setPage(1);
              setRefresh((v) => v + 1);
            }}
          />
        </Dialog>
      )}
      {selected && (
        <Dialog title={t('overview.details')} close={() => setSelected(undefined)}>
          <h2>{t('overview.details')}</h2>
          <p className="note">
            {source(selected.source)} · {title(selected)} · {selected.origin.toUpperCase()}
            <br />
            {new Date(selected.at).toLocaleString(i18n.language)} · {t('overview.elapsed')} {duration(selected.duration)}
          </p>
          <NotificationContent key={selected.id} id={selected.id} complete={selected.kind === 'complete'} />
          {selected.results.map((r, i) => (
            <div className="setting-row" key={i}>
              <ChannelIcon channel={r.channel} />
              {channel(r.channel)}
              <small className="flex-1">{t('stage.' + r.stage, { defaultValue: r.stage })}</small>
              {status(r.ok)}
            </div>
          ))}
          <div className="actions">
            <button className="btn" onClick={() => navigate('notifications')}>
              {t('nav.notifications')}
            </button>
            <button
              className="btn primary"
              onClick={() => {
                setSelected(undefined);
                setShowTest(true);
              }}
            >
              {t('section.test.title')}
            </button>
          </div>
        </Dialog>
      )}
    </Panel>
  );
}
