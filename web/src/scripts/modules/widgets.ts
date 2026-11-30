/**
 * Widgets demo: a grid with a magnet. Drag a widget (mouse: anywhere, touch: the grip), it snaps to the
 * nearest whole cell (two half cells here, as in desk/grid.rs) and neighbours move out of the way; drop it on a
 * widget of the same size and they swap. "Arrange" packs everything (first-fit by size), animated with GSAP Flip.
 */
// GSAP + Flip load on first interaction, so showing the demo costs no main-thread time.
type FlipT = typeof import('gsap/Flip').Flip;
let FlipP: Promise<FlipT> | null = null;
const loadFlip = () => (FlipP ??= Promise.all([import('gsap'), import('gsap/Flip')]).then(([g, f]) => { g.gsap.registerPlugin(f.Flip); return f.Flip; }));

type Size = 's' | 'm' | 'l';
interface W { el: HTMLElement; id: string; size: Size; c: number; r: number }
const SPAN: Record<Size, [number, number]> = { s: [2, 2], m: [4, 2], l: [4, 4] };
const NEXT: Record<Size, Size> = { s: 'm', m: 'l', l: 's' };

export default function init(wrap: HTMLElement) {
  const board = wrap.querySelector<HTMLElement>('[data-board]')!;
  const ghost = wrap.querySelector<HTMLElement>('[data-ghost]')!;
  const live = wrap.querySelector<HTMLElement>('[data-wlive]')!;
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const items: W[] = [...board.querySelectorAll<HTMLElement>('.widget')].map((el) => ({
    el, id: el.dataset.w!, size: el.dataset.size as Size, c: +el.dataset.c!, r: +el.dataset.r!,
  }));
  const initial = items.map((w) => ({ ...w }));
  let cols = 8;
  let cell = 118;
  let gap = 14;
  let touched = false;

  const spanOf = (w: { size: Size }) => SPAN[w.size];
  const overlaps = (a: { c: number; r: number; size: Size }, b: { c: number; r: number; size: Size }) => {
    const [aw, ah] = spanOf(a), [bw, bh] = spanOf(b);
    return a.c < b.c + bw && b.c < a.c + aw && a.r < b.r + bh && b.r < a.r + ah;
  };
  const fits = (w: W, c: number, r: number, others: W[]) =>
    c >= 0 && r >= 0 && c + spanOf(w)[0] <= cols && !others.some((o) => o !== w && overlaps({ c, r, size: w.size }, o));

  const paint = () => {
    let rows = 0;
    for (const w of items) {
      const [sc, sr] = spanOf(w);
      w.el.dataset.size = w.size;
      w.el.style.setProperty('--c', String(w.c + 1));
      w.el.style.setProperty('--r', String(w.r + 1));
      w.el.style.setProperty('--sc', String(sc));
      w.el.style.setProperty('--sr', String(sr));
      rows = Math.max(rows, w.r + sr);
    }
    board.style.minHeight = `${rows * cell + (rows - 1) * gap}px`;
  };

  const flip = async (fn: () => void, opts: Record<string, unknown> = {}) => {
    if (reduce) { fn(); paint(); return; }
    const Flip = await loadFlip();
    const state = Flip.getState(items.map((w) => w.el));
    fn();
    paint();
    Flip.from(state, { duration: 0.7, ease: 'elastic.out(1, 0.85)', absolute: false, nested: false, ...opts });
  };

  /** First free spot closest to (c, r), on whole cells only (even half cells). */
  const nearest = (w: W, c: number, r: number, others: W[]) => {
    let best: [number, number] | null = null, bestD = Infinity;
    for (let rr = 0; rr < 40; rr += 2) {
      for (let cc = 0; cc <= cols - spanOf(w)[0]; cc += 2) {
        if (!fits(w, cc, rr, others)) continue;
        const d = (cc - c) ** 2 + ((rr - r) * 1.4) ** 2;
        if (d < bestD) { bestD = d; best = [cc, rr]; }
      }
      if (best && rr > r + 6) break;
    }
    return best ?? [0, 0];
  };

  /** Moves widgets overlapping `fixed` to the nearest free place, keeping the rest put. */
  const resolve = (fixed: W) => {
    const placed = [fixed, ...items.filter((w) => w !== fixed && !overlaps(w, fixed))];
    const moving = items.filter((w) => w !== fixed && overlaps(w, fixed)).sort((a, b) => a.r - b.r || a.c - b.c);
    for (const w of moving) {
      [w.c, w.r] = nearest(w, w.c, w.r, placed);
      placed.push(w);
    }
    // A second pass in case something still collides (a widget wider than the board on mobile, etc.).
    for (const w of items) if (w.c + spanOf(w)[0] > cols) w.c = Math.max(0, cols - spanOf(w)[0]);
  };

  /** Arrange: biggest first, first fit, row by row. */
  const pack = () => {
    const order = [...items].sort((a, b) => spanOf(b)[0] * spanOf(b)[1] - spanOf(a)[0] * spanOf(a)[1] || a.r - b.r || a.c - b.c);
    const placed: W[] = [];
    for (const w of order) {
      outer: for (let r = 0; r < 60; r += 2) {
        for (let c = 0; c <= cols - spanOf(w)[0]; c += 2) {
          if (fits(w, c, r, placed)) { w.c = c; w.r = r; break outer; }
        }
      }
      placed.push(w);
    }
  };

  const measure = () => {
    const cs = getComputedStyle(wrap);
    const newCols = parseInt(cs.getPropertyValue('--cols')) || 8;
    gap = parseFloat(cs.getPropertyValue('--gap')) || 14;
    cell = (board.clientWidth - gap * (newCols - 1)) / newCols;
    wrap.style.setProperty('--cell', `${cell}px`);
    if (newCols !== cols) {
      cols = newCols;
      if (cols < 8) pack();
      else items.forEach((w, i) => { w.c = initial[i].c; w.r = initial[i].r; w.size = initial[i].size; });
    }
    paint();
  };

  // Drag with a magnet.
  let drag: { w: W; dx: number; dy: number; startX: number; startY: number; boardRect: DOMRect; elRect: DOMRect; target: [number, number] } | null = null;

  wrap.addEventListener('pointerenter', () => { if (!reduce) loadFlip(); }, { once: true });
  wrap.addEventListener('touchstart', () => { if (!reduce) loadFlip(); }, { once: true, passive: true });
  wrap.addEventListener('focusin', () => { if (!reduce) loadFlip(); }, { once: true });
  board.addEventListener('pointerdown', (e) => {
    touched = true;
    const el = (e.target as Element).closest<HTMLElement>('.widget');
    if (!el || e.button !== 0) return;
    if ((e.target as Element).closest('button,input,a')) return;
    if (e.pointerType !== 'mouse' && !(e.target as Element).closest('[data-handle]')) return;
    const w = items.find((x) => x.el === el)!;
    const elRect = el.getBoundingClientRect();
    drag = { w, dx: 0, dy: 0, startX: e.clientX, startY: e.clientY, boardRect: board.getBoundingClientRect(), elRect, target: [w.c, w.r] };
    el.setPointerCapture(e.pointerId);
    el.classList.add('is-dragging');
    e.preventDefault();
  });
  board.addEventListener('pointermove', (e) => {
    if (!drag) return;
    drag.dx = e.clientX - drag.startX;
    drag.dy = e.clientY - drag.startY;
    drag.w.el.style.transform = `translate(${drag.dx}px, ${drag.dy}px) scale(1.03)`;
    const step = cell + gap;
    const left = drag.elRect.left - drag.boardRect.left + drag.dx;
    const top = drag.elRect.top - drag.boardRect.top + drag.dy;
    const c = Math.max(0, Math.min(cols - spanOf(drag.w)[0], Math.round(left / (2 * step)) * 2));
    const r = Math.max(0, Math.round(top / (2 * step)) * 2);
    drag.target = [c, r];
    ghost.hidden = false;
    ghost.style.setProperty('--c', String(c + 1));
    ghost.style.setProperty('--r', String(r + 1));
    ghost.style.setProperty('--sc', String(spanOf(drag.w)[0]));
    ghost.style.setProperty('--sr', String(spanOf(drag.w)[1]));
  });
  const end = async () => {
    if (!drag) return;
    const { w, target } = drag;
    const moved = Math.abs(drag.dx) + Math.abs(drag.dy) > 4;
    drag = null;
    ghost.hidden = true;
    w.el.classList.remove('is-dragging');
    if (!moved) { w.el.style.transform = ''; return; }
    const Flip = FlipP ? await FlipP : null;
    const state = reduce || !Flip ? null : Flip.getState(items.map((x) => x.el));
    w.el.style.transform = '';
    // Dropped on a widget of the same size: they swap places (desk/arrange: intercambiar al arrastrar encima)
    const hit = items.filter((o) => o !== w && overlaps({ c: target[0], r: target[1], size: w.size }, o));
    if (hit.length === 1 && hit[0].size === w.size && hit[0].c === target[0] && hit[0].r === target[1]) {
      hit[0].c = w.c;
      hit[0].r = w.r;
    }
    w.c = target[0];
    w.r = target[1];
    resolve(w);
    paint();
    if (state && Flip) Flip.from(state, { duration: 0.55, ease: 'elastic.out(1, 0.9)' });
    live.textContent = (wrap.dataset.moved || '{name}').replace('{name}', w.el.getAttribute('aria-label') || w.id);
  };
  board.addEventListener('pointerup', end);
  board.addEventListener('pointercancel', end);

  // Keyboard: arrow keys move the focused widget's grip.
  board.addEventListener('keydown', (e) => {
    const handle = (e.target as Element).closest('[data-handle]');
    if (!handle) return;
    const w = items.find((x) => x.el.contains(handle))!;
    const d: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    if (!d[e.key]) return;
    e.preventDefault();
    flip(() => {
      w.c = Math.max(0, Math.min(cols - spanOf(w)[0], w.c + d[e.key][0] * 2));
      w.r = Math.max(0, w.r + d[e.key][1] * 2);
      resolve(w);
    });
  });
  board.querySelectorAll<HTMLElement>('[data-handle]').forEach((h) => { h.tabIndex = 0; h.setAttribute('role', 'button'); });

  // Size, Arrange, Reset
  board.addEventListener('click', (e) => {
    const btn = (e.target as Element).closest('[data-size-btn]');
    if (btn) {
      const w = items.find((x) => x.el.contains(btn))!;
      flip(() => {
        w.size = NEXT[w.size];
        if (w.c + spanOf(w)[0] > cols) w.c = cols - spanOf(w)[0];
        resolve(w);
      });
      const names = JSON.parse(wrap.dataset.sizes || '{}');
      live.textContent = `${w.el.getAttribute('aria-label')}: ${names[w.size] ?? w.size}`;
      return;
    }
    const todo = (e.target as Element).closest<HTMLElement>('.todo [role="checkbox"]');
    if (todo) todo.setAttribute('aria-checked', String(todo.getAttribute('aria-checked') !== 'true'));
  });
  wrap.querySelector('[data-arrange]')!.addEventListener('click', () => flip(pack, { stagger: 0.03 }));
  wrap.querySelector('[data-reset]')!.addEventListener('click', () =>
    flip(() => {
      items.forEach((w, i) => { w.c = initial[i].c; w.r = initial[i].r; w.size = initial[i].size; });
      if (cols < 8) pack();
    }),
  );

  // Live content: calendar, clocks, countdown, CPU.
  const now = new Date();
  const loc = document.documentElement.lang || undefined;
  wrap.querySelector('[data-cal-dow]')!.textContent = now.toLocaleDateString(loc, { weekday: 'long' });
  wrap.querySelector('[data-cal-day]')!.textContent = String(now.getDate());
  const month = wrap.querySelector('[data-cal-month]');
  if (month) month.textContent = now.toLocaleDateString(loc, { month: 'long', year: 'numeric' });
  const grid = wrap.querySelector<HTMLElement>('[data-cal-grid]');
  if (grid) {
    const first = new Date(now.getFullYear(), now.getMonth(), 1);
    const lead = (first.getDay() + 6) % 7;
    const daysIn = new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate();
    const heads = [...Array(7)].map((_, i) => new Date(2024, 0, 1 + i).toLocaleDateString(loc, { weekday: 'narrow' }));
    let html = heads.map((h) => `<span class="is-head">${h}</span>`).join('');
    html += '<span></span>'.repeat(lead);
    for (let d = 1; d <= daysIn; d++) html += `<span class="${d === now.getDate() ? 'is-today' : ''}">${d}</span>`;
    grid.innerHTML = html;
  }
  const ny = new Date(now.getFullYear() + 1, 0, 1);
  const cd = wrap.querySelector('[data-countdown]');
  if (cd) cd.textContent = String(Math.ceil((+ny - +now) / 86_400_000));
  const clocks = [...wrap.querySelectorAll<HTMLElement>('[data-tz]')];
  const tickClocks = () => clocks.forEach((c) => { c.textContent = new Date().toLocaleTimeString(loc, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone: c.dataset.tz }); });
  tickClocks();
  setInterval(tickClocks, 30_000);

  const cpuNum = wrap.querySelector('[data-cpu]');
  const cpuPath = wrap.querySelector('[data-cpu-path]');
  const vals = Array.from({ length: 40 }, () => 4 + Math.random() * 6);
  setInterval(() => {
    if (document.hidden || !cpuPath) return;
    vals.shift();
    vals.push(Math.max(1, Math.min(30, vals[vals.length - 1] + (Math.random() - 0.5) * 5)));
    cpuPath.setAttribute('d', vals.map((v, i) => `${i ? 'L' : 'M'}${(i / 39) * 200} ${50 - v * 1.6}`).join(''));
    if (cpuNum) cpuNum.textContent = String(Math.round(vals[vals.length - 1] / 3));
  }, 1200);

  wrap.classList.add('is-live');
  measure();
  new ResizeObserver(() => measure()).observe(board);
  wrap.querySelector('.wtools')!.addEventListener('pointerdown', () => { touched = true; });

  // The desktop starts with a few holes; once it is well in view, Arrange runs by itself once, so the
  // headline ("snap into place") happens in front of you. Reset brings the holes back. Not with reduced
  // motion, not on the narrow (already packed) board and never after the visitor has touched anything.
  // It fires with the top of the board mid-screen: the board is taller than the window, so what sits under
  // it (the only thing that moves when it shrinks) is still off-screen and nothing visible shifts.
  if (!reduce && 'IntersectionObserver' in window) {
    const io = new IntersectionObserver((es) => {
      if (!es.some((e) => e.isIntersecting)) return;
      io.disconnect();
      setTimeout(() => {
        if (touched || cols < 8) return;
        flip(pack, { stagger: 0.035 });
      }, 700);
    }, { rootMargin: '0px 0px -50% 0px' });
    io.observe(board);
  }
}
