// Every width, both landscape sizes, both languages and both themes.
import { test, expect } from '@playwright/test';
import { WIDTHS, LANDSCAPE, PAGES, watchConsole, ready, checkLayout } from './helpers.mjs';

const SIZES = [
  ...WIDTHS.map((width) => ({ name: `${width}`, width, height: width < 600 ? 800 : 900 })),
  ...LANDSCAPE,
];

for (const size of SIZES) {
  for (const scheme of ['light', 'dark']) {
    test(`layout ${size.name} ${scheme}`, async ({ browser }) => {
      const context = await browser.newContext({
        viewport: { width: size.width, height: size.height },
        colorScheme: scheme,
        reducedMotion: 'reduce',
      });
      const page = await context.newPage();
      const problems = watchConsole(page);
      for (const { path, lang } of PAGES) {
        await page.goto(path);
        await ready(page);
        await expect(page.locator('html')).toHaveAttribute('lang', lang);
        // Every crate tab, so each demo view is measured too.
        for (const tab of ['circuit', 'retry', 'limit', 'secret']) {
          await page.locator(`.tab[data-tab="${tab}"]`).click();
          await checkLayout(page);
        }
      }
      expect(problems).toEqual([]);
      await context.close();
    });
  }
}

// WCAG reflow: 1280 px at 200% zoom is a 640 px wide viewport.
test('usable at 200% zoom', async ({ browser }) => {
  const context = await browser.newContext({
    viewport: { width: 640, height: 400 }, deviceScaleFactor: 2, reducedMotion: 'reduce',
  });
  const page = await context.newPage();
  for (const { path } of PAGES) {
    await page.goto(path);
    await ready(page);
    await checkLayout(page);
    for (const sel of ['.tab[data-tab="retry"]', '.pick[data-value="fibonacci"]', '.play', '.theme']) {
      await page.locator(sel).click();
    }
    await expect(page.locator('[data-code]')).toContainText('fibonacci');
  }
  await context.close();
});
