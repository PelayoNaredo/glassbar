/** Spotlight-like search used by the Ctrl+K palette and the inline demo. */
import { applyAccent, applyTheme } from '../prefs';

interface Data {
  t: any;
  accents: { id: string; hex: string; name: string }[];
  links: { settings: string; download: string; downloadFile: string };
  pages: { title: string; sub: string; href: string; icon: string; kw: string }[];
  icons: Record<string, string>;
}
interface Item { group: string; title: string; sub?: string; icon: string; big?: boolean; run: () => void | string }

let data: Data;
let wifiOn = true;
let btOn = true;

const fill = (s: string, v: Record<string, string>) => s.replace(/\{(\w+)\}/g, (_, k) => v[k] ?? '');
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);

/* ---- Safe arithmetic: + - * / % ^ and parentheses, no eval ---- */
function calc(src: string): number | null {
  const s = src.replace(/[×x]/g, '*').replace(/÷/g, '/').replace(/,/g, '.').replace(/\s+/g, '');
  if (!/^[\d.+\-*/%^()]+$/.test(s) || !/[+\-*/%^()]/.test(s.slice(1)) && !/^\(/.test(s)) return null;
  let i = 0;
  const peek = () => s[i];
  const num = (): number => {
    if (peek() === '(') { i++; const v = expr(); if (peek() !== ')') throw 0; i++; return v; }
    if (peek() === '-') { i++; return -num(); }
    if (peek() === '+') { i++; return num(); }
    const m = /^\d*\.?\d+(?:e[+-]?\d+)?/.exec(s.slice(i));
    if (!m) throw 0;
    i += m[0].length;
    return parseFloat(m[0]);
  };
  const pow = (): number => { const b = num(); if (peek() === '^') { i++; return b ** pow(); } return b; };
  const term = (): number => {
    let v = pow();
    while ('*/%'.includes(peek() ?? '#')) { const op = s[i++]; const r = pow(); v = op === '*' ? v * r : op === '/' ? v / r : v % r; }
    return v;
  };
  const expr = (): number => {
    let v = term();
    while (peek() === '+' || peek() === '-') { const op = s[i++]; const r = term(); v = op === '+' ? v + r : v - r; }
    return v;
  };
  try {
    const v = expr();
    return i === s.length && Number.isFinite(v) ? v : null;
  } catch { return null; }
}

const UNITS: Record<string, [string, number]> = {
  km: ['len', 1000], m: ['len', 1], cm: ['len', 0.01], mi: ['len', 1609.344], ft: ['len', 0.3048], in: ['len', 0.0254],
  kg: ['mass', 1], g: ['mass', 0.001], lb: ['mass', 0.45359237], oz: ['mass', 0.028349523],
  c: ['temp', 0], f: ['temp', 0],
};
function convert(q: string): string | null {
  const m = /^(-?[\d.,]+)\s*([a-z°]+)\s+(?:to|in|en|a)\s+([a-z°]+)$/i.exec(q.trim());
  if (!m) return null;
  const v = parseFloat(m[1].replace(',', '.'));
  const a = m[2].toLowerCase().replace('°', ''), b = m[3].toLowerCase().replace('°', '');
  const ua = UNITS[a], ub = UNITS[b];
  if (!ua || !ub || ua[0] !== ub[0] || Number.isNaN(v)) return null;
  let r: number;
  if (ua[0] === 'temp') r = a === b ? v : a === 'c' ? v * 9 / 5 + 32 : (v - 32) * 5 / 9;
  else r = (v * ua[1]) / ub[1];
  const n = (x: number) => (Math.round(x * 1000) / 1000).toLocaleString(undefined, { maximumFractionDigits: 3 });
  return `${n(v)} ${m[2]} = ${n(r)} ${m[3]}`;
}

function timerSeconds(q: string): [number, string] | null {
  const m = /^(?:timer\s+|temporizador\s+)?(?:(\d+)\s*h)?\s*(?:(\d+)\s*(?:m|min|mins|minutes?))?\s*(?:(\d+)\s*(?:s|sec|secs|seconds?))?$/i.exec(q.trim());
  if (!m || (!m[1] && !m[2] && !m[3])) return null;
  const sec = (+(m[1] || 0)) * 3600 + (+(m[2] || 0)) * 60 + (+(m[3] || 0));
  if (!sec || sec > 24 * 3600) return null;
  const label = [m[1] && `${m[1]} h`, m[2] && `${m[2]} min`, m[3] && `${m[3]} s`].filter(Boolean).join(' ');
  return [sec, label];
}

function copy(text: string) {
  navigator.clipboard?.writeText(text).catch(() => {});
}

function results(qRaw: string): Item[] {
  const T = data.t;
  const R = T.results;
  const G = T.groups;
  const q = qRaw.trim();
  const lq = q.toLowerCase();
  const out: Item[] = [];
  if (!q) return data.pages.slice(0, 6).map((p) => ({ group: G.pages, title: p.title, sub: p.sub, icon: p.icon, run: () => { location.href = p.href; } }));

  const mathSrc = lq.replace(/^(calc|=)\s*/, '');
  const v = calc(mathSrc);
  if (v !== null) {
    const shown = String(Math.round(v * 1e10) / 1e10);
    out.push({ group: G.top, title: `${mathSrc.replace(/\s+/g, ' ')} = ${shown}`, sub: `${R.calc} · ${R.calcHint}`, icon: 'calculator', big: true, run: () => { copy(shown); return R.copied; } });
  }
  const conv = convert(q);
  if (conv) out.push({ group: G.top, title: conv, sub: R.convert, icon: 'ruler', big: true, run: () => { copy(conv.split('= ')[1]); return R.copied; } });
  const tm = timerSeconds(q);
  if (tm) out.push({ group: G.commands, title: fill(R.timer, { label: tm[1] }), sub: R.timerHint, icon: 'timer', run: () => { window.dispatchEvent(new CustomEvent('Glassbar:timer', { detail: { seconds: tm[0] } })); return R.timerHint; } });

  const has = (...w: string[]) => w.some((x) => x.startsWith(lq) || (lq.length > 2 && x.includes(lq)));
  if (has('wifi', 'wi-fi', 'network', 'red')) out.push({ group: G.commands, title: R.wifi, sub: fill(R.wifiHint, { state: wifiOn ? R.on : R.off }), icon: 'wifi', run: () => { wifiOn = !wifiOn; window.dispatchEvent(new CustomEvent('Glassbar:wifi', { detail: { on: wifiOn } })); return `${R.wifi}: ${wifiOn ? R.on : R.off}`; } });
  if (has('bluetooth')) out.push({ group: G.commands, title: R.bluetooth, sub: fill(R.wifiHint, { state: btOn ? R.on : R.off }).replace(R.wifi, R.bluetooth), icon: 'bluetooth', run: () => { btOn = !btOn; window.dispatchEvent(new CustomEvent('Glassbar:bt', { detail: { on: btOn } })); return `${R.bluetooth}: ${btOn ? R.on : R.off}`; } });
  if (has('settings', 'preferences', 'configuración', 'configuracion')) out.push({ group: G.commands, title: R.settings, sub: R.settingsHint, icon: 'settings', run: () => { location.href = data.links.settings; } });
  if (has('dark', 'night', 'oscuro')) out.push({ group: G.commands, title: R.dark, sub: R.themeHint, icon: 'moon', run: () => { applyTheme('dark'); return R.dark; } });
  if (has('light', 'day', 'claro')) out.push({ group: G.commands, title: R.light, sub: R.themeHint, icon: 'sun', run: () => { applyTheme('light'); return R.light; } });
  if (has('lock')) out.push({ group: G.commands, title: R.lock, sub: R.lockHint, icon: 'lock', run: () => R.lockHint });
  if (has('download', 'install', 'exe')) out.push({ group: G.commands, title: R.download, sub: data.links.downloadFile.split('/').pop(), icon: 'download', run: () => { location.href = data.links.download; } });
  for (const a of data.accents) {
    if (lq.length > 1 && (a.name.toLowerCase().startsWith(lq) || a.id.startsWith(lq) || (lq.startsWith('accent') && lq.includes(a.id))))
      out.push({ group: G.commands, title: fill(R.accent, { name: a.name }), sub: R.accentHint, icon: 'palette', run: () => { applyAccent(a.id); return fill(R.accent, { name: a.name }); } });
  }

  const words = lq.split(/\s+/).filter(Boolean);
  const pages = data.pages
    .map((p) => {
      const hay = `${p.title} ${p.sub} ${p.kw}`.toLowerCase();
      const title = p.title.toLowerCase();
      let score = 0;
      for (const w of words) {
        if (title.startsWith(w)) score += 5;
        else if (title.includes(` ${w}`)) score += 3;
        else if (hay.includes(w)) score += 1;
        else return null;
      }
      return { p, score };
    })
    .filter(Boolean)
    .sort((a, b) => b!.score - a!.score)
    .slice(0, 5);
  for (const r of pages) out.push({ group: G.pages, title: r!.p.title, sub: r!.p.sub, icon: r!.p.icon, run: () => { location.href = r!.p.href; } });

  out.push({ group: G.web, title: fill(R.web, { q }), sub: R.webHint, icon: 'globe', run: () => { window.open(`https://duckduckgo.com/?q=${encodeURIComponent(q)}`, '_blank', 'noopener'); } });
  return out;
}

export default function init(root: HTMLElement) {
  if (!data) data = JSON.parse(document.getElementById('search-data')!.textContent!);
  const input = root.querySelector<HTMLInputElement>('.spot-input')!;
  const list = root.querySelector<HTMLUListElement>('.spot-list')!;
  const live = root.querySelector<HTMLElement>('[data-spot-live]')!;
  const isDialog = root.dataset.spotMode === 'dialog';
  const uid = root.id;
  let items: Item[] = [];
  let sel = 0;

  const paint = () => {
    const q = input.value;
    items = results(q);
    if (!isDialog && !q.trim()) items = [];
    sel = 0;
    let html = '';
    let group = '';
    // Like search.rs: the best match goes first, big (58 DIP), under its own "Top hit" header
    if (q.trim() && items.length) items[0] = { ...items[0], group: data.t.groups.top };
    items.forEach((it, n) => {
      if (it.group !== group) { group = it.group; html += `<li class="spot-group" role="presentation">${esc(group)}</li>`; }
      const best = n === 0 && !!q.trim();
      html += `<li class="spot-item${best ? ' is-big' : ''}" role="option" id="${uid}-o${n}" data-n="${n}" aria-selected="${n === sel}" style="--i:${n}">
        <span class="spot-ico${it.icon === 'calculator' ? ' is-calc' : ''}">${data.icons[it.icon] ?? data.icons.sparkles}</span>
        <span class="spot-text"><span class="spot-title${it.big ? ' big' : ''}">${esc(it.title)}</span>${it.sub ? `<span class="spot-sub">${esc(it.sub)}</span>` : ''}</span></li>`;
    });
    if (q.trim() && !items.length) html = `<li class="spot-empty" role="presentation">${esc(fill(data.t.empty, { q }))}</li>`;
    list.innerHTML = html;
    input.setAttribute('aria-expanded', String(items.length > 0));
    updateSel();
  };
  const updateSel = () => {
    list.querySelectorAll<HTMLElement>('.spot-item').forEach((li) => li.setAttribute('aria-selected', String(Number(li.dataset.n) === sel)));
    const cur = list.querySelector<HTMLElement>(`#${uid}-o${sel}`);
    if (cur) { input.setAttribute('aria-activedescendant', cur.id); cur.scrollIntoView({ block: 'nearest' }); }
    else input.removeAttribute('aria-activedescendant');
  };
  const runSel = () => {
    const it = items[sel];
    if (!it) return;
    const msg = it.run();
    if (typeof msg === 'string') {
      live.textContent = msg;
      const sub = list.querySelector(`#${uid}-o${sel} .spot-sub`);
      if (sub) sub.textContent = msg;
      if (isDialog && it.icon !== 'calculator' && it.icon !== 'ruler') setTimeout(() => (root as HTMLDialogElement).close(), 450);
    }
  };

  input.addEventListener('input', paint);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); sel = Math.min(items.length - 1, sel + 1); updateSel(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); sel = Math.max(0, sel - 1); updateSel(); }
    else if (e.key === 'Enter') { e.preventDefault(); runSel(); }
    else if (e.key === 'Escape' && !isDialog) { input.value = ''; paint(); }
  });
  list.addEventListener('pointermove', (e) => {
    const li = (e.target as Element).closest<HTMLElement>('.spot-item');
    if (li && Number(li.dataset.n) !== sel) { sel = Number(li.dataset.n); updateSel(); }
  });
  list.addEventListener('click', (e) => {
    const li = (e.target as Element).closest<HTMLElement>('.spot-item');
    if (li) { sel = Number(li.dataset.n); runSel(); }
  });
  root.querySelectorAll<HTMLElement>('[data-suggest]').forEach((b) =>
    b.addEventListener('click', () => { input.value = b.dataset.suggest!; paint(); input.focus(); }),
  );

  if (isDialog) {
    const dlg = root as HTMLDialogElement;
    root.addEventListener('spot:open', () => { input.value = ''; paint(); input.focus(); (window as any).__lenis?.stop(); });
    dlg.addEventListener('close', () => (window as any).__lenis?.start());
    dlg.addEventListener('click', (e) => { if (e.target === dlg) dlg.close(); });
  } else {
    paint();
  }
}
