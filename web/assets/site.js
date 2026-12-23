// The landing page: theme button, copy button, and the demo, which runs the
// real crates compiled to WebAssembly (web/demo). site-gen fills in TEXT and
// WASM. Without WebAssembly the page keeps the still drawn by site-gen.

const TEXT = "@@TEXT@@";
const WASM = "@@WASM@@";

const root = document.documentElement;
const t = TEXT[root.lang] || TEXT.en;
const $ = (sel, el = document) => el.querySelector(sel);
const $$ = (sel, el = document) => [...el.querySelectorAll(sel)];

const STEP = 100;
const END = 1400;
const CRATES = { circuit: 'circuit', retry: 'retry', limit: 'ratelimit', secret: 'secret' };
const BACKOFFS = ['constant', 'fibonacci', 'exponential'];
const reduced = matchMedia('(prefers-reduced-motion: reduce)');

// Theme: follows the device until the button is used.
const dark = matchMedia('(prefers-color-scheme: dark)');
const themeButton = $('.theme');
const effective = () => root.getAttribute('data-theme') || (dark.matches ? 'dark' : 'light');
function labelTheme() {
  const isDark = effective() === 'dark';
  const d = themeButton.dataset;
  themeButton.textContent = isDark ? d.light : d.dark;
  themeButton.setAttribute('aria-label', isDark ? d.lightName : d.darkName);
}
themeButton.addEventListener('click', () => {
  const next = effective() === 'dark' ? 'light' : 'dark';
  root.setAttribute('data-theme', next);
  try {
    localStorage.setItem('reliakit-theme', next);
    localStorage.setItem('mdbook-theme', next === 'dark' ? 'navy' : 'light');
  } catch (e) {
    // Storage can be blocked; the choice lasts for this page.
  }
  labelTheme();
});
dark.addEventListener('change', labelTheme);
labelTheme();

// Announcements for screen readers, never while the demo plays by itself.
const announcer = $('[data-announce]');
let announceTimer = 0;
function announce(text) {
  clearTimeout(announceTimer);
  announceTimer = setTimeout(() => { announcer.textContent = text; }, 250);
}

// Copy the cargo add line.
const copyButton = $('.copy');
const addNow = $('[data-add-now]');
let copyTimer = 0;
copyButton.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(addNow.textContent);
  } catch (e) {
    // No clipboard access: select the line so it can be copied by hand.
    const range = document.createRange();
    range.selectNodeContents(addNow);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    return;
  }
  copyButton.textContent = copyButton.dataset.copied;
  announce(copyButton.dataset.copied);
  clearTimeout(copyTimer);
  copyTimer = setTimeout(() => { copyButton.textContent = copyButton.dataset.copy; }, 1500);
});

// The demo.
async function load() {
  const response = await fetch(WASM);
  if (!response.ok) throw new Error('demo: ' + response.status);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
  return instance.exports;
}

let x;
try {
  x = await load();
} catch (e) {
  root.classList.add('no-demo');
}
if (x) start(x);

function fill(template, n, d) {
  return template.replace('{n}', String(n)).replace('{d}', String(d));
}

