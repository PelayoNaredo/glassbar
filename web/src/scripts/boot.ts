/**
 * Always-loaded script (small). Wires the menu bar, clock, theme/accent controls and search shortcut,
 * then hydrates interactive demos only when they scroll into view (the `client:visible` idea without
 * a UI framework: each demo is a plain module, code-split and imported on demand).
 */
import { applyAccent, applyTheme, currentAccent, currentTheme, onPrefsChange } from './prefs';
import { initMenus } from './menus';

const loaders: Record<string, () => Promise<{ default: (el: HTMLElement) => void }>> = {
  island: () => import('./modules/island'),
  spotlight: () => import('./modules/spotlight'),
  dock: () => import('./modules/dock'),
  cc: () => import('./modules/controlcenter'),
  widgets: () => import('./modules/widgets'),
  compare: () => import('./modules/compare'),
  counters: () => import('./modules/counters'),
  story: () => import('./modules/story'),
  stars: () => import('./modules/stars'),
};

const started = new WeakSet<Element>();
export function hydrate(el: HTMLElement) {
  if (started.has(el)) return Promise.resolve();
  started.add(el);
  const name = el.dataset.island!;
  return loaders[name]?.().then((m) => m.default(el)).catch((e) => console.warn('[Glassbar] demo failed', name, e));
}

function lazyIslands() {
  const els = [...document.querySelectorAll<HTMLElement>('[data-island]')].filter((e) => e.dataset.spotMode !== 'dialog');
  if (!('IntersectionObserver' in window)) return els.forEach(hydrate);
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (e.isIntersecting) {
          io.unobserve(e.target);
          hydrate(e.target as HTMLElement);
        }
      }
    },
    { rootMargin: '240px 0px' },
  );
  els.forEach((el) => io.observe(el));
}

function reveal() {
  const els = document.querySelectorAll('[data-reveal]');
  if (!document.documentElement.classList.contains('motion') || !('IntersectionObserver' in window)) {
    els.forEach((e) => e.classList.add('is-in'));
    return;
  }
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) if (e.isIntersecting) { e.target.classList.add('is-in'); io.unobserve(e.target); }
    },
    { rootMargin: '0px 0px -8% 0px' },
  );
  els.forEach((e) => io.observe(e));
}

function clock() {
  document.querySelectorAll('[data-hero-date]').forEach((el) => (el.textContent = String(new Date().getDate())));
  const els = document.querySelectorAll<HTMLTimeElement>('[data-clock]');
  if (!els.length) return;
  // The bar speaks the page's language, like the app speaks its own
  const loc = document.documentElement.lang || undefined;
  const tick = () => {
    const now = new Date();
    // Same shape as the app's clock_text(): "Wed, Nov 18  14:05" (weekday, day and month, two spaces, 24 h)
    const wd = now.toLocaleDateString(loc, { weekday: 'short' });
    const dm = now.toLocaleDateString(loc, { day: 'numeric', month: 'short' });
    const time = now.toLocaleTimeString(loc, { hour: 'numeric', minute: '2-digit', hourCycle: 'h23' });
    els.forEach((el) => {
      el.textContent = `${wd}, ${dm}  ${time}`;
      el.dateTime = now.toISOString();
    });
  };
  tick();
  setTimeout(() => { tick(); setInterval(tick, 60_000); }, (60 - new Date().getSeconds()) * 1000 + 50);
}

function prefControls() {
  const sync = () => {
    const theme = currentTheme();
    const accent = currentAccent();
    document.querySelectorAll<HTMLElement>('[data-set-theme]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.setTheme === theme)));
    document.querySelectorAll<HTMLElement>('[data-set-accent]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.setAccent === accent)));
    document.querySelector('meta[name="theme-color"]')?.setAttribute('content', theme === 'light' ? '#f3f3f5' : '#0a0a0c');
  };
  document.addEventListener('click', (e) => {
    const t = (e.target as Element).closest<HTMLElement>('[data-set-theme],[data-set-accent]');
    if (!t) return;
    if (t.dataset.setTheme) applyTheme(t.dataset.setTheme as 'dark' | 'light');
    if (t.dataset.setAccent) applyAccent(t.dataset.setAccent);
  });
  onPrefsChange(sync);
  sync();
}

/** Over the page content the bar turns solid, like the app's bar over a maximised window (solid_k). */
function solidBar() {
  const bar = document.querySelector<HTMLElement>('.menubar');
  if (!bar) return;
  let solid = false;
  const check = () => {
    const v = scrollY > 24;
    if (v !== solid) { solid = v; bar.classList.toggle('is-solid', v); }
  };
  addEventListener('scroll', check, { passive: true });
  check();
}

function mobilePanel() {
  const btn = document.querySelector<HTMLButtonElement>('[data-panel-btn]');
  const panel = document.querySelector<HTMLElement>('[data-panel]');
  if (!btn || !panel) return;
  const open = (v: boolean) => {
    panel.hidden = !v;
    btn.setAttribute('aria-expanded', String(v));
    if (v) panel.querySelector<HTMLElement>('a,button')?.focus();
  };
  btn.addEventListener('click', () => open(panel.hidden));
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !panel.hidden) { open(false); btn.focus(); } });
  document.addEventListener('pointerdown', (e) => {
    if (!panel.hidden && !panel.contains(e.target as Node) && !btn.contains(e.target as Node)) open(false);
  });
  panel.addEventListener('click', (e) => { if ((e.target as Element).closest('a,[data-open-search]')) open(false); });
}

function searchShortcut() {
  const dlg = document.getElementById('spotlight') as HTMLDialogElement | null;
  if (!dlg) return;
  const openIt = async () => {
    await hydrate(dlg);
    if (!dlg.open) dlg.showModal();
    dlg.dispatchEvent(new CustomEvent('spot:open'));
  };
  document.addEventListener('click', (e) => { if ((e.target as Element).closest('[data-open-search]')) openIt(); });
  document.addEventListener('keydown', (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test((e.target as Element).tagName) || (e.target as HTMLElement).isContentEditable;
    if ((e.key === 'k' || e.key === 'K') && (e.ctrlKey || e.metaKey)) { e.preventDefault(); openIt(); }
    else if (e.key === '/' && !typing) { e.preventDefault(); openIt(); }
  });
}

function smoothScroll() {
  const d = document.documentElement;
  if (!d.classList.contains('motion') || !matchMedia('(pointer: fine)').matches) return;
  const go = () => import('./motion').then((m) => m.startLenis());
  if ('requestIdleCallback' in window) (window as any).requestIdleCallback(go, { timeout: 2500 });
  else setTimeout(go, 1200);
}

initMenus();
clock();
prefControls();
solidBar();
mobilePanel();
searchShortcut();
// Demos hydrate after the first paint settles, so they never compete with the hero.
const idle = (fn: () => void) => ("requestIdleCallback" in window ? (window as any).requestIdleCallback(fn, { timeout: 1500 }) : setTimeout(fn, 300));
idle(lazyIslands);
reveal();
smoothScroll();
document.querySelectorAll<HTMLElement>('[data-stars]').forEach((el) => {
  const menu = el.closest('.mb-menu');
  menu?.addEventListener('pointerenter', () => loaders.stars().then((m) => m.default(el)), { once: true });
  menu?.addEventListener('focusin', () => loaders.stars().then((m) => m.default(el)), { once: true });
});
