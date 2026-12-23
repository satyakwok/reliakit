// Shared checks for the landing page tests.
import { expect } from '@playwright/test';

export const WIDTHS = [320, 360, 390, 430, 600, 768, 820, 1024, 1280, 1440, 1920, 2560];
export const LANDSCAPE = [
  { name: 'phone landscape', width: 844, height: 390 },
  { name: 'tablet landscape', width: 1180, height: 820 },
];
export const PAGES = [
  { lang: 'en', path: '/' },
  { lang: 'id', path: '/id/' },
];

// Fails the test on any console error or warning (a CSP violation shows up
// as one) and on any uncaught exception.
export function watchConsole(page, allow = []) {
  const problems = [];
  page.on('console', (m) => {
    if (m.type() !== 'error' && m.type() !== 'warning') return;
    const text = m.text();
    if (allow.some((re) => re.test(text))) return;
    problems.push(`${m.type()}: ${text}`);
  });
  page.on('pageerror', (e) => problems.push(`exception: ${e.message}`));
  return problems;
}

export async function ready(page) {
  await page.locator('#demo[data-ready]').waitFor();
  await page.evaluate(() => document.fonts.ready);
}

// Layout rules for the whole page at the current viewport:
// no horizontal scroll, nothing past the edges, no text cut off, touch
// targets at least 44 px, no two targets or text blocks on top of each other.
export async function checkLayout(page) {
  const report = await page.evaluate(() => {
    const out = [];
    const vw = document.documentElement.clientWidth;
    const visible = (el) => {
      const cs = getComputedStyle(el);
      if (cs.visibility === 'hidden' || cs.display === 'none') return false;
      if (el.closest('.sr-only, [aria-hidden="true"] .sizer, .sizer, [data-off]')) return false;
      const r = el.getBoundingClientRect();
      return r.width > 0 && r.height > 0;
    };
    const name = (el) => {
      const cls = typeof el.className === 'string' ? el.className : el.getAttribute('class') || '';
      return `${el.tagName.toLowerCase()}${cls ? '.' + cls.trim().split(/\s+/).join('.') : ''} "${(el.textContent || '').trim().slice(0, 30)}"`;
    };
    if (document.scrollingElement.scrollWidth > window.innerWidth) {
      out.push(`page scrolls sideways: ${document.scrollingElement.scrollWidth} > ${window.innerWidth}`);
    }
    const all = [...document.body.querySelectorAll('*')].filter((el) => el.id !== 'skip' && !el.classList.contains('skip') && visible(el));
    for (const el of all) {
      const r = el.getBoundingClientRect();
      if (r.left < -0.5 || r.right > vw + 0.5) out.push(`past the edge: ${name(el)} ${Math.round(r.left)}..${Math.round(r.right)}`);
      const cs = getComputedStyle(el);
      const clips = cs.overflowX !== 'visible' || cs.textOverflow === 'ellipsis';
      if (clips && el.scrollWidth > el.clientWidth + 1 && el.tagName !== 'HTML' && !el.classList.contains('page')) {
        out.push(`cut off: ${name(el)} ${el.scrollWidth} > ${el.clientWidth}`);
      }
    }
    const targets = all.filter((el) => el.matches('a[href], button, input, summary'));
    for (const el of targets) {
      const r = el.getBoundingClientRect();
      if (r.width < 43.5 || r.height < 43.5) out.push(`small target: ${name(el)} ${r.width.toFixed(1)}x${r.height.toFixed(1)}`);
    }
    // Blocks of text: elements with their own text, plus the drawn marks.
    const texts = all.filter((el) => [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) || el.matches('svg.mark'));
    const boxes = [...new Set([...targets, ...texts])].map((el) => ({ el, r: el.getBoundingClientRect() }));
    for (let i = 0; i < boxes.length; i += 1) {
      for (let j = i + 1; j < boxes.length; j += 1) {
        const a = boxes[i];
        const b = boxes[j];
        if (a.el.contains(b.el) || b.el.contains(a.el)) continue;
        const w = Math.min(a.r.right, b.r.right) - Math.max(a.r.left, b.r.left);
        const h = Math.min(a.r.bottom, b.r.bottom) - Math.max(a.r.top, b.r.top);
        if (w > 1 && h > 1) {
          // A mark is drawn in its box with space around it; only its
          // middle half holds ink.
          if (a.el.matches('svg.mark') && b.el.matches('svg.mark') && w < a.r.width / 2) continue;
          out.push(`overlap: ${name(a.el)} and ${name(b.el)}`);
        }
      }
    }
    return out;
  });
  expect(report, report.join('\n')).toEqual([]);
}
