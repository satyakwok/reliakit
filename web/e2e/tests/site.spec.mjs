// Accessibility, keyboard, themes, languages, fallbacks and the docs URLs.
import { test, expect } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { PAGES, watchConsole, ready, checkLayout } from './helpers.mjs';

test.use({ reducedMotion: 'reduce' });

for (const { lang, path } of PAGES) {
  for (const scheme of ['light', 'dark']) {
    for (const width of [390, 1280]) {
      test(`axe ${lang} ${scheme} ${width}`, async ({ page }) => {
        await page.setViewportSize({ width, height: 900 });
        await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' });
        await page.goto(path);
        await ready(page);
        for (const tab of ['circuit', 'secret']) {
          await page.locator(`.tab[data-tab="${tab}"]`).click();
          const result = await new AxeBuilder({ page })
            .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'])
            .analyze();
          expect(result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(' ')}`)).toEqual([]);
        }
      });
    }
  }

  test(`head of ${path}`, async ({ page }) => {
    await page.goto(path);
    const site = 'https://reliakit.satyakwok.dev';
    await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', site + path);
    await expect(page.locator('link[hreflang="en"]')).toHaveAttribute('href', site + '/');
    await expect(page.locator('link[hreflang="id"]')).toHaveAttribute('href', site + '/id/');
    await expect(page.locator('link[hreflang="x-default"]')).toHaveAttribute('href', site + '/');
    await expect(page.locator('meta[property="og:image"]')).toHaveAttribute('content', site + '/site/og.png');
    await expect(page.locator('meta[name="description"]')).toHaveAttribute('content', /.{50,}/);
    const csp = await page.locator('meta[http-equiv="Content-Security-Policy"]').getAttribute('content');
    expect(csp).toContain("script-src 'self' 'wasm-unsafe-eval'");
    expect(csp).toContain("style-src 'self';");
    // No inline style or script in the HTML as served.
    const html = await (await page.request.get(path)).text();
    expect(html).not.toMatch(/<style|\sstyle=|<script(?![^>]*\ssrc=)/);
  });
}

test('keyboard: skip link, header, demo', async ({ page, browserName }) => {
  await page.goto('/');
  await ready(page);
  // WebKit only tabs to links with the "Press Tab to highlight each item"
  // setting; buttons and inputs are reachable either way.
  const tab = browserName === 'webkit' ? 'Alt+Tab' : 'Tab';
  await page.keyboard.press(tab);
  await expect(page.locator('.skip')).toBeFocused();
  await expect(page.locator('.skip')).toBeInViewport();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/#main$/);

  const retry = page.locator('.tab[data-tab="retry"]');
  await retry.focus();
  await page.keyboard.press('Enter');
  await expect(retry).toHaveAttribute('aria-pressed', 'true');
  const outline = await retry.evaluate((el) => getComputedStyle(el).outlineStyle);
  expect(outline).not.toBe('none');

  await page.locator('.tab[data-tab="circuit"]').focus();
  await page.keyboard.press('Space');
  const slider = page.locator('.slider');
  await slider.focus();
  await page.keyboard.press('Home');
  await expect(slider).toHaveValue('0');
  await expect(slider).toHaveAttribute('aria-valuetext', '0 ms');
  await page.keyboard.press('ArrowRight');
  await expect(slider).toHaveValue('10');
  await page.keyboard.press('End');
  await expect(page.locator('[data-now]')).toHaveText('1400');
  // A change made by hand is read out.
  await expect(page.locator('[data-announce]')).not.toHaveText('');

  const theme = page.locator('.theme');
  await theme.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
});

test('theme follows the device until the button overrides it', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/');
  const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  expect(await bg()).toBe('rgb(8, 20, 36)');
  await expect(page.locator('.theme')).toHaveText('Light');
  await page.emulateMedia({ colorScheme: 'light' });
  expect(await bg()).toBe('rgb(255, 255, 255)');
  await expect(page.locator('.theme')).toHaveText('Dark');

  await page.locator('.theme').click();
  expect(await bg()).toBe('rgb(8, 20, 36)');
  await page.reload();
  expect(await bg()).toBe('rgb(8, 20, 36)');
  expect(await page.evaluate(() => localStorage.getItem('mdbook-theme'))).toBe('navy');
  // The docs open in the same theme.
  await page.goto('/introduction.html');
  await expect(page.locator('html')).toHaveClass(/navy/);
  const docsBg = await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor);
  expect(docsBg).toBe('rgb(8, 20, 36)');
});

test('language switch is a link both ways', async ({ page }) => {
  await page.goto('/');
  await page.locator('.lang').click();
  await expect(page).toHaveURL(/\/id\/$/);
  await expect(page.locator('html')).toHaveAttribute('lang', 'id');
  await expect(page.locator('h1')).toContainText('Rust yang andal');
  await page.locator('.lang').click();
  await expect(page).toHaveURL(/\/$/);
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
});

test('copy button copies the cargo line', async ({ page, browserName, context }) => {
  test.skip(browserName !== 'chromium', 'Clipboard permissions can only be granted in Chromium.');
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto('/');
  await ready(page);
  await page.locator('.tab[data-tab="limit"]').click();
  await page.locator('.copy').click();
  await expect(page.locator('.copy')).toHaveText('Copied');
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('cargo add reliakit-ratelimit');
});

for (const { path } of PAGES) {
  test(`JavaScript off ${path}`, async ({ browser }) => {
    for (const width of [320, 1280]) {
      const context = await browser.newContext({ javaScriptEnabled: false, viewport: { width, height: 900 } });
      const page = await context.newPage();
      await page.goto(path);
      await expect(page.locator('.mark')).toHaveCount(15);
      await expect(page.locator('.span.hot')).toHaveText('Open');
      await expect(page.locator('[data-now]')).toHaveText('1400');
      for (const sel of ['.tabs', '.slider', '.play', '.copy', '.theme', '.controls']) {
        await expect(page.locator(sel).first()).toBeHidden();
      }
      await expect(page.locator('.lang')).toBeVisible();
      await checkLayout(page);
      await context.close();
    }
  });

  test(`WebAssembly blocked ${path}`, async ({ page }) => {
    const problems = watchConsole(page, [/wasm|WebAssembly|Failed to load resource|NS_ERROR|blocked/i]);
    await page.route('**/*.wasm', (route) => route.abort());
    await page.goto(path);
    await expect(page.locator('html')).toHaveClass(/no-demo/);
    await expect(page.locator('.mark')).toHaveCount(15);
    for (const sel of ['.tabs', '.slider', '.play', '.controls']) {
      await expect(page.locator(sel).first()).toBeHidden();
    }
    // The theme button still works without the demo.
    await page.locator('.theme').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', /dark|light/);
    await checkLayout(page);
    expect(problems).toEqual([]);
  });
}

test('every docs URL still works', async ({ request }) => {
  const paths = [
    '/introduction.html', '/ai-agents.html', '/llms.txt', '/llms-full.txt', '/CNAME',
    '/sitemap.xml', '/robots.txt', '/site/og.png', '/site/favicon.svg',
  ];
  for (const p of paths) {
    const res = await request.get(p);
    expect(res.status(), p).toBe(200);
  }
  const sitemap = await (await request.get('/sitemap.xml')).text();
  const docs = [...sitemap.matchAll(/<loc>https:\/\/reliakit\.satyakwok\.dev(\/[^<]*)<\/loc>/g)].map((m) => m[1]);
  expect(docs.some((p) => p.startsWith('/crates/'))).toBe(true);
  expect(docs.some((p) => p.startsWith('/cookbook/'))).toBe(true);
  for (const p of docs) {
    expect((await request.get(p)).status(), p).toBe(200);
  }
  expect(await (await request.get('/robots.txt')).text()).toContain('Sitemap: https://reliakit.satyakwok.dev/sitemap.xml');
});

test('Docs link goes to the introduction', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'Docs', exact: true }).click();
  await expect(page).toHaveURL(/\/introduction\.html$/);
});

for (const { lang, path } of PAGES) {
  test(`used in srsendd ${path}`, async ({ page }) => {
    await page.goto(path);
    const section = page.locator('#used');
    await expect(section.locator('h2')).toHaveText(lang === 'id' ? 'Dipakai di' : 'Used in');
    const link = section.locator('.used-item a');
    await expect(link).toHaveText('srsendd');
    await expect(link).toHaveAttribute('href', lang === 'id' ? 'https://srsendd.sentrixgroup.id/id/' : 'https://srsendd.sentrixgroup.id/');
    // A plain link in the same tab: no target, no script, no external image.
    await expect(link).not.toHaveAttribute('target', /.+/);
    await expect(section.locator('img, script, iframe')).toHaveCount(0);
    const crates = await section.locator('.used-crates code').allTextContents();
    expect(crates).toEqual(['codec', 'derive', 'validate', 'timeout', 'retry', 'backoff', 'bulkhead', 'ratelimit'].map((c) => `reliakit-${c}`));
    await expect(section.getByText(lang === 'id' ? 'Masih pre-release' : 'It is pre-release')).toBeVisible();
  });
}