// Results of the crates, decoded as the exports document them.
function circuitCalls(threshold, cooldown) {
  const calls = [];
  for (let n = 0; n * STEP <= END; n += 1) {
    const r = x.circuit(threshold, cooldown, n) >>> 0;
    calls.push({ at: n * STEP, kind: ['ok', 'fail', 'no', 'no'][r & 3], probe: (r & 4) !== 0, state: (r >>> 4) & 3 });
  }
  return calls;
}
function circuitSpans(calls) {
  const names = ['Closed', 'Open', 'HalfOpen'];
  const spans = [];
  let state = 0;
  let from = 0;
  for (const c of calls) {
    if (c.state !== state) {
      if (c.at > from) spans.push({ from, to: c.at, label: names[state] });
      state = c.state;
      from = c.at;
    }
  }
  spans.push({ from, to: END, label: names[state] });
  return spans;
}
function retryAttempts(kind) {
  const out = [];
  for (let i = 0; ; i += 1) {
    const r = x.retry_attempt(kind, i) >>> 0;
    if (r === 0xFFFFFFFF) return out;
    out.push({ at: r & 0xFFFFFF, ok: ((r >>> 24) & 1) === 1 });
  }
}
function limiterCalls(capacity, refill) {
  const out = [];
  for (let n = 0; n * STEP <= END; n += 1) {
    const r = x.limiter(capacity, refill, n) >>> 0;
    out.push({ at: n * STEP, ok: (r & 1) === 1, left: (r >>> 1) & 127, wait: r >>> 8 });
  }
  return out;
}
function logLine(wrapped) {
  let s = '';
  for (let i = 0; i < 64; i += 1) {
    const b = x.log_byte(wrapped, i) >>> 0;
    if (b === 0) break;
    s += String.fromCharCode(b);
  }
  return s;
}

// The same rules as site-gen's demo.rs; the browser tests compare the two.
function circuitStory(threshold, calls, now) {
  const last = calls.filter((c) => c.at <= now).pop() || calls[0];
  if (last.kind === 'no') return t.rejected;
  if (last.probe) return last.kind === 'ok' ? t.probeOk : t.probeFail;
  if (last.kind === 'fail') return threshold === 1 ? t.failOne : fill(t.failMany, threshold, 0);
  return t.ok;
}
function retryStory(attempts, now) {
  let i = 0;
  attempts.forEach((a, k) => { if (a.at <= now) i = k; });
  const a = attempts[i];
  if (a.ok) return fill(t.retryOk, i + 1, 0);
  const next = attempts[i + 1];
  return next ? fill(t.retryFail, i + 1, next.at - a.at) : t.retryEnd;
}
function limiterStory(calls, now) {
  const c = calls[Math.min(Math.floor(now / STEP), calls.length - 1)];
  return c.ok ? t.allow : fill(t.deny, 0, c.wait);
}

