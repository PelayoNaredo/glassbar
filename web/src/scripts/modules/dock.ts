/**
 * Dock demo: the app's magnification (dock/model.rs: +40 %, a Gaussian bell exp(-4d²) rescaled to reach 0
 * at 2.5 icons, MAG and REACH in dock/mod.rs), bounce on click and running dot. Inside a [data-dock-scope]
 * (the stage) it also has:
 * - live previews (dock/preview.rs): rest on an open app for 450 ms and a glass card rises 10 px above it with one
 *   thumbnail per window; it glides to the next app instead of closing; click a thumbnail to bring that window up,
 *   × (or a middle-click) to close it;
 * - files dropped on an icon (dock/shell.rs): the capsule says "Open with …" or "Move to Trash";
 * - the Glass / Transparent style and auto-hide.
 */
const GROW = 0.4;
const REACH = 2.5;
const PREVIEW_DELAY = 450;
const LIFT = 10;
/** model::bell(): 1 under the pointer, 0 at the reach, flat shoulders. */
const bell = (d: number) => { const K = 4, floor = Math.exp(-K); return d >= 1 ? 0 : Math.max(0, (Math.exp(-K * d * d) - floor) / (1 - floor)); };

/** Pretend windows of the apps that start open (null title = minimised, no thumbnail). */
const START_WINDOWS: Record<string, { title: string; min?: boolean }[]> = {
  files: [{ title: 'Documents' }, { title: 'Downloads' }, { title: 'Pictures', min: true }],
  browser: [{ title: 'Glassbar · macOS-style menu bar' }, { title: 'Release notes' }],
  terminal: [{ title: 'PowerShell' }],
  music: [{ title: 'Night Drive' }],
  photos: [{ title: 'IMG_2041.jpg' }],
};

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
    base = items[0]?.querySelector('.dock-icon')?.getBoundingClientRect().width || 48;
  };
  const apply = () => {
    raf = 0;
    items.forEach((it, n) => {
      if (it.offsetParent === null) return;
      const s = 1 + GROW * bell(Math.abs(lastX - centers[n]) / (base * REACH));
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

  const bounce = (item: HTMLElement) => {
    if (reduce.matches) return;
    item.classList.remove('is-bouncing');
    void item.offsetWidth;
    item.classList.add('is-bouncing');
    setTimeout(() => item.classList.remove('is-bouncing'), 950);
  };

  const scope = dock.closest<HTMLElement>('[data-dock-scope]');
  if (!scope) {
    // Hero Dock: click bounces and lights the dot, nothing else.
    dock.addEventListener('click', (e) => {
      const item = (e.target as Element).closest<HTMLElement>('.dock-item');
      if (!item || item.dataset.app === 'trash') return;
      if (item.dataset.running !== 'true') bounce(item);
      item.dataset.running = 'true';
    });
    return;
  }

  const S = JSON.parse(scope.dataset.strings || '{}') as Record<string, string>;
  const fill = (s: string, v: Record<string, string>) => s.replace(/\{(\w+)\}/g, (_, k) => v[k] ?? '');
  const stage = scope.querySelector<HTMLElement>('.dstage')!;
  const win = scope.querySelector<HTMLElement>('[data-dock-window]');
  const card = scope.querySelector<HTMLElement>('[data-dock-preview]')!;
  const live = scope.querySelector<HTMLElement>('[data-dock-live]');
  const say = (msg: string) => { if (live) live.textContent = msg; };
  const nameOf = (item: HTMLElement) => item.querySelector('.dock-tip')?.textContent || item.dataset.app || '';
  const windows = new Map<string, { title: string; min?: boolean }[]>();
  for (const it of items) {
    const app = it.dataset.app!;
    if (it.dataset.running === 'true') windows.set(app, (START_WINDOWS[app] ?? [{ title: nameOf(it) }]).map((w) => ({ ...w })));
  }
  const setRunning = (item: HTMLElement) => {
    const on = (windows.get(item.dataset.app!) ?? []).length > 0;
    if (on) item.dataset.running = 'true'; else delete item.dataset.running;
  };

  const openWindow = (item: HTMLElement, title: string, delay: number) => {
    if (!win) return;
    setTimeout(() => {
      win.querySelector('[data-win-title]')!.textContent = title;
      const ico = item.querySelector('.dock-icon') as HTMLElement;
      const slot = win.querySelector<HTMLElement>('[data-win-icon]');
      if (slot) { slot.style.cssText = ico.style.cssText; slot.innerHTML = ico.innerHTML; }
      win.hidden = false;
      win.classList.remove('is-in');
      void win.offsetWidth;
      win.classList.add('is-in');
    }, delay);
  };

  // ---------------------------------------------------------------- previews
  let previewFor: HTMLElement | null = null;
  let showTimer = 0;
  let hideTimer = 0;
  const tileIcon = (item: HTMLElement) => (item.querySelector('.dock-icon') as HTMLElement).style.getPropertyValue('--bg');

  const renderCard = (item: HTMLElement) => {
    const app = item.dataset.app!;
    const list = windows.get(app) ?? [];
    const bg = tileIcon(item);
    card.setAttribute('aria-label', fill(S.previews, { app: nameOf(item) }));
    card.innerHTML = list.map((w, i) => `
      <div class="dpv-tile" data-i="${i}" style="--bg:${bg}">
        <button type="button" class="dpv-open" data-i="${i}" style="all:unset;display:grid;gap:6px;cursor:pointer">
          <span class="dpv-title"><i></i><span>${w.title.replace(/</g, '&lt;')}</span></span>
          ${w.min ? `<span class="dpv-shot is-min"><i></i>${S.minimized}</span>` : `<span class="dpv-shot"><b></b><b></b><b></b><b></b></span>`}
        </button>
        <button type="button" class="dpv-x" data-close="${i}" aria-label="${fill(S.closeIn, { name: w.title }).replace(/"/g, '&quot;')}">
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 2l6 6M8 2L2 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>
        </button>
      </div>`).join('');
  };
  const place = (item: HTMLElement) => {
    const sr = stage.getBoundingClientRect();
    const ir = item.querySelector('.dock-icon')!.getBoundingClientRect();
    const cw = card.offsetWidth;
    const x = Math.max(8, Math.min(sr.width - cw - 8, ir.left + ir.width / 2 - sr.left - cw / 2));
    const y = ir.top - sr.top - LIFT - card.offsetHeight;
    card.style.translate = `${x}px ${y}px`;
  };
  const showPreview = (item: HTMLElement) => {
    clearTimeout(hideTimer);
    const was = previewFor;
    previewFor = item;
    renderCard(item);
    if (was && !card.hidden) { place(item); return; } // glide to the next app
    card.style.transition = 'none';
    card.hidden = false;
    scope.classList.add('has-preview');
    place(item);
    if (!reduce.matches) card.classList.add('is-entering');
    void card.offsetWidth;
    card.style.transition = '';
    card.classList.remove('is-entering');
  };
  const hidePreview = (now = false) => {
    clearTimeout(showTimer);
    clearTimeout(hideTimer);
    const go = () => { card.hidden = true; previewFor = null; card.innerHTML = ''; scope.classList.remove('has-preview'); };
    if (now) go(); else hideTimer = window.setTimeout(go, 220);
  };

  dock.addEventListener('pointerover', (e) => {
    if (e.pointerType !== 'mouse' || dragging) return;
    const item = (e.target as Element).closest<HTMLElement>('.dock-item');
    if (!item) return;
    clearTimeout(showTimer);
    clearTimeout(hideTimer);
    if (item.dataset.running !== 'true') { if (previewFor) hidePreview(); return; }
    if (previewFor) { if (previewFor !== item) showPreview(item); return; }
    showTimer = window.setTimeout(() => showPreview(item), PREVIEW_DELAY);
  });
  dock.addEventListener('pointerleave', () => { clearTimeout(showTimer); if (previewFor) hidePreview(); });
  card.addEventListener('pointerenter', () => clearTimeout(hideTimer));
  card.addEventListener('pointerleave', () => hidePreview());

  const closeWindow = (i: number) => {
    if (!previewFor) return;
    const item = previewFor;
    const list = windows.get(item.dataset.app!) ?? [];
    const gone = list.splice(i, 1)[0];
    const tile = card.querySelector<HTMLElement>(`.dpv-tile[data-i="${i}"]`);
    const after = () => {
      setRunning(item);
      if (!list.length) hidePreview(true);
      else { renderCard(item); place(item); }
    };
    if (tile && !reduce.matches) { tile.classList.add('is-leaving'); setTimeout(after, 200); } else after();
    if (gone && win && !win.hidden && win.querySelector('[data-win-title]')!.textContent === gone.title) win.hidden = true;
  };
  card.addEventListener('click', (e) => {
    const x = (e.target as Element).closest<HTMLElement>('[data-close]');
    if (x) { closeWindow(+x.dataset.close!); return; }
    const open = (e.target as Element).closest<HTMLElement>('.dpv-open');
    if (open && previewFor) {
      const w = (windows.get(previewFor.dataset.app!) ?? [])[+open.dataset.i!];
      if (w) { w.min = false; openWindow(previewFor, w.title, 0); }
      hidePreview(true);
    }
  });
  card.addEventListener('auxclick', (e) => {
    if (e.button !== 1) return;
    const tile = (e.target as Element).closest<HTMLElement>('.dpv-tile');
    if (tile) { e.preventDefault(); closeWindow(+tile.dataset.i!); }
  });

  // ---------------------------------------------------------------- click
  dock.addEventListener('click', (e) => {
    const item = (e.target as Element).closest<HTMLElement>('.dock-item');
    if (!item) return;
    hidePreview(true);
    const app = item.dataset.app!;
    if (app === 'trash') return;
    const list = windows.get(app) ?? [];
    const already = list.length > 0;
    if (!already) { list.push({ title: nameOf(item) }); windows.set(app, list); bounce(item); }
    setRunning(item);
    const first = list.find((w) => !w.min) ?? list[0];
    first.min = false;
    openWindow(item, first.title, already || reduce.matches ? 0 : 700);
  });
  win?.querySelectorAll('[data-win-close]').forEach((b) => b.addEventListener('click', () => { win.hidden = true; }));

  // ---------------------------------------------------------------- drop a file
  const file = scope.querySelector<HTMLElement>('[data-dock-file]');
  let dragging = false;
  if (file) {
    let ghost: HTMLElement | null = null;
    let target: HTMLElement | null = null;
    let tipText = '';
    const setTarget = (next: HTMLElement | null) => {
      if (next === target) return;
      if (target) {
        target.classList.remove('is-target', 'is-drop');
        const tip = target.querySelector('.dock-tip');
        if (tip) tip.textContent = tipText;
      }
      target = next;
      if (target) {
        const tip = target.querySelector('.dock-tip')!;
        tipText = tip.textContent || '';
        tip.textContent = target.dataset.app === 'trash' ? S.moveToTrash : fill(S.openWith, { app: tipText });
        target.classList.add('is-target', 'is-drop');
      }
    };
    const hit = (x: number, y: number) => {
      for (const it of items) {
        if (it.offsetParent === null) continue;
        const r = it.getBoundingClientRect();
        if (x >= r.left && x <= r.right && y >= r.top - 12 && y <= r.bottom + 12) return it;
      }
      return null;
    };
    let px = 0;
    let py = 0;
    /** The ghost lives in the stage, so it scrolls with it; past its edges it waits at the nearest point. */
    const follow = () => {
      if (!ghost) return;
      const r = stage.getBoundingClientRect();
      const clamp = (v: number, max: number, min = 44) => Math.max(min, Math.min(max - 44, v));
      ghost.style.left = `${clamp(px - r.left, r.width)}px`;
      ghost.style.top = `${clamp(py - r.top, r.height, 58)}px`;
      setTarget(hit(px, py));
    };
    const cancel = () => { setTarget(null); end(); };
    file.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      cancel(); // a drag whose release never arrived
      e.preventDefault();
      hidePreview(true);
      file.setPointerCapture(e.pointerId);
      dragging = true;
      scope.classList.add('is-dragging');
      ghost = file.cloneNode(true) as HTMLElement;
      ghost.classList.add('dfile-ghost');
      ghost.removeAttribute('data-dock-file');
      stage.appendChild(ghost);
      [px, py] = [e.clientX, e.clientY];
      follow();
      file.classList.add('is-lifted');
      addEventListener('scroll', follow, { passive: true });
      addEventListener('blur', cancel);
    });
    file.addEventListener('pointermove', (e) => {
      if (!ghost) return;
      if (!(e.buttons & 1)) { cancel(); return; } // released where the page could not see it
      [px, py] = [e.clientX, e.clientY];
      follow();
    });
    const end = () => {
      if (!ghost) return;
      ghost.remove();
      ghost = null;
      dragging = false;
      removeEventListener('scroll', follow);
      removeEventListener('blur', cancel);
      scope.classList.remove('is-dragging');
      file.classList.remove('is-lifted');
      const t = target;
      setTarget(null);
      if (!t) return;
      const name = S.file;
      if (t.dataset.app === 'trash') {
        file.classList.add('is-gone');
        say(fill(S.trashed, { file: name }));
        setTimeout(() => { file.classList.remove('is-gone'); file.classList.add('is-back'); setTimeout(() => file.classList.remove('is-back'), 700); }, 2600);
        return;
      }
      const app = t.dataset.app!;
      const appName = nameOf(t);
      const list = windows.get(app) ?? [];
      const title = `${name} · ${appName}`;
      const isNew = !list.length;
      list.unshift({ title });
      windows.set(app, list);
      setRunning(t);
      if (isNew) bounce(t);
      openWindow(t, title, isNew && !reduce.matches ? 700 : 0);
      say(fill(S.opened, { file: name, app: appName }));
    };
    file.addEventListener('pointerup', end);
    file.addEventListener('pointercancel', cancel);
    file.addEventListener('lostpointercapture', cancel); // after pointerup there is nothing left to cancel
  }

  // ---------------------------------------------------------------- toggles
  scope.querySelectorAll<HTMLButtonElement>('[data-dock-toggle]').forEach((b) => {
    b.addEventListener('click', () => {
      const on = b.getAttribute('aria-checked') !== 'true';
      b.setAttribute('aria-checked', String(on));
      if (b.dataset.dockToggle === 'autohide') scope.toggleAttribute('data-autohide', on);
    });
  });
  const styleBtns = [...scope.querySelectorAll<HTMLButtonElement>('[data-dock-style]')];
  styleBtns.forEach((b) => b.addEventListener('click', () => {
    const v = b.dataset.dockStyle!;
    styleBtns.forEach((x) => x.setAttribute('aria-pressed', String(x === b)));
    if (v === 'clear') scope.dataset.style = 'clear'; else delete scope.dataset.style;
    card.dataset.style = v;
  }));

  addEventListener('resize', () => { if (dock.classList.contains('is-hover')) measure(); if (previewFor) place(previewFor); });
}
