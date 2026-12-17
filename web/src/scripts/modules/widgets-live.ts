/** What moves inside the sample widgets: calendar, clocks, the System graph and meters, and the song. */
const HIST = 62;
const DAY = 86_400_000;
const rate = (v: number) => (v >= 1024 ? `${(v / 1024).toFixed(1)} MB/s` : `${Math.round(v)} KB/s`);

export default function liveContent(wrap: HTMLElement, reduce: boolean) {
  const all = <T extends Element = HTMLElement>(s: string) => [...wrap.querySelectorAll<T>(s)];
  const text = (s: string, v: string) => all(s).forEach((e) => { e.textContent = v; });
  const loc = document.documentElement.lang || undefined;
  const now = new Date();
  let seen = false;
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; }).observe(wrap);

  // ---- Calendar ----
  const thu = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()));
  thu.setUTCDate(thu.getUTCDate() + 4 - (thu.getUTCDay() || 7));
  const week = Math.ceil(((+thu - Date.UTC(thu.getUTCFullYear(), 0, 1)) / DAY + 1) / 7);
  const newYear = Math.ceil((+new Date(now.getFullYear() + 1, 0, 1) - +now) / DAY);
  text('[data-cal-dow]', now.toLocaleDateString(loc, { weekday: 'long' }));
  text('[data-cal-day]', String(now.getDate()));
  text('[data-cal-date]', now.toLocaleDateString(loc, { month: 'long', day: 'numeric' }));
  text('[data-cal-month]', now.toLocaleDateString(loc, { month: 'long', year: 'numeric' }));
  text('[data-cal-week]', String(week));
  all('[data-days]').forEach((e) => { e.textContent = e.dataset.days!.replace('{days}', String(newYear)); });
  const grid = wrap.querySelector<HTMLElement>('[data-cal-grid]')!;
  let shift = 0;
  const month = () => {
    const first = new Date(now.getFullYear(), now.getMonth() + shift, 1);
    const n = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    // 1 January 2024 was a Monday
    const cells = Array.from({ length: 7 }, (_, i) => `<span class="hd">${new Date(2024, 0, 1 + i).toLocaleDateString(loc, { weekday: 'narrow' })}</span>`);
    for (let i = (first.getDay() + 6) % 7; i > 0; i--) cells.push('<i></i>');
    for (let d = 1; d <= n; d++) {
      const day = new Date(first.getFullYear(), first.getMonth(), d);
      const diff = Math.round((+day - +today) / DAY);
      const cls = diff === 0 ? 'on' : day.getDay() % 6 === 0 ? 'we' : diff < 0 ? 'past' : '';
      cells.push(`<span class="${cls}${diff === 3 ? ' ev' : ''}">${d}</span>`);
    }
    grid.innerHTML = cells.join('');
    wrap.querySelector('[data-cal-title]')!.textContent = first.toLocaleDateString(loc, { month: 'long', year: 'numeric' });
  };
  month();
  all('[data-cal-go]').forEach((b) => b.addEventListener('click', () => { shift += +b.dataset.calGo!; month(); }));

  // Focus: a press starts the countdown, the same button again stops it
  const left = wrap.querySelector<HTMLElement>('[data-focus-left]')!;
  const focusName = left.textContent!;
  let until = 0, running = '';
  const focus = () => {
    const s = Math.max(0, Math.round((until - Date.now()) / 1000));
    if (!s) running = '';
    left.textContent = s ? `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}` : focusName;
  };
  all('[data-focus-min]').forEach((b) => b.addEventListener('click', () => {
    const min = b.dataset.focusMin!;
    until = running === min ? 0 : Date.now() + +min * 60_000;
    running = until ? min : '';
    focus();
  }));

  // ---- Clocks ----
  const here = -now.getTimezoneOffset();
  const dials = all('[data-tz]').map((el) => ({
    el,
    f: new Intl.DateTimeFormat('en', { timeZone: el.dataset.tz, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' }),
  }));
  const clocks = () => {
    const d = new Date();
    text('[data-clock]', d.toLocaleTimeString(loc, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }));
    for (const { el, f } of dials) {
      const p = Object.fromEntries(f.formatToParts(d).map((x) => [x.type, +x.value]));
      const off = Math.round((Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second) - +d) / 60_000) - here;
      const turn = (s: string, deg: number) => el.querySelector(s)!.setAttribute('transform', `rotate(${deg})`);
      turn('[data-hh]', (p.hour % 12) * 30 + p.minute / 2);
      turn('[data-mh]', p.minute * 6 + p.second / 10);
      turn('[data-sh]', p.second * 6);
      el.classList.toggle('night', p.hour < 7 || p.hour >= 20);
      const h = Math.round(off / 6) / 10;
      el.querySelector('[data-tz-txt]')!.textContent = `${String(p.hour).padStart(2, '0')}:${String(p.minute).padStart(2, '0')} · ${h < 0 ? '−' : '+'}${Math.abs(h)} h`;
    }
  };
  clocks();

  // ---- System: the curves are drawn once per sample and slide in between, as in desk/trace.rs ----
  const svg = wrap.querySelector<SVGSVGElement>('[data-slide]')!;
  const W = 602;
  const step = W / (HIST - 2);
  let t = 40;
  const wave = (x: number) => 14 + 7 * Math.sin(x / 5) + 4 * Math.sin(x / 2.3) + Math.random() * 3;
  const mem = (x: number) => 62 + Math.sin(x / 9) * 1.2;
  const traffic = (x: number) => Math.max(8, 130 + 120 * Math.sin(x / 4.6) + Math.random() * 12);
  const cpu = Array.from({ length: HIST }, (_, i) => wave(t - HIST + i));
  const ram = Array.from({ length: HIST }, (_, i) => mem(t - HIST + i));
  const net = Array.from({ length: 30 }, (_, i) => traffic(t - 30 + i));
  const path = (v: number[]) => v.reduce((d, y, i) => {
    const x = i * step;
    const mid = (x - step / 2).toFixed(1);
    const py = (100 - y).toFixed(1);
    return i ? `${d}C${mid} ${(100 - v[i - 1]).toFixed(1)} ${mid} ${py} ${x.toFixed(1)} ${py}` : `M0 ${py}`;
  }, '');
  const head = wrap.querySelector<HTMLElement>('[data-head]')!;
  const end = (HIST - 1) * step;
  const slid = `translateX(${-12 - step}px)`;
  const draw = (slide: boolean) => {
    const d = path(cpu);
    svg.querySelector('[data-cpu-path]')!.setAttribute('d', d);
    svg.querySelector('[data-cpu-fill]')!.setAttribute('d', `${d}L${end} 100L0 100Z`);
    svg.querySelector('[data-ram-path]')!.setAttribute('d', path(ram));
    const at = (i: number) => `translateY(${100 - cpu[HIST - i]}px)`;
    head.style.transform = at(1);
    svg.style.transform = slid;
    if (!slide) return;
    svg.animate([{ transform: 'translateX(-12px)' }, { transform: slid }], { duration: 1000 });
    // Same easing as the curve's own segments, so the dot never leaves the line
    head.animate([{ transform: at(2) }, { transform: at(1) }], { duration: 1000, easing: 'cubic-bezier(.5,0,.5,1)' });
    head.firstElementChild!.animate([{ transform: 'scale(.28)', opacity: 0.3 }, { transform: 'scale(1)', opacity: 0 }], { duration: 1000, easing: 'cubic-bezier(.2,.7,.3,1)' });
  };
  const mean = (v: number[]) => Math.round(v.slice(-3).reduce((a, b) => a + b, 0) / 3);
  const meters = () => {
    const down = net[net.length - 1];
    for (const [k, v] of [['cpu', mean(cpu)], ['ram', mean(ram)]] as const) {
      text(`[data-num="${k}"]`, `${v}%`);
      all(`[data-arc="${k}"]`).forEach((e) => e.setAttribute('stroke-dasharray', `${v} 100`));
    }
    text('[data-down]', rate(down * 2));
    text('[data-up]', rate(down * 0.35));
  };
  const bars = () => all('[data-net]').forEach((g) => [...g.children].forEach((b, i) => (b as HTMLElement).style.setProperty('--v', `${Math.max(5, net[i] / 2.65)}%`)));
  draw(false); meters(); bars();

  // ---- Music ----
  const music = wrap.querySelector<HTMLElement>('.w-music')!;
  const LEN = 214;
  let pos = 117;
  const song = () => {
    text('[data-mu-at]', `${Math.floor(pos / 60)}:${String(pos % 60).padStart(2, '0')}`);
    all('[data-mu-fill]').forEach((e) => { e.style.transform = `scaleX(${pos / LEN})`; });
  };
  song();
  music.addEventListener('click', (e) => {
    const b = (e.target as Element).closest<HTMLElement>('[data-mu]');
    if (!b) return;
    if (b.dataset.mu === 'play') music.classList.toggle('is-paused');
    else { pos = 0; song(); }
  });

  setInterval(() => {
    if (document.hidden || !seen) return;
    t++;
    cpu.push(wave(t)); cpu.shift();
    ram.push(mem(t)); ram.shift();
    net.push(traffic(t)); net.shift();
    draw(!reduce); bars(); clocks();
    if (running) focus();
    // Figures every other sample, so they can be read
    if (t % 2) meters();
    if (!music.classList.contains('is-paused')) { pos = (pos + 1) % LEN; song(); }
  }, 1000);
}