function start() {
  const panel = $('#demo');
  const s = {
    tab: 'circuit', now: END, playing: false,
    threshold: 3, cooldown: 500, backoff: 'exponential', capacity: 3, refill: 200, wrapped: 'Secret',
  };
  const el = {
    tabs: $$('.tab', panel),
    picks: $$('.pick', panel),
    timed: $('[data-view="timed"]', panel),
    log: $('[data-view="secret"]', panel),
    sets: $$('.set', panel),
    labels: $$('.rows .row-label', panel),
    service: $('.service', panel),
    calls: $('.calls', panel),
    spans: $('.spans', panel),
    rows: $('.rows', panel),
    now: $('.now', panel),
    slider: $('.slider', panel),
    play: $('.play', panel),
    clock: $('[data-now]', panel),
    story: $('[data-story]', panel),
    code: $('[data-code] code', panel),
    leak: $('.leak', panel),
  };
  let model = null;
  let frame = 0;

  const setOff = (node, off) => {
    node.toggleAttribute('data-off', off);
    node.inert = off;
  };

  function svgMark(kind, at) {
    const shape = kind === 'ok' ? '<circle cx="12" cy="12" r="6"/>'
      : kind === 'fail' ? '<path d="M6 6L18 18M18 6L6 18"/>' : '<path d="M6 12H18"/>';
    const tmp = document.createElement('div');
    tmp.innerHTML = '<svg class="mark ' + kind + ' at' + at / STEP + '" width="24" height="24" viewBox="0 0 24 24" focusable="false">' + shape + '</svg>';
    return tmp.firstChild;
  }
  function spanEl(span) {
    const d = document.createElement('div');
    d.className = 'span at' + span.from / STEP + ' w' + (span.to - span.from) / STEP;
    if (span.open) d.classList.add('open');
    if (span.label === 'false') d.classList.add('false');
    d.dataset.label = span.to - span.from <= STEP ? '' : span.label;
    d.dataset.from = span.from;
    d.textContent = d.dataset.label;
    return d;
  }

  // Rebuild the timeline when the crate or a setting changes.
  function build() {
    const tab = s.tab;
    const rows = { circuit: [t.service, t.calls, t.state], retry: [t.service, t.calls, t.waits], limit: [t.tokens, t.requests, t.answer] }[tab];
    if (rows) rows.forEach((label, i) => { el.labels[i].textContent = label; });
    el.service.replaceChildren();
    el.calls.replaceChildren();
    el.spans.replaceChildren();
    model = { tab, marks: [], spans: [], levels: [] };

    if (tab === 'circuit' || tab === 'retry') {
      const down = document.createElement('div');
      down.className = 'down ' + (tab === 'circuit' ? 'down-circuit' : 'down-retry');
      const label = document.createElement('span');
      label.textContent = t.down;
      down.append(label);
      el.service.append(down);
    }
    if (tab === 'circuit') {
      const calls = circuitCalls(s.threshold, s.cooldown);
      model.calls = calls;
      model.marks = calls.map((c) => ({ at: c.at, kind: c.kind }));
      model.spans = circuitSpans(calls).map((sp) => ({ ...sp, open: sp.label === 'Open' }));
    } else if (tab === 'retry') {
      const attempts = retryAttempts(BACKOFFS.indexOf(s.backoff));
      model.attempts = attempts;
      model.marks = attempts.map((a) => ({ at: a.at, kind: a.ok ? 'ok' : 'fail' }));
      for (let i = 0; i + 1 < attempts.length; i += 1) {
        model.spans.push({ from: attempts[i].at, to: attempts[i + 1].at, label: String(attempts[i + 1].at - attempts[i].at) });
      }
    } else if (tab === 'limit') {
      const calls = limiterCalls(s.capacity, s.refill);
      model.lcalls = calls;
      model.marks = calls.map((c) => ({ at: c.at, kind: c.ok ? 'ok' : 'no' }));
      for (const c of calls.slice(0, -1)) {
        const lv = document.createElement('div');
        lv.className = 'lv at' + c.at / STEP;
        lv.style.height = Math.round((c.left / s.capacity) * 26) + 'px';
        el.service.append(lv);
        model.levels.push({ at: c.at, node: lv });
        const label = c.ok ? 'true' : 'false';
        const prev = model.spans[model.spans.length - 1];
        if (prev && prev.label === label) prev.to = c.at + STEP;
        else model.spans.push({ from: c.at, to: c.at + STEP, label });
      }
    }
    for (const m of model.marks) {
      m.node = svgMark(m.kind, m.at);
      el.calls.append(m.node);
    }
    for (const sp of model.spans) {
      sp.node = spanEl(sp);
      el.spans.append(sp.node);
    }
    fitLabels();

    if (tab === 'secret') {
      const safe = s.wrapped === 'Secret';
      el.leak.textContent = logLine(safe ? 1 : 0);
      el.leak.classList.toggle('safe', safe);
    }
    setOff(el.timed, tab === 'secret');
    setOff(el.log, tab !== 'secret');
    el.sets.forEach((set) => setOff(set, set.dataset.set !== tab));
    el.tabs.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === tab)));
    el.picks.forEach((b) => b.setAttribute('aria-pressed', String(String(s[b.dataset.key]) === b.dataset.value)));
    $('[data-add-crate]').textContent = 'reliakit-' + CRATES[tab];
  }

  // A label that does not fit its span is left out rather than cut off.
  function fitLabels() {
    for (const sp of model.spans) {
      const node = sp.node;
      node.textContent = node.dataset.label;
      if (node.scrollWidth > node.clientWidth) node.textContent = '';
    }
  }
  new ResizeObserver(() => { if (model) fitLabels(); }).observe(el.rows);

  function story() {
    const now = s.now;
    if (s.tab === 'circuit') return circuitStory(s.threshold, model.calls, now);
    if (s.tab === 'retry') return retryStory(model.attempts, now);
    if (s.tab === 'limit') return limiterStory(model.lcalls, now);
    return s.wrapped === 'Secret' ? t.secret : t.plain;
  }
  function code() {
    const now = String(s.now);
    if (s.tab === 'circuit') return ['let mut cb = CircuitBreaker::new(' + s.threshold + ', ' + s.cooldown + ');\nif cb.allow(', now, ') {\n    // make the call\n}'];
    if (s.tab === 'retry') return ['let ms = Duration::from_millis(100);\nlet policy = RetryPolicy::new(\n    5, Backoff::', s.backoff === 'exponential' ? 'exponential(ms, 2)' : s.backoff + '(ms)', '\n);'];
    if (s.tab === 'limit') return ['let mut rl = RateLimiter::new(' + s.capacity + ', 1, ' + s.refill + ');\nif rl.try_acquire_one(', now, ') {\n    // handle the request\n}'];
    return ['let api_key = ', s.wrapped === 'Secret' ? 'Secret::new("demo-key-1234")' : 'String::from("demo-key-1234")', ';\nprintln!("api key: {api_key}");'];
  }

  // Redraw what depends on the time.
  function draw() {
    const now = s.now;
    for (const m of model.marks) m.node.classList.toggle('later', m.at > now);
    for (const lv of model.levels) lv.node.classList.toggle('later', lv.at > now);
    for (const sp of model.spans) {
      const past = sp.from <= now;
      sp.node.classList.toggle('hot', Boolean(sp.open) && past);
      sp.node.classList.toggle('later', !past && !sp.open);
    }
    el.now.style.left = (now / END) * 100 + '%';
    el.slider.value = String(now);
    el.slider.setAttribute('aria-valuetext', now + ' ms');
    el.clock.textContent = String(now);
    const [a, b, c] = code();
    const hl = document.createElement('span');
    hl.className = 'hl';
    hl.textContent = b;
    el.code.replaceChildren(a, hl, c);
    const text = story();
    el.story.textContent = text;
    el.play.textContent = s.playing ? t.pause : now >= END ? t.replay : t.play;
    return text;
  }

  function stop() {
    cancelAnimationFrame(frame);
    s.playing = false;
  }
  // Plays from `from` to the end: 10 ms of the timeline every 40 ms.
  function play(from) {
    stop();
    s.playing = true;
    s.now = from;
    const t0 = performance.now();
    const tick = (ts) => {
      // The first frame's time can be a little before t0.
      s.now = Math.min(END, from + Math.max(0, Math.floor((ts - t0) / 40)) * 10);
      if (s.now >= END) s.playing = false;
      draw();
      if (s.playing) frame = requestAnimationFrame(tick);
    };
    draw();
    frame = requestAnimationFrame(tick);
  }
  // A change made by the user: draw it and tell screen readers.
  function changed() {
    announce(draw());
  }

  el.tabs.forEach((b) => b.addEventListener('click', () => {
    s.tab = b.dataset.tab;
    stop();
    build();
    if (s.tab !== 'secret' && !reduced.matches) {
      play(0);
    } else {
      if (s.tab !== 'secret') s.now = 620;
      changed();
    }
  }));
  el.picks.forEach((b) => b.addEventListener('click', () => {
    const v = b.dataset.value;
    s[b.dataset.key] = /^\d+$/.test(v) ? Number(v) : v;
    build();
    changed();
  }));
  el.slider.addEventListener('input', () => {
    stop();
    s.now = Number(el.slider.value);
    changed();
  });
  el.play.addEventListener('click', () => {
    if (s.playing) {
      stop();
      changed();
    } else {
      play(s.now >= END ? 0 : s.now);
    }
  });

  build();
  if (reduced.matches) {
    s.now = 620;
    draw();
  } else {
    play(0);
  }
  panel.dataset.ready = '';
}
