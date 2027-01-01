import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { cp, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import pngjs from 'pngjs';

const { PNG } = pngjs;
const root = fileURLToPath(new URL('..', import.meta.url));
const original = path.resolve(process.argv[2] ?? path.join(root, '../ai-cli-complete-notify'));
const output = path.resolve(process.argv[3] ?? path.join(root, 'artifacts/p6/browser'));
const scratch = await realpath(tmpdir());
const checkout = mkdtemp(path.join(scratch, 'p6-baseline-'));
const projectVersion = JSON.parse(await readFile(path.join(root, 'package.json'), 'utf8')).version;
const baselineVersion = JSON.parse(await readFile(path.join(original, 'package.json'), 'utf8')).version;
const defaults = JSON.parse(await readFile(path.join(root, 'tests/fixtures/config/settings-defaults.json'), 'utf8'));
const chrome = [process.env.CHROME_BIN, 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find((candidate) => candidate && existsSync(candidate));
assert(chrome, 'Set CHROME_BIN to Chromium or Chrome');
const baseline = await checkout;
const candidateBundle = path.join(baseline, 'candidate-dist');
const upstream = capture('git', ['rev-parse', 'HEAD'], original).trim();
const chapters = ['guide', 'notifications', 'sources', 'integrations', 'third-party', 'summary', 'system', 'about-project'];
const mime = { '.wav': 'audio/wav', '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png', '.svg': 'image/svg+xml', '.jpg': 'image/jpeg' };

function capture(program, args, cwd) {
  const out = spawnSync(program, args, { cwd, encoding: 'utf8' });
  if (out.status !== 0) throw new Error(out.stderr || String(out.error));
  return out.stdout;
}

function runNode(script, args, cwd) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [script, ...args], { cwd, stdio: 'inherit' });
    child.once('error', reject);
    child.once('exit', (code) => code === 0 ? resolve() : reject(new Error(`${path.basename(script)} exited ${code}`)));
  });
}

async function buildOriginal() {
  for (const name of ['src-ui', 'desktop/assets/tray.png', 'package.json', 'package-lock.json', 'index.html',
    'vite.config.ts', 'tailwind.config.js', 'postcss.config.js', 'tsconfig.json']) {
    await mkdir(path.dirname(path.join(baseline, name)), { recursive: true });
    await cp(path.join(original, name), path.join(baseline, name), { recursive: true });
  }
  const npm = process.env.npm_execpath;
  assert(npm, 'Run this tool through npm run test:desktop-ui');
  await runNode(npm, ['ci', '--ignore-scripts', '--no-audit', '--no-fund'], baseline);
  await runNode(path.join(baseline, 'node_modules/vite/bin/vite.js'), ['build'], baseline);
  await runNode(path.join(root, 'node_modules/vite/bin/vite.js'), ['build', '--outDir', candidateBundle], root);
}

