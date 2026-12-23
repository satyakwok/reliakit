// The demo runs the real crates compiled to WebAssembly. Its results must be
// the ones the same crates give natively (fixture.json, written by site-gen).
import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { watchConsole, ready } from './helpers.mjs';

const fixture = JSON.parse(readFileSync(new URL('../fixture.json', import.meta.url), 'utf8'));

test.use({ reducedMotion: 'reduce' });

test('wasm exports match the native crates', async ({ page }) => {
  await page.goto('/');
  await ready(page);
  const got = await page.evaluate(async () => {
    const url = performance.getEntriesByType('resource').map((e) => e.name).find((n) => n.endsWith('.wasm'));
    const { instance } = await WebAssembly.instantiate(await (await fetch(url)).arrayBuffer());
    const x = instance.exports;
    const out = { circuit: {}, limiter: {}, retry: [], log: [], imports: WebAssembly.Module.imports(new WebAssembly.Module(await (await fetch(url)).arrayBuffer())).length };
    for (const t of [1, 3, 5]) for (const c of [200, 500, 800]) {
      out.circuit[`${t},${c}`] = [...Array(15).keys()].map((n) => x.circuit(t, c, n) >>> 0);
    }
    for (const c of [1, 3, 5]) for (const r of [200, 400]) {
      out.limiter[`${c},${r}`] = [...Array(15).keys()].map((n) => x.limiter(c, r, n) >>> 0);
    }
    for (let k = 0; k < 3; k += 1) out.retry.push([...Array(8).keys()].map((i) => x.retry_attempt(k, i) >>> 0));
    for (let w = 0; w < 2; w += 1) {
      let s = '';
      for (let i = 0; i < 64; i += 1) { const b = x.log_byte(w, i) >>> 0; if (!b) break; s += String.fromCharCode(b); }
      out.log.push(s);
    }
    return out;
  });
  expect(got.imports).toBe(0);
  expect(got.circuit).toEqual(fixture.circuit);
  expect(got.limiter).toEqual(fixture.limiter);
  expect(got.retry).toEqual(fixture.retry);
  expect(got.log).toEqual(fixture.log);
});

const SETTINGS = [
  ...[1, 3, 5].flatMap((t) => [200, 500, 800].map((c) => ({ tab: 'circuit', picks: { threshold: t, cooldown: c }, key: `circuit ${t},${c}` }))),
  ...['constant', 'fibonacci', 'exponential'].map((b) => ({ tab: 'retry', picks: { backoff: b }, key: `retry ${b}` })),
  ...[1, 3, 5].flatMap((c) => [200, 400].map((r) => ({ tab: 'limit', picks: { capacity: c, refill: r }, key: `limit ${c},${r}` }))),
];

for (const lang of ['en', 'id']) {
  test(`every setting tells the native story at every 10 ms (${lang})`, async ({ page }) => {
    const problems = watchConsole(page);
    await page.goto(lang === 'en' ? '/' : '/id/');
    await ready(page);
    for (const s of SETTINGS) {
      await page.locator(`.tab[data-tab="${s.tab}"]`).click();
      for (const [key, value] of Object.entries(s.picks)) {
        const pick = page.locator(`.pick[data-key="${key}"][data-value="${value}"]`);
        await pick.click();
        await expect(pick).toHaveAttribute('aria-pressed', 'true');
        await expect(page.locator('[data-code]')).toContainText(String(value));
      }
      const stories = await page.evaluate(() => {
        const slider = document.querySelector('.slider');
        const story = document.querySelector('[data-story]');
        const out = [];
        for (let now = 0; now <= 1400; now += 10) {
          slider.value = String(now);
          slider.dispatchEvent(new Event('input', { bubbles: true }));
          out.push(story.textContent);
        }
        return out;
      });
      expect(stories, s.key).toEqual(fixture.stories[lang][s.key]);
    }
    for (const wrapped of ['String', 'Secret']) {
      await page.locator('.tab[data-tab="secret"]').click();
      await page.locator(`.pick[data-key="wrapped"][data-value="${wrapped}"]`).click();
      await expect(page.locator('.leak')).toHaveText(fixture.log[wrapped === 'Secret' ? 1 : 0]);
      await expect(page.locator('[data-code]')).toContainText(wrapped === 'Secret' ? 'Secret::new' : 'String::from');
      await expect(page.locator('[data-add-crate]')).toHaveText('reliakit-secret');
    }
    expect(problems).toEqual([]);
  });
}

test('reduced motion: no autoplay, starts at 620 ms', async ({ page }) => {
  await page.goto('/');
  await ready(page);
  await page.waitForTimeout(500);
  await expect(page.locator('[data-now]')).toHaveText('620');
  await expect(page.locator('.slider')).toHaveValue('620');
});

test.describe('with motion', () => {
  test.use({ reducedMotion: 'no-preference' });

  test('plays once to 1400 ms, pauses, replays', async ({ page }) => {
    await page.goto('/');
    await ready(page);
    const play = page.locator('.play');
    await expect(play).toHaveText('Pause');
    // While it plays by itself nothing is announced.
    await page.waitForTimeout(500);
    await expect(page.locator('[data-announce]')).toHaveText('');
    await play.click();
    const paused = Number(await page.locator('[data-now]').textContent());
    await page.waitForTimeout(300);
    await expect(page.locator('[data-now]')).toHaveText(String(paused));
    await expect(play).toHaveText('Play');
    await play.click();
    await expect(page.locator('[data-now]')).toHaveText('1400', { timeout: 10000 });
    await expect(play).toHaveText('Replay');
    await play.click();
    await expect(play).toHaveText('Pause');
  });
});

test.describe('touch', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test('tapping the slider moves the time', async ({ page }) => {
    await page.goto('/');
    await ready(page);
    await page.locator('.slider').scrollIntoViewIfNeeded();
    const box = await page.locator('.slider').boundingBox();
    await page.touchscreen.tap(box.x + box.width * 0.2, box.y + box.height / 2);
    const now = Number(await page.locator('.slider').inputValue());
    expect(now).toBeGreaterThan(100);
    expect(now).toBeLessThan(500);
    await expect(page.locator('[data-now]')).toHaveText(String(now));
  });

  test('dragging the slider by touch', async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'Real touch drags need the Chrome DevTools Protocol.');
    await page.goto('/');
    await ready(page);
    const slider = page.locator('.slider');
    await slider.scrollIntoViewIfNeeded();
    const box = await slider.boundingBox();
    const y = box.y + box.height / 2;
    const thumb = box.x + box.width * (620 / 1400);
    const cdp = await page.context().newCDPSession(page);
    const touch = (type, x) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }] });
    await touch('touchStart', thumb);
    for (let i = 1; i <= 10; i += 1) await touch('touchMove', thumb + ((box.x + box.width * 0.95 - thumb) * i) / 10);
    await touch('touchEnd');
    const now = Number(await slider.inputValue());
    expect(now).toBeGreaterThan(1200);
    await expect(page.locator('[data-now]')).toHaveText(String(now));
  });
});
