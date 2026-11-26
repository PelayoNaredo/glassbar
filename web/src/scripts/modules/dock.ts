/**
 * Dock demo: Gaussian magnification around the pointer (+40 %, reach 2.5 icons, like the app),
 * bounce on click, running dot and an optional pretend window inside the same [data-dock-scope].
 */
const GROW = 0.4;
const REACH = 2.5;

export default function init(dock: HTMLElement) {
  const items = [...dock.querySelectorAll<HTMLElement>('.dock-item')];
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const fine = matchMedia('(pointer: fine)');
  let centers: number[] = [];
  let base = 46;
  let raf = 0;
  let lastX = 0;

  const measure = () => {
    items.forEach((i) => i.style.setProperty('--s', '1'));
    centers = items.map((i) => { const r = i.getBoundingClientRect(); return r.left + r.width / 2; });
    base = items[0]?.getBoundingClientRect().width || 46;
  };
  const apply = () => {
    raf = 0;
    const sigma = (base * REACH) / 2.2;
    items.forEach((it, n) => {
      if (it.offsetParent === null) return;
      const d = lastX - centers[n];
      const s = Math.abs(d) > base * (REACH + 0.5) ? 1 : 1 + GROW * Math.exp(-(d * d) / (2 * sigma * sigma));
      it.style.setProperty('--s', s.toFixed(3));
    });
  };

  dock.addEventListener('pointerenter', (e) => {
    if (reduce.matches || !fine.matches || e.pointerType !== 'mouse') return;
    dock.classList.remove('is-hover');
    measure();
    dock.classList.add('is-hover');
  });
  dock.addEventListener('pointermove', (e) => {
    if (!dock.classList.contains('is-hover')) return;
    lastX = e.clientX;
    raf ||= requestAnimationFrame(apply);
  });
  dock.addEventListener('pointerleave', () => {
    dock.classList.remove('is-hover');
    cancelAnimationFrame(raf);
    raf = 0;
    items.forEach((i) => i.style.setProperty('--s', '1'));
  });

  const scope = dock.closest<HTMLElement>('[data-dock-scope]');
  const win = scope?.querySelector<HTMLElement>('[data-dock-window]');

  dock.addEventListener('click', (e) => {
    const item = (e.target as Element).closest<HTMLElement>('.dock-item');
    if (!item) return;
    const app = item.dataset.app!;
    const label = item.getAttribute('aria-label') || app;
    const already = item.dataset.running === 'true';
    if (!already && !reduce.matches && app !== 'trash') {
      item.classList.remove('is-bouncing');
      void item.offsetWidth;
      item.classList.add('is-bouncing');
      setTimeout(() => item.classList.remove('is-bouncing'), 950);
    }
    if (app !== 'trash') item.dataset.running = 'true';
    if (win) {
      const delay = already || reduce.matches ? 0 : 700;
      setTimeout(() => {
        win.querySelector('[data-win-title]')!.textContent = label;
        const ico = item.querySelector('.dock-icon') as HTMLElement;
        const slot = win.querySelector<HTMLElement>('[data-win-icon]');
        if (slot) { slot.style.cssText = ico.style.cssText; slot.innerHTML = ico.innerHTML; }
        win.hidden = false;
        win.classList.remove('is-in');
        void win.offsetWidth;
        win.classList.add('is-in');
      }, delay);
    }
  });

  win?.querySelectorAll('[data-win-close]').forEach((b) =>
    b.addEventListener('click', () => { win.hidden = true; }),
  );

  // Toggles: auto-hide and light glass.
  scope?.querySelectorAll<HTMLButtonElement>('[data-dock-toggle]').forEach((b) => {
    b.addEventListener('click', () => {
      const on = b.getAttribute('aria-checked') !== 'true';
      b.setAttribute('aria-checked', String(on));
      if (b.dataset.dockToggle === 'autohide') scope.toggleAttribute('data-autohide', on);
      if (b.dataset.dockToggle === 'tone') scope.dataset.tone = on ? 'light' : 'dark';
    });
  });
  addEventListener('resize', () => { if (dock.classList.contains('is-hover')) measure(); });
}
