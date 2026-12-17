/**
 * Control Center demo. Brightness dims this page; "A" animates automatic brightness along a day:
 * sun elevation -> base curve (night 30 %, day 85 %) + a learned evening offset, like the app's brillo.rs.
 */
import { applyTheme, currentTheme, onPrefsChange } from '../prefs';

const W = 320, H = 150, HORIZON = 110;
const SUNRISE = 7.5, SUNSET = 19.5;

const elevation = (h: number) => {
  const day = (h - SUNRISE) / (SUNSET - SUNRISE);
  return day < -0.15 || day > 1.15 ? -0.35 : Math.sin(Math.min(Math.max(day, -0.15), 1.15) * Math.PI);
};
const smooth = (x: number) => x * x * (3 - 2 * x);
const baseBright = (h: number) => {
  const e = elevation(h); // -0.35..1
  const k = smooth(Math.min(1, Math.max(0, (e + 0.1) / 0.45)));
  return 0.3 + (0.85 - 0.3) * k;
};
const learned = (h: number) => {
  const evening = Math.exp(-((h - 20) ** 2) / 6);
  return Math.min(1, baseBright(h) + 0.12 * evening);
};
const x = (h: number) => (h / 24) * W;
const yB = (b: number) => HORIZON - b * 95;
const yE = (e: number) => HORIZON - e * 80;

function pathOf(fn: (h: number) => number, y: (v: number) => number) {
  let d = '';
  for (let h = 0; h <= 24.001; h += 0.25) d += `${h ? 'L' : 'M'}${x(h).toFixed(1)} ${y(fn(h)).toFixed(1)}`;
  return d;
}