async function host(folder) {
  const server = createServer(async (req, res) => {
    try {
      const name = new URL(req.url, 'http://localhost').pathname;
      const file = path.resolve(folder, `.${name === '/' ? '/index.html' : name}`);
      assert(file.startsWith(`${folder}${path.sep}`));
      const body = await readFile(file);
      res.setHeader('Content-Type', mime[path.extname(file)] ?? 'application/octet-stream');
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return { server, url: `http://127.0.0.1:${server.address().port}` };
}

function fixture({ initial, scenario }) {
  const asRecord = (value) => value && typeof value === 'object' && !Array.isArray(value);
  function merge(base, patch) {
    for (const [key, value] of Object.entries(patch)) {
      base[key] = asRecord(base[key]) && asRecord(value) ? merge(base[key], value) : value;
    }
    return base;
  }
  let config = structuredClone(initial);
  config.ui.language = scenario.lang;
  if (scenario.update === 'manual') {
    config.ui.autoCheckUpdates = false;
    config.ui.autoDownloadUpdates = false;
  }
  if (scenario.expanded) {
    config.summary.enabled = true;
    config.summary.apiUrl = 'https://example.invalid/v1';
    config.summary.apiKey = 'fixture-secret';
    config.summary.model = 'fixture-model';
    config.ui.autoFocusOnNotify = true;
    config.channels.sound.useCustom = true;
  }
  const paths = { ok: true, status: 'loaded', dataDir: 'C:/Fixture/Profile', envPath: 'C:/Fixture/Profile/.env',
    loadedEnvPath: 'C:/Fixture/Profile/.env', envExists: true, examplePath: '', exampleExists: false, exampleCreated: false, error: '' };
  const hooks = Object.fromEntries(['claude', 'codex', 'gemini', 'opencode', 'zcode', 'grok', 'antigravity', 'deepseek']
    .map((id) => [id, { installed: true, settingsPath: `C:/Fixture/${id}.json` }]));
  hooks.zcode.hooksEnabled = true;
  Object.assign(hooks.deepseek, { requiresManualInstall: true, pluginDir: 'C:/Fixture/DeepSeek',
    installCommand: 'dsh plugin install C:/Fixture/DeepSeek', removeCommand: 'dsh plugin remove notify',
    desktop: { available: false, registered: null, activation: 'unknown' } });
  const herdr = { available: true, configured: true, installed: true, enabled: true,
    dependencies: { bash: true, python3: true } };
  let revision = 1;
  let running = false;
  let failures = scenario.failure ? 1 : 0;
  const calls = [];
  const upcoming = {};
  const callbacks = new Map();
  const events = new Map();
  const loading = scenario.loading ? new Promise(() => {}) : Promise.resolve();
  let handlerId = 0;
  const now = new Date(2026, 3, 12, 9, 30, 42, 0).valueOf();
  const NativeDate = Date;
  window.Date = class extends NativeDate {
    constructor(...args) { super(...(args.length ? args : [now])); }
    static now() { return now; }
  };
  const snapshot = () => ({ revision: String(revision), config: structuredClone(config) });
  const patch = (value) => { config = merge(config, value); revision++; return snapshot(); };
  const emit = (event, payload) => {
    for (const id of events.get(event) ?? []) callbacks.get(id)?.({ event, id, payload });
  };
  const shellResult = (result) => ({ stdout: typeof result === 'string' ? result : JSON.stringify(result), stderr: '', code: 0 });
  const startup = { autostartEnabled: false, autostartSupported: true, silentStartRequested: false, autostartError: null };
  const summary = { ok: true, summary: 'Fixture summary', notification: { results: [{ ok: true, channel: 'webhook' }] } };
  const preview = '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"termping notify"}]}]}}';
  let watchRevision = 0;
  const applyWatch = (flag) => { running = flag; return { revision: ++watchRevision, enabled: flag, running, daemonReachable: true, lines: [`[watch] ${flag ? 'started' : 'stopped'}`] }; };
  async function invoke(command, args = {}) {
    calls.push({ command, args });
    if (upcoming[command]) await upcoming[command];
    if (command === 'plugin:event|listen') {
      if (!events.has(args.event)) events.set(args.event, new Set());
      events.get(args.event).add(args.handler);
      return args.handler;
    }
    if (command === 'plugin:event|unlisten') return events.get(args.event)?.delete(args.eventId);
    if (command.startsWith('plugin:window|')) return null;
    if (command === 'desktop_update_info') return { installable: scenario.update !== 'portable', environment: scenario.update === 'manual' };
    if (command === 'desktop_test_update_proxy') return 126;
    if (command === 'desktop_prepare_update') {
      if (scenario.update === 'offline') return;
      const version = scenario.update ? '9.8.7' : scenario.version;
      const ready = !!scenario.update && scenario.update !== 'portable' && args.download;
      if (ready) args.progress.onmessage({ status: 'downloading', version });
      args.progress.onmessage(scenario.update === 'invalid'
        ? { status: 'failed' } : { status: 'checked', version, ready });
      return;
    }
    if (command === 'desktop_install_update') return null;
    if (command === 'get_startup_status') return startup;
    if (command === 'set_autostart_enabled') { startup.autostartEnabled = args.enabled; return args.enabled; }
    if (command.startsWith('plugin:dialog|')) return command.endsWith('|ask');
    if (command.startsWith('plugin:notification|')) return true;
    if (command === 'plugin:shell|spawn') { applyWatch(true); return 10; }
    if (command === 'plugin:shell|kill') { applyWatch(false); return null; }
    if (command === 'plugin:shell|execute') {
      const list = args.args ?? [];
      switch (list[0]) {
        case 'config':
          await loading;
          if (failures) { failures--; throw new Error('Fixture runtime unavailable'); }
          return shellResult(list[1] === '--set' ? patch(JSON.parse(list[2])).config : config);
        case 'env-status': return shellResult(paths);
        case 'hooks':
          if (list[1] === 'preview') return shellResult(preview);
          if (list[1] === 'status') return shellResult(list.includes('herdr') ? { herdr } : hooks);
          return shellResult({ ok: true });
        case 'notify': return shellResult('OK webhook');
        case 'summary-test': return shellResult(summary);
        case 'telegram-check': return shellResult({ ok: true });
        case 'open-watch-log': return shellResult({ ok: true, logReady: true });
        default: return shellResult({ ok: true });
      }
    }
    switch (command) {
      case 'desktop_config_read':
        await loading;
        if (failures) { failures--; throw { code: 'UNAVAILABLE', message: 'Fixture runtime unavailable', retryable: true }; }
        return snapshot();
      case 'desktop_config_patch':
        if (args.request.revision !== String(revision)) return { status: 'conflict', ...snapshot() };
        return { status: 'saved', ...patch(args.request.patch) };
      case 'desktop_env_status': return paths;
      case 'desktop_hook_status': return args.source === 'herdr' ? { herdr } : hooks;
      case 'desktop_hook_preview': return preview;
      case 'desktop_hook_action':
        if (hooks[args.source]) hooks[args.source].installed = args.action !== 'uninstall';
        return { ok: true, output: 'Fixture Hook success' };
      case 'desktop_watch_start': {
        if (!args.initialize) return applyWatch(true);
        const status = applyWatch(scenario.watchEnabled ?? true);
        status.lines = ['[2027-01-01 09:30:00] [watch][codex] following fixture.jsonl'];
        return status;
      }
      case 'desktop_watch_stop': return applyWatch(false);
      case 'desktop_notification_content': return args.id === 3
        ? { title: 'Build report', body: 'Line one\nLine two <script>literal</script>', markdown: [
          { tag: 'p', children: [{ tag: 'strong', children: ['Line one'] }, '\nLine two <script>literal</script>'] },
          { tag: 'ul', children: [{ tag: 'li', children: [{ tag: 'code', children: ['cargo test'] }] }] },
          { tag: 'table', children: ['thead', 'tr'].map(tag => ({ tag, children: [{ tag: 'td', children: [tag] }] })) },
        ] } : null;
      case 'desktop_notification_history': return Array.from({ length: scenario.update === 'offline' ? 91 : 18 }, (_, id) => ({
        id, at: now - id * 2670000, duration: (id+1)*74000, test: false, origin: id%3 ? 'hook' : 'watch',
        kind: id === 2 ? 'confirm' : 'complete', source: ['claude','codex','gemini','opencode'][id%4],
        results: [{ channel: 'desktop', ok: true, stage: 'sent' }, { channel: 'webhook', ok: id!==3, stage: id===3?'rejected':'confirmed' }],
      }));
      case 'desktop_sound_test': return args.preview ? 'played' : 'speechFallback';
      case 'desktop_notification_test': return { output: 'OK webhook', nativeDesktop: null };
      case 'desktop_summary_test': return [summary, null];
      case 'desktop_telegram_check': return { ok: true };
      case 'desktop_open': return { logReady: true };
      default: return null;
    }
  }
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
    invoke,
    transformCallback(callback, once) {
      const id = ++handlerId;
      callbacks.set(id, (...args) => { if (once) callbacks.delete(id); callback?.(...args); });
      return id;
    },
    unregisterCallback: (id) => callbacks.delete(id),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_event, id) => callbacks.delete(id) };
  window.__desktopFixture = { calls, emit, snapshot, patch, upcoming, watch: (flag) => { running = flag; } };
  localStorage.setItem('ai-notify-theme', scenario.theme); // Upstream baseline
  localStorage.setItem('termping-theme', scenario.theme);
}

function compare(first, second) {
  const original = PNG.sync.read(first);
  const current = PNG.sync.read(second);
  assert.equal(original.width, current.width);
  assert.equal(original.height, current.height);
  const difference = new PNG({ width: original.width, height: original.height });
  let changed = 0;
  for (let offset = 0; offset < original.data.length; offset += 4) {
    const shift = Math.max(...[0, 1, 2].map((n) => Math.abs(original.data[offset + n] - current.data[offset + n])));
    if (shift) changed++;
    difference.data[offset] = shift ? 255 : Math.round(original.data[offset] / 4);
    difference.data[offset + 1] = shift ? 50 : Math.round(original.data[offset + 1] / 4);
    difference.data[offset + 2] = shift ? 80 : Math.round(original.data[offset + 2] / 4);
    difference.data[offset + 3] = 255;
  }
  return { original, current, difference, changed, percent: changed * 100 / (original.width * original.height) };
}

function contactSheet({ original, current, difference }) {
  const sheet = new PNG({ width: original.width * 3, height: original.height });
  [original, current, difference].forEach((image, index) => {
    PNG.bitblt(image, sheet, 0, 0, image.width, image.height, image.width * index, 0);
  });
  return PNG.sync.write(sheet);
}

async function browserState(browser, url, scenario) {
  const context = await browser.newContext({ viewport: { width: scenario.width, height: scenario.height },
    deviceScaleFactor: scenario.dpr ?? 1, locale: scenario.lang, colorScheme: scenario.theme === 'system' ? 'dark' : scenario.theme });
  if (scenario.linux) await context.addInitScript(() => {
    Object.defineProperty(navigator, 'userAgent', { value: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15' });
    HTMLDialogElement.prototype.showModal = () => { throw new Error('Native modal used on Linux'); };
    HTMLDialogElement.prototype.close = () => { throw new Error('Native close used on Linux'); };
  });
  await context.addInitScript(fixture, { initial: defaults, scenario: { ...scenario, version: projectVersion } });
  for (const [repository, version] of [
    ['ZekerTop/ai-cli-complete-notify', baselineVersion],
    ['wenxingyu/TermPing', projectVersion],
  ]) {
    const tag = scenario.update ? "v9.8.7" : `v${version}`;
    await context.route(`https://api.github.com/repos/${repository}/releases/latest`, (route) => route.fulfill({
      json: { tag_name: tag, html_url: `https://github.com/${repository}/releases/tag/${tag}` },
    }));
  }
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(url);
  return { context, page, errors };
}

async function navigate(page, key) {
  if (await page.locator('nav [data-panel]').count()) {
    return page.locator(key === 'guide' ? '.nav-guide' : '[data-panel="'+key+'"]').click();
  }
  if (key === 'guide') return page.locator('nav button.nav-guide').click();
  const marker = String(chapters.indexOf(key)).padStart(2, '0');
  return page.locator('nav button.nav-item').filter({ has: page.locator('.nav-marker', { hasText: marker }) }).click();
}

async function measure(page) {
  return page.evaluate(() => {
    const summary = (element) => {
      const rect = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      return { x: rect.x, y: rect.y, width: rect.width, height: rect.height, font: style.font, color: style.color,
        gap: style.gap, padding: style.padding, background: style.backgroundColor, overflowY: style.overflowY,
        scrollWidth: element.scrollWidth, scrollHeight: element.scrollHeight };
    };
    return [...document.querySelectorAll('.sidebar-shell, .content-shell, .content-inner, .panel-card, main h2')].map(summary);
  });
}

async function stateScreens(browser, base, candidate) {
  const scenario = { width: 1280, height: 860, lang: 'zh-CN', theme: 'dark', failure: true };
  const loadingFrames = await Promise.all([base, candidate].map((url) => browserState(browser, url, { ...scenario, loading: true })));
  for (const { page } of loadingFrames) await page.locator('#root').getByText('Loading...', { exact: true }).waitFor();
  const loading = compare(...await Promise.all(loadingFrames.map(({ page }) => page.screenshot({ animations: 'disabled' }))));
  await writeFile(path.join(output, 'loading.png'), contactSheet(loading));
  for (const frame of loadingFrames) { assert.deepEqual(frame.errors, []); await frame.context.close(); }
  const frames = await Promise.all([base, candidate].map((url) => browserState(browser, url, scenario)));
  for (const { page } of frames) await page.getByRole('button', { name: /^(Retry|重试)$/ }).waitFor();
  const failure = compare(...await Promise.all(frames.map(({ page }) => page.screenshot({ animations: 'disabled' }))));
  for (const { page } of frames) {
    await page.getByRole('button', { name: /^(Retry|重试)$/ }).click();
    await page.locator('#quick-start-title').waitFor();
    await page.evaluate(() => window.__desktopFixture.emit('app-close-requested', null));
    await page.getByRole('dialog').waitFor();
  }
  const close = compare(...await Promise.all(frames.map(({ page }) => page.screenshot({ animations: 'disabled' }))));
  for (const frame of frames) { assert.deepEqual(frame.errors, []); await frame.context.close(); }
  await writeFile(path.join(output, 'initialization-error.png'), contactSheet(failure));
  await writeFile(path.join(output, 'close-dialog.png'), contactSheet(close));
  return { loading: loading.percent, failure: failure.percent, close: close.percent };
}

async function checkSidebar(page) {
  const sidebar = page.locator('.sidebar-shell');
  const toggle = sidebar.locator('footer .sidebar-tools:last-child button:last-child');
  for (let i = 0; i < 2; i++) {
    await toggle.scrollIntoViewIfNeeded();
    const fits = await sidebar.evaluate((el) => {
      const left = el.getBoundingClientRect().left + el.clientLeft;
      const right = left + el.clientWidth;
      const controls = el.querySelectorAll('footer, footer button, footer select');
      return getComputedStyle(el).overflowX === 'hidden' && el.scrollWidth <= el.clientWidth &&
        [...controls].every((control) => {
          const box = control.getBoundingClientRect();
          return box.left >= left - 0.5 && box.right <= right + 0.5;
        });
    });
    assert(fits, 'Sidebar or footer controls overflow at ' + page.viewportSize().width + 'px');
    await toggle.click();
  }
}

async function checkHighDpi(browser, url) {
  for (const scenario of [
    { width: 960, height: 464, dpr: 2, lang: 'zh-CN', theme: 'light' },
    { width: 960, height: 464, dpr: 2, lang: 'en', theme: 'dark' },
    { width: 440, height: 180, dpr: 4, lang: 'en', theme: 'dark' },
  ]) {
    const { context, page, errors } = await browserState(browser, url, { ...scenario, expanded: true });
    try {
      await page.locator('[data-panel]').first().waitFor();
      await checkSidebar(page);
      for (const key of ['overview', ...chapters, 'watch', 'network']) {
        await navigate(page, key);
        assert.equal(await page.locator('.watch-toggle').count(), key === 'system' ? 1 : 0);
        assert.equal(await page.locator('.panel-head [role="status"].dot').count(), ['overview', 'watch'].includes(key) ? 1 : 0);
        const active = key === 'guide' ? '.nav-guide' : '[data-panel="' + key + '"]';
        await page.locator(active + '[aria-current]').waitFor();
        assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), scenario.theme);
        assert(await page.evaluate(() => [...document.querySelectorAll('main, aside, .table-wrap')]
          .every(el => el.scrollWidth <= el.clientWidth + 1)), key + ' overflows at ' + scenario.dpr + 'x');
        const wrapped = await page.locator([
          '.brand p', '.nav-item span', '.about-facts .uppercase', '.preferences div:has(> select) > label',
          '.watch-options label > span', '.summary-settings .grid label', '.about-facts .font-semibold',
        ].join(', ')).evaluateAll(labels => labels.filter(label => {
          if (!label.offsetWidth) return false;
          const range = document.createRange();
          range.selectNodeContents(label);
          return new Set([...range.getClientRects()].map(rect => Math.round(rect.top))).size > 1;
        }).map(label => label.innerText));
        assert.deepEqual(wrapped, [], key + ' has wrapped labels at ' + scenario.width + 'px');
        if (['overview', 'sources', 'notifications'].includes(key)) {
          await page.locator(key === 'overview' ? '.toolbar button' : 'main button.link').first().click();
          const modal = page.locator('dialog[open]');
          await modal.waitFor();
          assert(await modal.evaluate(el => el.scrollWidth <= el.clientWidth + 1 &&
            el.getBoundingClientRect().bottom <= innerHeight), key + ' dialog does not fit');
          await page.keyboard.press('Escape');
        }
      }
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
}

async function checkAutomaticUpdate(browser, url) {
  for (const update of ['manual', 'portable', 'valid', 'invalid', 'offline']) {
    const { context, page, errors } = await browserState(browser, url,
      { width: 1280, height: 860, lang: 'en', theme: 'light', update });
    try {
      page.setDefaultTimeout(6000);
      await page.locator('#quick-start-title').waitFor();
      await navigate(page, 'network');
      const install = page.getByRole('button', { name: 'Install and restart' });
      const installs = () => page.evaluate(() => window.__desktopFixture.calls
        .filter(call => call.command === 'desktop_install_update').map(call => call.args.version));
      if (update === 'manual') {
        await page.getByText(/Active · TERMPING_UPDATE_PROXY/).waitFor();
        const requests = () => page.evaluate(() => window.__desktopFixture.calls
          .filter(c => c.command === 'desktop_prepare_update').map(c => c.args.download));
        assert.deepEqual(await requests(), []);
        await page.getByLabel('Manual', { exact: true }).check();
        const address = page.getByLabel('Proxy URL');
        await address.fill('http://user@localhost');
        assert.equal(await page.getByText('Test connection', { exact: true }).isDisabled(), true);
        await address.fill('http://127.0.0.1:7890');
        await page.getByText('Test connection', { exact: true }).click();
        await page.getByText('GitHub reachable · 126 ms').waitFor();
        assert.equal(await page.evaluate(() => window.__desktopFixture.calls
          .find(c => c.command === 'desktop_test_update_proxy').args.settings.updateProxyUrl), 'http://127.0.0.1:7890');
        await page.getByText('Save proxy settings', { exact: true }).click();
        await page.getByText('Proxy settings saved').waitFor();
        await navigate(page, 'about-project');
        await page.locator('main').getByText('Network & updates', { exact: true }).click();
        assert.equal(await address.inputValue(), 'http://127.0.0.1:7890');
        await page.getByText('Check for updates', { exact: true }).click();
        await page.getByText('Download and verify', { exact: true }).waitFor();
        assert.deepEqual(await requests(), [false]);
        assert.equal(await install.count(), 0);
        await page.getByText('Download and verify', { exact: true }).click();
        await install.waitFor();
        assert.deepEqual(await requests(), [false, true]);
        assert.deepEqual(await installs(), []);
        await page.getByLabel('No proxy', { exact: true }).check();
        await page.getByText('Save proxy settings', { exact: true }).click();
        await page.waitForFunction(() => window.__desktopFixture.snapshot().config.ui.updateProxyMode === 'direct');
        await page.getByLabel('Download automatically').check();
        await page.getByLabel('Check automatically').check();
        await page.waitForFunction(() => window.__desktopFixture.snapshot().config.ui.autoCheckUpdates === true &&
          window.__desktopFixture.snapshot().config.ui.autoDownloadUpdates === true);
      } else if (update === 'portable') {
        await page.getByText(/This installation requires a manual download/).waitFor();
        assert.equal(await page.getByLabel('Download automatically').isDisabled(), true);
        assert.equal(await page.getByText('Download and verify', { exact: true }).count(), 0);
        assert.equal(await install.count(), 0);
      } else if (update === 'offline') {
        await navigate(page, 'system');
        const toggle = page.locator('.watch-toggle input');
        await page.locator('.watch-toggle input:checked:enabled').waitFor();
        await page.locator('.watch-toggle label.switch').click();
        await page.locator('.watch-toggle input:not(:checked):enabled').waitFor();
        await page.evaluate(() => {
          window.__desktopFixture.emit('desktop-watch-status', { revision: 1, enabled: true, running: true, lines: [] });
          Object.defineProperty(document, 'hidden', { value: true, configurable: true });
          window.__desktopFixture.upcoming.desktop_notification_history = new Promise(() => {});
        });
        await navigate(page, 'overview');
        await page.getByText('Loading notifications…').waitFor();
        await page.getByText(/Local history request timed out/).waitFor({ timeout: 10000 });
        await page.evaluate(() => { delete window.__desktopFixture.upcoming.desktop_notification_history; });
        await page.getByRole('button', { name: 'Retry', exact: true }).click();
        await page.getByText('91 total', { exact: false }).waitFor();
        await navigate(page, 'system');
        assert.equal(await toggle.isChecked(), false);
        await page.locator('.watch-toggle label.switch').click();
        await navigate(page, 'network');
        await page.getByText(/Unable to check GitHub/).waitFor({ timeout: 18000 });
        assert.equal(await install.count(), 0);
        await navigate(page, 'system');
        await page.getByText('Watch status unknown').waitFor({ timeout: 14000 });
        await page.evaluate(() => window.__desktopFixture.emit('desktop-watch-status',
          { revision: 4, enabled: true, running: false, daemonReachable: false, lines: [] }));
        await page.getByText('Reconnecting', { exact: true }).waitFor();
        assert.equal(await toggle.isChecked(), true);
        await page.locator('.watch-toggle label.switch').click();
        await page.locator('.watch-toggle input:not(:checked):enabled').waitFor();
      } else if (update === 'invalid') {
        await page.getByText(/signature verification failed/).waitFor();
        assert.equal(await install.count(), 0);
        assert.deepEqual(await installs(), []);
      } else {
        await install.waitFor();
        assert.deepEqual(await installs(), []);
        await install.click();
        await page.getByText(/Installing the update/).waitFor();
        assert.deepEqual(await installs(), ['9.8.7']);
      }
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
}

async function checkChineseVoices(browser, url) {
  const { context, page, errors } = await browserState(browser, url,
    { width: 1040, height: 720, lang: 'zh-CN', theme: 'light' });
  try {
    page.setDefaultTimeout(6000);
    await page.locator('#quick-start-title').waitFor();
    await navigate(page, 'notifications');
    const openSound = page.locator('.channel-grid .surface-card').filter({ hasText: '声音' }).locator('.link');
    await openSound.click();
    const dialog = page.locator('dialog');
    const voices = dialog.getByRole('radio');
    assert.equal(await voices.count(), 6);
    assert(await dialog.getByRole('radio', { name: /小何/ }).isChecked());
    const lead = dialog.getByLabel('语音开头缓冲');
    const sample = dialog.getByLabel('试听内容');
    assert.equal(await lead.inputValue(), '500');
    assert.equal(await sample.locator('option').count(), 17);
    for (const source of ['gemini', 'zcode', 'opencode', 'deepseek', 'grok', 'antigravity']) {
      assert.equal(await sample.locator(`option[value="${source}-confirm"]`).count(), 1);
    }
    await dialog.getByRole('radio', { name: /鸡汤妹妹/ }).check();
    await lead.selectOption('700');
    await sample.selectOption('gemini-confirm');
    await dialog.getByRole('button', { name: '试听语音' }).click();
    await dialog.getByText('播放完成。', { exact: true }).waitFor();
    const saved = await page.evaluate(() => window.__desktopFixture.snapshot().config.channels.sound);
    assert.equal(saved.voice, 'jitangmei');
    assert.equal(saved.voiceLeadMs, 700);
    assert(await page.evaluate(() => window.__desktopFixture.calls.some(({command, args}) =>
      command === 'desktop_sound_test' && args.preview === 'voice:gemini-confirm')));
    await dialog.screenshot({ path: path.join(output, 'chinese-voices.png') });
    await page.keyboard.press('Escape');
    await openSound.click();
    assert(await dialog.getByRole('radio', { name: /鸡汤妹妹/ }).isChecked());
    assert.equal(await lead.inputValue(), '700');
    await dialog.getByLabel('语音播报', { exact: true }).uncheck();
    assert.equal(await voices.count(), 0);
    await dialog.getByLabel('语音播报', { exact: true }).check();
    await dialog.getByLabel('使用自定义提示音', { exact: true }).check();
    assert.equal(await voices.count(), 0);
    assert.deepEqual(errors, []);
  } finally {
    await context.close();
  }
}

async function checkLinuxDialogs(browser, url) {
  const { context, page, errors } = await browserState(browser, url,
    { width: 1280, height: 860, lang: 'en', theme: 'light', linux: true });
  try {
    page.setDefaultTimeout(6000);
    await page.locator('#quick-start-title').waitFor();
    assert(await page.locator('.sidebar-shell').evaluate(el => el.scrollHeight <= el.clientHeight));
    await navigate(page, 'notifications');
    const sound = page.locator('.channel-grid .surface-card').filter({ hasText: 'Sound' }).locator('.link');
    await page.evaluate(() => { window.__desktopFixture.upcoming.desktop_sound_test = new Promise(() => {}); });
    for (const action of ['Preview', 'Play test']) {
      await sound.click();
      await page.getByRole('button', { name: action, exact: true }).click();
      await page.getByText('Playing…', { exact: true }).waitFor();
      await page.waitForFunction(n => window.__desktopFixture.calls.filter(
        ({ command }) => command === 'desktop_sound_test').length === n, action === 'Preview' ? 1 : 2);
      assert(await page.getByRole('button', { name: 'Play test', exact: true }).isDisabled());
      await page.locator('dialog .dialog-close').click();
      await page.locator('dialog').waitFor({ state: 'detached' });
      assert(!await page.locator('#root').evaluate(el => el.inert));
    }
    await page.evaluate(() => { delete window.__desktopFixture.upcoming.desktop_sound_test; });
    const trigger = page.locator('.channel-grid .surface-card').filter({ hasText: 'Gotify' }).locator('.link');
    const modal = page.getByRole('dialog', { name: 'Gotify' });
    for (const action of ['close', 'cancel', 'escape', 'save', 'close']) {
      await trigger.focus();
      await trigger.click();
      await modal.waitFor();
      assert(await page.locator('#root').evaluate(el => el.inert));
      await page.keyboard.press('Shift+Tab');
      assert(await modal.locator('.primary').evaluate(el => document.activeElement === el));
      await page.keyboard.press('Tab');
      assert(await modal.locator('.dialog-close').evaluate(el => document.activeElement === el));
      const field = modal.locator('input[name=url]');
      if (action === 'save') {
        await field.fill('https://gotify.example.invalid');
        await modal.locator('.primary').click();
      } else {
        await field.fill('unsaved');
        if (action === 'close') await modal.locator('.dialog-close').click();
        if (action === 'cancel') await modal.getByText('Cancel', { exact: true }).click();
        if (action === 'escape') await page.keyboard.press('Escape');
      }
      await modal.waitFor({ state: 'detached' });
      assert(!await page.locator('#root').evaluate(el => el.inert));
      assert.notEqual(await page.evaluate(() => window.__desktopFixture.snapshot().config.channels.gotify.url), 'unsaved');
    }
    assert.equal(await page.evaluate(() => window.__desktopFixture.snapshot().config.channels.gotify.url),
      'https://gotify.example.invalid');
    await trigger.click();
    await modal.waitFor();
    await page.evaluate(() => window.__desktopFixture.emit('app-close-requested', null));
    await modal.waitFor({ state: 'detached' });
    await page.getByRole('dialog').getByText('Cancel', { exact: true }).click();
    await navigate(page, 'about-project');
    await page.getByText('Windows / macOS / Linux', { exact: true }).waitFor();
    assert.deepEqual(errors, []);
  } finally {
    await context.close();
  }
}

async function behavior(browser, url) {
  const { context, page, errors } = await browserState(browser, url, { width: 1280, height: 860, lang: 'en', theme: 'dark', expanded: true });
  const actions = [];
  await page.locator('#quick-start-title').waitFor();
  assert.equal(await page.title(), 'TermPing');
  assert.equal((await page.locator('.sidebar-title').innerText()).trim(), 'TermPing');
  await page.getByText('Terminal Task Notifications', { exact: true }).waitFor();
  actions.push('TermPing window title and sidebar');
  await page.waitForFunction(() => window.__desktopFixture.calls.some(({ command }) => command === 'desktop_watch_start'));
  await navigate(page, 'watch');
  await page.getByText('following fixture.jsonl', { exact: false }).waitFor();
  await navigate(page, 'system');
  await page.locator('.watch-toggle label.switch').click();
  await page.waitForFunction(() => window.__desktopFixture.calls.some(({ command }) => command === 'desktop_watch_stop'));
  await page.evaluate(() => window.__desktopFixture.emit('desktop-watch-status', { revision: 2, enabled: false, running: false, daemonReachable: false, lines: ['[watch] Daemon unavailable'] }));
  await navigate(page, 'watch');
  await page.getByText('Daemon unavailable', { exact: false }).waitFor();
  await page.locator('.watch-options input').first().fill('1800');
  await navigate(page, 'system');
  await page.locator('.watch-toggle label.switch').click();
  await page.waitForFunction(() => window.__desktopFixture.calls.some(({ command, args }) =>
    command === 'desktop_watch_start' && args.options.intervalMs === 1800));
  await page.evaluate(() => window.__desktopFixture.emit('desktop-watch-status', { revision: 3, enabled: true, running: true, daemonReachable: true, lines: ['[watch] recovered'] }));
  await navigate(page, 'watch');
  await page.getByText('[watch] recovered', { exact: false }).waitFor();
  actions.push('watch stopped, unavailable and recovered via desktop event');
  await navigate(page, 'overview');
  assert(await page.locator('.sidebar-shell').evaluate(el => el.scrollHeight <= el.clientHeight));
  await page.locator('tbody tr').first().click();
  await page.getByText('No content was saved for this notification.').waitFor();
  await page.keyboard.press('Escape');
  await page.locator('.toolbar select').selectOption('failed');
  await page.locator('tbody tr').click();
  await page.getByText('Rejected', {exact:true}).waitFor();
  await page.getByText('Build report', { exact: true }).waitFor();
  assert.equal(await page.locator('.reply-markdown strong').textContent(), 'Line one');
  assert.equal(await page.locator('.reply-markdown li code').textContent(), 'cargo test');
  assert.equal(await page.locator('.reply-markdown tbody td').textContent(), 'tr');
  assert.equal(await page.locator('.reply-markdown script, .reply-markdown img').count(), 0);
  assert.equal(await page.locator('.delivery-content p').textContent(), 'Line one\nLine two <script>literal</script>');
  await page.keyboard.press('Escape');
  await page.locator('.toolbar .primary').click();
  await page.locator('#notification-test').scrollIntoViewIfNeeded();
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await page.getByText('OK webhook', { exact: true }).waitFor();
  await page.keyboard.press('Escape');
  actions.push('history filtering, details and typed notification test result');
  await navigate(page, 'sources');
  await page.locator('tbody .link').first().click();
  await page.locator('dialog input[type=number]').fill('7');
  await page.locator('dialog .primary').click();
  await page.waitForFunction(() => window.__desktopFixture.snapshot().config.sources.claude.minDurationMinutes === 7);
  await navigate(page, 'notifications');
  await page.locator('.channel-grid .link').first().click();
  await page.locator('dialog textarea').fill('https://example.invalid/test');
  await page.locator('dialog .primary').click();
  await page.waitForFunction(() => window.__desktopFixture.snapshot().config.channels.webhook.urls[0] === 'https://example.invalid/test');
  actions.push('source and channel settings');
  await page.locator('.channel-grid .surface-card').filter({ hasText: 'Sound' }).locator('.link').click();
  await page.getByLabel('Use custom sound').uncheck();
  await page.getByLabel('Built-in tone').selectOption('drop');
  await page.waitForFunction(() => window.__desktopFixture.snapshot().config.channels.sound.tone === 'drop');
  assert.equal(await page.locator('dialog audio').count(), 0);
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  await page.getByText('Playback finished.', { exact: true }).waitFor();
  assert(await page.evaluate(() => window.__desktopFixture.calls.some(({ command, args }) =>
    command === 'desktop_sound_test' && args.preview === 'drop')));
  const countTests = () => page.evaluate(() => window.__desktopFixture.calls.filter(
    ({ command }) => command === 'desktop_notification_test').length);
  const beforeTest = await countTests();
  await page.getByRole('button', { name: 'Play test', exact: true }).click();
  await page.getByText('Speech was unavailable. Played the chime instead.').waitFor();
  assert.equal(await countTests(), beforeTest);
  await page.keyboard.press('Escape');
  actions.push('select and preview built-in chime');
  await page.locator('nav').getByRole('button').first().focus();
  assert.equal(await page.locator('nav').evaluate((nav) => nav.contains(document.activeElement)), true);
  actions.push('keyboard focus in sidebar');
  await navigate(page, 'system');
  const durations = page.getByRole('group', { name: 'Desktop notification duration' });
  const supportsCards = await page.evaluate(() => /Windows|Linux/i.test(navigator.userAgent));
  if (supportsCards) {
    const controls = durations.locator('select');
    await durations.waitFor();
    assert.deepEqual(await controls.evaluateAll((items) => items.map((item) => item.value)), ['0', '0', '0']);
    await controls.nth(0).selectOption('10');
    await controls.nth(2).selectOption('30');
    await page.waitForFunction(() => {
      const seconds = window.__desktopFixture.snapshot().config.channels.desktop.autoDismissSeconds;
      return seconds.complete === 10 && seconds.confirm === 0 && seconds.error === 30;
    });
    actions.push('independent desktop notification timers');
  } else {
    assert.equal(await durations.count(), 0);
  }
  await page.locator('.sidebar-shell select').selectOption('zh-CN');
  await page.waitForFunction(() => window.__desktopFixture.snapshot().config.ui.language === 'zh-CN');
  await page.getByText('终端任务提醒助手', { exact: true }).waitFor();
  if (supportsCards) {
    const group = page.getByRole('group', { name: '桌面通知停留时间' });
    await group.waitFor();
    assert.equal(await group.locator('select').first().inputValue(), '10');
  }
  await page.evaluate(() => {
    const next = window.__desktopFixture.patch({ ui: { language: 'en' }, sources: { claude: { minDurationMinutes: 5 } } });
    window.__desktopFixture.emit('desktop-config-changed', next.revision);
  });
  await page.waitForFunction(() => document.querySelector('.sidebar-shell select')?.value === 'en');
  actions.push('config patch and external revision event sync');
  await page.locator('.theme-selector').getByRole('button', { name: 'Light', exact: true }).click();
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'light' &&
    window.__desktopFixture.snapshot().config.ui.desktopTheme === 'light');
  await page.locator('.theme-selector').getByRole('button', { name: 'System', exact: true }).click();
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark');
  await page.waitForFunction(() => window.__desktopFixture.snapshot().config.ui.desktopTheme === 'system');
  await page.evaluate(() => {
    const next = window.__desktopFixture.patch({ ui: { desktopTheme: 'light' } });
    window.__desktopFixture.emit('desktop-config-changed', next.revision);
  });
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'light');
  await page.locator('.theme-selector').getByRole('button', { name: 'Dark', exact: true }).click();
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark' &&
    window.__desktopFixture.snapshot().config.ui.desktopTheme === 'dark');
  actions.push('light, system, external theme change and dark popup preference');
  await navigate(page, 'about-project');
  await page.locator('main').getByRole('heading', { name: 'TermPing', exact: true }).waitFor();
  await page.getByRole('button', { name: 'Open project repo' }).click();
  await page.waitForFunction(() => window.__desktopFixture.calls.some(({ command, args }) =>
    command === 'desktop_open' && args.target.url === 'https://github.com/wenxingyu/TermPing'));
  await navigate(page, 'network');
  await page.getByText('You are using the latest public version.').waitFor();
  actions.push('current project branding, repository link and release check');
  assert.deepEqual(errors, []);
  await context.close();
  return actions;
}

await mkdir(output, { recursive: true });
let hosted = [];
let browser;
try {
  await buildOriginal();
  hosted = await Promise.all([host(path.join(baseline, 'dist-ui')), host(candidateBundle)]);
  browser = await chromium.launch({ executablePath: chrome, headless: true });
  const comparisons = [];
  for (const scenario of [
    { name: 'desktop-dark-en', width: 1280, height: 860, lang: 'en', theme: 'dark' },
    { name: 'minimum-light-zh', width: 1040, height: 720, lang: 'zh-CN', theme: 'light', expanded: true },
  ]) {
    const frames = await Promise.all(hosted.map(({ url }) => browserState(browser, url, scenario)));
    for (const { page } of frames) await page.locator('#quick-start-title').waitFor();
    for (const key of chapters) {
      for (const { page } of frames) {
        if (key !== 'guide') await navigate(page, key);
        await page.evaluate(() => document.fonts.ready);
        if (key === 'integrations' && page === frames[0].page) await page.locator('main pre').first().waitFor({ state: 'attached' });
      }
      const [old, current] = await Promise.all(frames.map(({ page }) => measure(page)));
      const compared = compare(...await Promise.all(frames.map(({ page }) => page.screenshot({ animations: 'disabled' }))));
      const file = `${scenario.name}-${key}.png`;
      await writeFile(path.join(output, file), contactSheet(compared));
      comparisons.push({ scenario: scenario.name, page: key, file, changedPixels: compared.changed,
        percent: compared.percent, metricsEqual: JSON.stringify(old) === JSON.stringify(current), old, current });
      if (key === 'integrations' || key === 'notifications') {
        for (const { page } of frames) await page.locator('main').evaluate((main) => main.scrollTo({ top: main.scrollHeight, behavior: 'instant' }));
        const [before, after] = await Promise.all(frames.map(({ page }) => measure(page)));
        const scrolled = compare(...await Promise.all(frames.map(({ page }) => page.screenshot({ animations: 'disabled' }))));
        const bottom = `${scenario.name}-${key}-bottom.png`;
        await writeFile(path.join(output, bottom), contactSheet(scrolled));
        comparisons.push({ scenario: scenario.name, page: `${key}-bottom`, file: bottom, changedPixels: scrolled.changed,
          percent: scrolled.percent, metricsEqual: JSON.stringify(before) === JSON.stringify(after), old: before, current: after });
      }
    }
    for (const key of ['overview', 'watch']) {
      const page = frames[1].page;
      await navigate(page, key);
      if (key === 'overview') await page.locator('tbody tr').first().waitFor();
      await page.screenshot({path: path.join(output, scenario.name+'-'+key+'.png')});
    }
    await checkSidebar(frames[1].page);
    for (const frame of frames) { assert.deepEqual(frame.errors, []); await frame.context.close(); }
  }
  await writeFile(path.join(output, 'results.json'), JSON.stringify({ upstream, browser: browser.version(), comparisons }, null, 2));
  const states = await stateScreens(browser, hosted[0].url, hosted[1].url);
  await checkHighDpi(browser, hosted[1].url);
  await checkChineseVoices(browser, hosted[1].url);
  await checkLinuxDialogs(browser, hosted[1].url);
  await checkAutomaticUpdate(browser, hosted[1].url);
  const actions = await behavior(browser, hosted[1].url);
  const report = { upstream, browser: browser.version(), comparisons, states, actions };
  await writeFile(path.join(output, 'results.json'), JSON.stringify(report, null, 2));
  for (const row of comparisons) console.log(`${row.scenario}/${row.page}: ${row.percent.toFixed(3)}% pixel delta, styles and geometry ${row.metricsEqual ? 'match' : 'differ'}`);
  console.log(`Browser comparisons saved to ${output}`);
} finally {
  await browser?.close();
  for (const { server } of hosted) server.close();
  // This folder is created by this run and contains only the baseline checkout copy.
  assert(path.dirname(baseline) === scratch && path.basename(baseline).startsWith('p6-baseline-'));
  await rm(baseline, { recursive: true, force: true });
}
