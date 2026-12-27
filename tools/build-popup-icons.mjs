// Pre-render the SourceLogo assets for Win32 CreateIconFromResourceEx.
// Run with node tools/build-popup-icons.mjs after changing a source logo.
import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';

const sources = new URL('../src-ui/assets/sources/', import.meta.url);
const output = new URL('popup/', sources);
const chrome = [process.env.CHROME_BIN, 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'].find((file) => file && existsSync(file));
const browser = await chromium.launch({ executablePath: chrome, headless: true });
try {
  const page = await browser.newPage();
  await mkdir(output, { recursive: true });
  for (const file of ['codex.png', 'zcode.png', 'gemini-color.svg', 'antigravity-color.svg',
    'opencode.svg', 'deepseek.svg', 'grok.svg']) {
    const name = file.split(/[.-]/)[0];
    const mime = file.endsWith('.svg') ? 'svg+xml' : 'png';
    const bytes = await readFile(new URL(file, sources));
    const png = await page.evaluate(async ({ name, url }) => {
      const img = new Image();
      img.src = url;
      await img.decode();
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 96;
      const ctx = canvas.getContext('2d');
      ctx.imageSmoothingQuality = 'high';
      ctx.roundRect(0, 0, 96, 96, 20);
      ctx.clip();
      ctx.fillStyle = 'white';
      ctx.fillRect(0, 0, 96, 96);
      const size = name === 'codex' ? 80 * 1.6 : name === 'zcode' ? 96 : 80;
      const inset = (96 - size) / 2;
      ctx.drawImage(img, inset, inset, size, size);
      return canvas.toDataURL().split(',')[1];
    }, { name, url: 'data:image/' + mime + ';base64,' + bytes.toString('base64') });
    await writeFile(new URL(name + '.png', output), Buffer.from(png, 'base64'));
  }
} finally {
  await browser.close();
}
