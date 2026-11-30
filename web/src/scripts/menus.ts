/**
 * macOS-style menus: click opens, then hovering another title "hops" to it.
 * Disclosure pattern (buttons + lists of links) with arrow-key support.
 */
export function initMenus(root: ParentNode = document) {
  root.querySelectorAll<HTMLElement>('[data-menubar]').forEach(setup);
}

function setup(bar: HTMLElement) {
  const buttons = [...bar.querySelectorAll<HTMLButtonElement>('[data-menu-btn]')];
  let open: HTMLButtonElement | null = null;

  const panelOf = (b: HTMLButtonElement) => document.getElementById(b.getAttribute('aria-controls')!) as HTMLElement;
  const items = (p: HTMLElement) => [...p.querySelectorAll<HTMLElement>('a,button')];

  const close = (focusBtn = false) => {
    if (!open) return;
    const b = open;
    panelOf(b).hidden = true;
    b.setAttribute('aria-expanded', 'false');
    open = null;
    if (focusBtn) b.focus();
  };
  const show = (b: HTMLButtonElement, focusFirst = false) => {
    if (open === b) return;
    close();
    const p = panelOf(b);
    p.hidden = false;
    b.setAttribute('aria-expanded', 'true');
    open = b;
    if (focusFirst) items(p)[0]?.focus();
  };

  buttons.forEach((b, i) => {
    b.addEventListener('click', () => (open === b ? close() : show(b)));
    b.addEventListener('pointerenter', (e) => { if (open && open !== b && (e as PointerEvent).pointerType === 'mouse') show(b); });
    b.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown') { e.preventDefault(); show(b, true); }
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault();
        const next = buttons[(i + (e.key === 'ArrowRight' ? 1 : buttons.length - 1)) % buttons.length];
        next.focus();
        if (open) show(next);
      }
    });
    const p = panelOf(b);
    p.addEventListener('keydown', (e) => {
      const list = items(p);
      const idx = list.indexOf(document.activeElement as HTMLElement);
      if (e.key === 'ArrowDown') { e.preventDefault(); list[(idx + 1) % list.length]?.focus(); }
      if (e.key === 'ArrowUp') { e.preventDefault(); list[(idx - 1 + list.length) % list.length]?.focus(); }
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault();
        const next = buttons[(i + (e.key === 'ArrowRight' ? 1 : buttons.length - 1)) % buttons.length];
        show(next, true);
        next.focus();
        items(panelOf(next))[0]?.focus();
      }
      if (e.key === 'Tab') close();
    });
    p.addEventListener('click', (e) => { if ((e.target as Element).closest('a, .mbd-item')) close(true); });
  });

  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && open) close(true); });
  document.addEventListener('pointerdown', (e) => {
    if (open && !open.parentElement!.contains(e.target as Node)) close();
  });
}
