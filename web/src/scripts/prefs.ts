import { ACCENTS } from '../config/site';

const d = document.documentElement;
const listeners = new Set<() => void>();

function store(key: string, value: string) {
  try { localStorage.setItem(key, value); } catch { /* private mode or blocked storage */ }
}

function lum(rgb: number[]) {
  const l = rgb.map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
}
const toHex = (c: number[]) => '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');

/** Accent fill and ink chosen for WCAG AA contrast (white text on a slightly deeper fill, or dark text). */
export function accentVars(hex: string) {
  const n = parseInt(hex.slice(1), 16);
  const rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  const dk = rgb.map((v) => Math.round(v * 0.85));
  const white = 1.05 / (lum(dk) + 0.05) >= 4.5;
  return { accent: hex, fill: white ? toHex(dk) : hex, ink: white ? '#ffffff' : '#0b0b0f' };
}

export function currentAccent() { return d.dataset.accent || 'blue'; }
export function currentTheme(): 'dark' | 'light' { return d.dataset.theme === 'light' ? 'light' : 'dark'; }

function withTransition(fn: () => void) {
  const vt = (document as any).startViewTransition;
  if (vt && d.classList.contains('motion')) vt.call(document, fn);
  else fn();
}

export function applyAccent(id: string, persist = true) {
  const a = ACCENTS.find((x) => x.id === id);
  if (!a) return;
  const v = accentVars(a.hex);
  withTransition(() => {
    d.style.setProperty('--accent', v.accent);
    d.style.setProperty('--accent-fill', v.fill);
    d.style.setProperty('--accent-ink', v.ink);
    d.dataset.accent = a.id;
    listeners.forEach((f) => f());
  });
  if (persist) store('glassbar-accent', a.id);
}

export function applyTheme(theme: 'dark' | 'light', persist = true) {
  withTransition(() => {
    d.dataset.theme = theme;
    listeners.forEach((f) => f());
  });
  if (persist) store('glassbar-theme', theme);
}

export function onPrefsChange(fn: () => void) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
