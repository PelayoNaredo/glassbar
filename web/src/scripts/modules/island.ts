/**
 * Dynamic Island demo: music pill with equalizer, card on click, volume/brightness HUD and timer,
 * driven by window events so the Control Center and search demos can talk to it.
 *   window.dispatchEvent(new CustomEvent('Glassbar:hud', { detail: { kind: 'volume', level: 0.6 } }))
 *   window.dispatchEvent(new CustomEvent('Glassbar:timer', { detail: { seconds: 300 } }))
 */
const DURATION = 214;
let pos = 62;
let playing = true;
let timerLeft = 0;
let timerTotal = 0;
const islands = new Set<HTMLElement>();
let ticker: number | undefined;

const fmtTime = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

function render() {
  for (const el of islands) {
    el.dataset.playing = String(playing);
    const seek = el.querySelector<HTMLInputElement>('.isl-seek');
    if (seek && document.activeElement !== seek) seek.value = String(pos);
    seek?.style.setProperty('--p', `${(pos / DURATION) * 100}%`);
    const cur = el.querySelector('[data-cur]');
    if (cur) cur.textContent = fmtTime(pos);
    const left = el.querySelector('[data-left]');
    if (left) left.textContent = '-' + fmtTime(DURATION - pos);
    const ico = el.querySelector('.isl-ctl-play');
    if (ico) ico.toggleAttribute('data-paused', !playing);
    const toggle = el.querySelector<HTMLElement>('[data-act="toggle"]');
    toggle?.setAttribute('aria-label', playing ? toggle.dataset.pause! : toggle.dataset.play!);
    if (timerLeft > 0) {
      el.querySelector('.isl-timer')!.textContent = fmtTime(timerLeft);
      el.style.setProperty('--t', String(timerLeft / timerTotal));
    }
  }
}

function setState(state: 'music' | 'hud' | 'timer') {
  for (const el of islands) el.dataset.state = state;
}
const baseState = () => (timerLeft > 0 ? 'timer' : 'music');

function tick() {
  if (document.hidden) return;
  if (playing) pos = pos >= DURATION ? 0 : pos + 1;
  if (timerLeft > 0) {
    timerLeft -= 1;
    if (timerLeft === 0) setState('music');
  }
  render();
}

let hudTimer: number | undefined;
function hud(kind: string, level: number) {
  for (const el of islands) {
    if (el.classList.contains('is-open')) continue;
    el.dataset.hud = kind;
    el.style.setProperty('--level', String(level));
    el.dataset.state = 'hud';
  }
  clearTimeout(hudTimer);
  hudTimer = window.setTimeout(() => setState(baseState()), 1500);
}

/** Width of the pill on hover, like media_full: 36 + title + 8 + artist + 12 + 3 × 26 + 4 (main.rs). */
function openWidth(el: HTMLElement) {
  const b = el.querySelector<HTMLElement>('.isl-wide b');
  const sm = el.querySelector<HTMLElement>('.isl-wide small');
  if (!b || !sm) return;
  const w = 36 + b.scrollWidth + 8 + sm.scrollWidth + 12 + 78 + 4;
  el.style.setProperty('--isl-open-w', `${Math.min(w, 440)}px`);
}

export default function init(el: HTMLElement) {
  islands.add(el);
  openWidth(el);
  document.fonts?.ready.then(() => openWidth(el));
  const compact = el.querySelector<HTMLButtonElement>('.isl-compact')!;
  const card = el.querySelector<HTMLElement>('.isl-card')!;
  const live = el.querySelector<HTMLElement>('[data-live]')!;
  const toggle = el.querySelector<HTMLElement>('[data-act="toggle"]')!;
  let leaveTimer: number | undefined;

  const open = (v: boolean) => {
    el.classList.toggle('is-open', v);
    compact.setAttribute('aria-expanded', String(v));
    card.inert = !v;
    if (v) {
      el.dataset.state = 'music';
      setTimeout(() => card.querySelector<HTMLElement>('[data-act="toggle"]')?.focus({ preventScroll: true }), 120);
    } else {
      el.dataset.state = baseState();
    }
  };

  compact.addEventListener('click', () => open(true));
  el.addEventListener('pointerleave', (e) => {
    if ((e as PointerEvent).pointerType !== 'mouse' || !el.classList.contains('is-open')) return;
    leaveTimer = window.setTimeout(() => open(false), 650);
  });
  el.addEventListener('pointerenter', () => clearTimeout(leaveTimer));
  document.addEventListener('pointerdown', (e) => { if (el.classList.contains('is-open') && !el.contains(e.target as Node)) open(false); });
  el.addEventListener('keydown', (e) => {
    if (!el.classList.contains('is-open')) return;
    if (e.key === 'Escape') { e.stopPropagation(); open(false); compact.focus(); }
    if (e.key === ' ' && (e.target as HTMLElement).tagName !== 'BUTTON') { e.preventDefault(); playing = !playing; render(); }
    if (e.key === 'ArrowLeft' && (e.target as HTMLElement).tagName !== 'INPUT') { pos = Math.max(0, pos - 5); render(); }
    if (e.key === 'ArrowRight' && (e.target as HTMLElement).tagName !== 'INPUT') { pos = Math.min(DURATION, pos + 5); render(); }
  });

  card.addEventListener('click', (e) => {
    const act = (e.target as Element).closest<HTMLElement>('[data-act]')?.dataset.act;
    if (!act) return;
    if (act === 'toggle') playing = !playing;
    if (act === 'back') pos = Math.max(0, pos - 15);
    if (act === 'fwd') pos = Math.min(DURATION, pos + 15);
    if (act === 'prev' || act === 'next') pos = 0;
    live.textContent = playing ? '' : toggle.dataset.play!;
    render();
  });
  el.querySelector<HTMLInputElement>('.isl-seek')!.addEventListener('input', (e) => {
    pos = Number((e.target as HTMLInputElement).value);
    render();
  });

  if (islands.size === 1) {
    window.addEventListener('Glassbar:hud', (e) => {
      const d = (e as CustomEvent).detail;
      hud(d.kind, d.level);
    });
    window.addEventListener('Glassbar:timer', (e) => {
      timerTotal = timerLeft = Math.max(1, Math.round((e as CustomEvent).detail.seconds));
      setState('timer');
      render();
    });
    ticker = window.setInterval(tick, 1000);
  }
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) playing = false;
  render();
  void ticker;
}