export default function init(root: HTMLElement) {
  const q = <T extends Element = HTMLElement>(s: string) => root.querySelector<T>(s) as T;
  const bright = q<HTMLInputElement>('[data-cc="brightness"]');
  const vol = q<HTMLInputElement>('[data-cc="volume"]');
  const auto = q<HTMLButtonElement>('[data-cc="auto"]');
  const dark = q<HTMLButtonElement>('[data-cc="dark"]');
  const sunState = q('.sun-state');
  const clock = q('[data-sun-clock]');
  const dot = q<SVGCircleElement>('[data-dot]');
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const html = document.documentElement;

  q('[data-elev]').setAttribute('d', pathOf(elevation, yE));
  q('[data-bright]').setAttribute('d', pathOf(learned, yB));
  q('[data-learned]').setAttribute('d', pathOf(baseBright, yB));
  q('[data-bright-fill]').setAttribute('d', `${pathOf(learned, yB)}L${W} ${HORIZON}L0 ${HORIZON}Z`);

  const paintSlider = (s: HTMLInputElement) => {
    const p = ((+s.value - +s.min) / (+s.max - +s.min)) * 100;
    s.style.setProperty('--p', `${p}%`);
  };
  const setBrightness = (pct: number, hud = true) => {
    bright.value = String(Math.round(pct));
    paintSlider(bright);
    // The panel opens at 72 %: below that the page dims, above it nothing changes
    html.style.setProperty('--dim', (Math.max(0, 72 - pct) / 62 * 0.6).toFixed(3));
    if (hud) window.dispatchEvent(new CustomEvent('Glassbar:hud', { detail: { kind: 'brightness', level: pct / 100 } }));
  };

  // Toggles
  root.querySelectorAll<HTMLButtonElement>('[role="switch"]').forEach((b) => {
    b.addEventListener('click', () => {
      const on = b.getAttribute('aria-checked') !== 'true';
      b.setAttribute('aria-checked', String(on));
      const small = b.querySelector<HTMLElement>('small[data-on]');
      if (small) small.textContent = on ? small.dataset.on! : small.dataset.off!;
      if (b.dataset.cc === 'dark') applyTheme(on ? 'dark' : 'light');
      if (b.dataset.cc === 'mute') window.dispatchEvent(new CustomEvent('Glassbar:hud', { detail: { kind: 'volume', level: on ? 0 : +vol.value / 100 } }));
    });
  });
  const syncDark = () => {
    const on = currentTheme() === 'dark';
    dark.setAttribute('aria-checked', String(on));
    const small = dark.querySelector<HTMLElement>('small[data-on]');
    if (small) small.textContent = on ? small.dataset.on! : small.dataset.off!;
  };
  onPrefsChange(syncDark);
  syncDark();
  const extSwitch = (name: string, on: boolean) => {
    const b = root.querySelector<HTMLButtonElement>(`[data-cc="${name}"]`)!;
    if ((b.getAttribute('aria-checked') === 'true') !== on) b.click();
  };
  addEventListener('Glassbar:wifi', (e) => extSwitch('wifi', (e as CustomEvent).detail.on));
  addEventListener('Glassbar:bt', (e) => extSwitch('bt', (e as CustomEvent).detail.on));

  // Sliders
  bright.addEventListener('input', () => {
    if (auto.getAttribute('aria-pressed') === 'true') stopAuto();
    setBrightness(+bright.value);
  });
  vol.addEventListener('input', () => {
    paintSlider(vol);
    window.dispatchEvent(new CustomEvent('Glassbar:hud', { detail: { kind: 'volume', level: +vol.value / 100 } }));
  });
  paintSlider(bright);
  paintSlider(vol);

  // Volume per app
  root.querySelectorAll<HTMLElement>('[data-app]').forEach((row) => {
    const range = row.querySelector('input')!, mute = row.querySelector('button')!;
    range.addEventListener('input', () => { paintSlider(range); mute.setAttribute('aria-pressed', 'false'); });
    mute.addEventListener('click', () => mute.setAttribute('aria-pressed', String(mute.getAttribute('aria-pressed') !== 'true')));
    paintSlider(range);
  });

  // Automatic brightness
  let raf = 0;
  let hour = new Date().getHours() + new Date().getMinutes() / 60;
  let last = 0;
  const place = (h: number) => {
    const b = learned(h);
    dot.setAttribute('cx', x(h).toFixed(1));
    dot.setAttribute('cy', yB(b).toFixed(1));
    const hh = Math.floor(h), mm = Math.floor((h - hh) * 60);
    clock.textContent = `${String(hh).padStart(2, '0')}:${String(mm).padStart(2, '0')}`;
    setBrightness(b * 100, false);
  };
  const loop = (t: number) => {
    const dt = last ? (t - last) / 1000 : 0;
    last = t;
    hour = (hour + dt * 2.2) % 24; // a full day in ~11 s
    place(hour);
    raf = requestAnimationFrame(loop);
  };
  const stopAuto = () => {
    cancelAnimationFrame(raf);
    raf = 0;
    last = 0;
    auto.setAttribute('aria-pressed', 'false');
    root.classList.remove('is-auto');
    sunState.textContent = sunState.dataset.off!;
  };
  auto.addEventListener('click', () => {
    if (auto.getAttribute('aria-pressed') === 'true') return stopAuto();
    auto.setAttribute('aria-pressed', 'true');
    root.classList.add('is-auto');
    sunState.textContent = sunState.dataset.on!;
    if (reduce) place(hour);
    else raf = requestAnimationFrame(loop);
  });
  place(hour);
  setBrightness(72, false);

  // Stop the demo and restore brightness when the section leaves the screen.
  new IntersectionObserver(([e]) => {
    if (!e.isIntersecting) { if (raf) stopAuto(); html.style.setProperty('--dim', '0'); }
  }).observe(root);

  // Live-ish meters
  const cpuEl = q('[data-meter="cpu"]'), ramEl = q('[data-meter="ram"]');
  let ram = 41;
  setInterval(() => {
    if (document.hidden) return;
    const cpu = Math.max(0, Math.round(6 + Math.random() * 5 + (Math.random() < 0.1 ? 9 : 0)));
    ram = Math.min(60, Math.max(36, ram + Math.round((Math.random() - 0.5) * 3)));
    cpuEl.textContent = `${cpu}%`; ramEl.textContent = `${ram}%`;
  }, 1600);
}
