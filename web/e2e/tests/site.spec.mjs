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

const USED = {
  en: {
    heading: 'Used in',
    href: 'https://srsendd.sentrixgroup.id/',
    text: 'Send files straight from one device to another. Open source, still in testing.',
  },
  id: {
    heading: 'Dipakai di',
    href: 'https://srsendd.sentrixgroup.id/id/',
    text: 'Kirim file langsung antar perangkat. Open source, masih tahap uji.',
  },
};

// Doubles the text size inside an element, as 200% text-only zoom would,
// through the CSSOM (allowed by the page's CSP).
async function doubleText(page, selector) {
  await page.evaluate((sel) => {
    const els = [document.querySelector(sel), ...document.querySelectorAll(`${sel} *`)];
    const sizes = els.map((el) => {
      const cs = getComputedStyle(el);
      return [parseFloat(cs.fontSize), cs.lineHeight];
    });
    els.forEach((el, k) => {
      const [size, line] = sizes[k];
      el.style.fontSize = `${size * 2}px`;
      if (line.endsWith('px')) el.style.lineHeight = `${parseFloat(line) * 2}px`;
    });
  }, selector);
}

async function noSidewaysScroll(page) {
  const { scroll, inner, past } = await page.evaluate(() => ({
    scroll: document.scrollingElement.scrollWidth,
    inner: window.innerWidth,
    past: [...document.querySelectorAll('#used, #used *')]
      .map((el) => el.getBoundingClientRect())
      .filter((r) => r.width > 0 && (r.left < -0.5 || r.right > document.documentElement.clientWidth + 0.5)).length,
  }));
  expect(scroll).toBeLessThanOrEqual(inner);
  expect(past).toBe(0);
}

for (const { lang, path } of PAGES) {
  test(`used in: one link to srsendd ${path}`, async ({ page }) => {
    const hosts = new Set();
    page.on('request', (r) => hosts.add(new URL(r.url()).host));
    await page.goto(path);
    await ready(page);
    const section = page.locator('#used');
    const want = USED[lang];
    await expect(section.locator('h2')).toHaveText(want.heading);
    await expect(section.locator('ul.used-list > li')).toHaveCount(1);
    const link = section.locator('a');
    await expect(link).toHaveCount(1);
    await expect(link).toHaveAttribute('href', want.href);
    await expect(link).not.toHaveAttribute('target', /.+/);
    await expect(link.locator('.used-name')).toHaveText('srsendd');
    await expect(link.locator('.used-text')).toHaveText(want.text);
    await expect(link.locator('.used-address')).toHaveText('srsendd.sentrixgroup.id');
    await expect(link.locator('svg.used-mark')).toHaveAttribute('aria-hidden', 'true');
    // No crate list, no image file, nothing loaded from another host.
    await expect(section.locator('.used-crates, code, a[href*="docs.rs"]')).toHaveCount(0);
    await expect(section.locator('img, image, use, script, iframe, [style]')).toHaveCount(0);
    expect([...hosts]).toEqual([new URL(page.url()).host]);
  });
}

test('used in: the link shows its focus', async ({ page, browserName }) => {
  await page.goto('/');
  await ready(page);
  await page.locator('#crates li:last-child a').focus();
  await page.keyboard.press(browserName === 'webkit' ? 'Alt+Tab' : 'Tab');
  const link = page.locator('#used a');
  await expect(link).toBeFocused();
  const focus = await link.evaluate((el) => {
    const cs = getComputedStyle(el);
    return { visible: el.matches(':focus-visible'), style: cs.outlineStyle, width: parseFloat(cs.outlineWidth) };
  });
  expect(focus.visible).toBe(true);
  expect(focus.style).not.toBe('none');
  expect(focus.width).toBeGreaterThanOrEqual(2);
});

test('used in: desktop and phone sizes', async ({ page }) => {
  const measure = () => page.evaluate(() => {
    const r = (sel) => document.querySelector(sel).getBoundingClientRect();
    const tile = r('.used-tile');
    const mark = r('.used-mark');
    const body = r('.used-body');
    const text = document.querySelector('.used-text');
    return {
      tile: [tile.width, tile.height],
      mark: [mark.width, mark.height],
      gap: body.left - tile.right,
      middle: Math.abs((tile.top + tile.bottom) / 2 - (body.top + body.bottom) / 2),
      top: Math.abs(tile.top - body.top),
      bg: getComputedStyle(document.querySelector('.used-tile')).backgroundColor,
      textLines: Math.round(text.getBoundingClientRect().height / parseFloat(getComputedStyle(text).lineHeight)),
    };
  });
  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: 1280, height: 900 });
    for (const path of ['/', '/id/']) {
      await page.goto(path);
      await ready(page);
      const d = await measure();
      expect(d.tile).toEqual([112, 112]);
      expect(d.mark).toEqual([70, 70]);
      expect(d.gap).toBeCloseTo(32, 0);
      expect(d.middle).toBeLessThan(1);
      expect(d.bg).toBe('rgb(11, 11, 11)');
      expect(d.textLines).toBe(1);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto('/id/');
    await ready(page);
    const p = await measure();
    expect(p.tile).toEqual([72, 72]);
    expect(p.mark).toEqual([45, 45]);
    expect(p.gap).toBeCloseTo(18, 0);
    expect(p.top).toBeLessThan(1);
    expect(p.bg).toBe('rgb(11, 11, 11)');
  }
});

for (const width of [320, 1280]) {
  test(`used in: no sideways scroll at ${width} px, also with 200% text`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    for (const path of ['/', '/id/']) {
      await page.goto(path);
      await ready(page);
      await noSidewaysScroll(page);
      await doubleText(page, '#used');
      await noSidewaysScroll(page);
    }
  });
}
