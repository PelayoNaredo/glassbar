/** Build-time Open Graph images (1200x630) rendered with Satori + resvg. No client cost. */
import satori from 'satori';
import { Resvg } from '@resvg/resvg-js';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
let fonts: { name: string; data: Buffer; weight: 400 | 600 | 700; style: 'normal' }[] | null = null;

async function loadFonts() {
  if (fonts) return fonts;
  const f = (w: number) => readFile(require.resolve(`@fontsource/inter/files/inter-latin-${w}-normal.woff`));
  const [r, s, b] = await Promise.all([f(400), f(600), f(700)]);
  fonts = [
    { name: 'Inter', data: r, weight: 400, style: 'normal' },
    { name: 'Inter', data: s, weight: 600, style: 'normal' },
    { name: 'Inter', data: b, weight: 700, style: 'normal' },
  ];
  return fonts;
}

type Node = { type: string; props: Record<string, any> };
const h = (type: string, style: Record<string, any>, children?: any): Node => ({ type, props: { style, children } });

export async function ogPng(opts: { title: string; kicker: string; footer: string; nav: string; cta: string; accent?: string }) {
  const accent = opts.accent ?? '#3B82F5';
  const bar = h('div', { position: 'absolute', top: 0, left: 0, right: 0, height: 56, display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '0 28px', background: 'rgba(255,255,255,0.06)', borderBottom: '1px solid rgba(255,255,255,0.1)' }, [
    h('div', { display: 'flex', alignItems: 'center', gap: 18, color: '#fff', fontSize: 20, fontWeight: 700 }, [
      h('div', { width: 22, height: 20, borderRadius: 6, border: '2.5px solid #fff' }),
      'Glassbar',
      h('div', { color: 'rgba(255,255,255,0.6)', fontWeight: 400, fontSize: 18 }, opts.nav),
    ]),
    h('div', { display: 'flex', alignItems: 'center', justifyContent: 'space-between', width: 150, height: 34, borderRadius: 17, background: '#000', padding: '0 10px', border: '1px solid rgba(255,255,255,0.14)' }, [
      h('div', { width: 20, height: 20, borderRadius: 10, backgroundImage: 'linear-gradient(135deg,#ff6b4a,#f72585,#7b2ff7)' }),
      h('div', { display: 'flex', gap: 3 }, [10, 16, 12, 18, 8].map((x) => h('div', { width: 4, height: x, borderRadius: 2, background: '#ff6f91' }))),
    ]),
    h('div', { display: 'flex', alignItems: 'center', height: 32, padding: '0 16px', borderRadius: 16, background: accent, color: '#fff', fontSize: 16, fontWeight: 600 }, opts.cta),
  ]);
  const dock = h('div', { position: 'absolute', bottom: 28, right: 60, display: 'flex', gap: 10, padding: 10, borderRadius: 22, background: 'rgba(255,255,255,0.12)', border: '1px solid rgba(255,255,255,0.2)' },
    ['#5fb2ff', '#4ade80', '#fb7185', '#fbbf24', '#a78bfa', '#71717a'].map((c) => h('div', { width: 46, height: 46, borderRadius: 12, background: c })));
  const tree = h('div', {
    width: 1200, height: 630, display: 'flex', flexDirection: 'column', position: 'relative', fontFamily: 'Inter', color: '#fff',
    backgroundColor: '#0a0a0c',
    backgroundImage: `radial-gradient(circle at 15% 20%, ${accent}66 0%, transparent 45%), radial-gradient(circle at 90% 30%, #7b2ff755 0%, transparent 45%), radial-gradient(circle at 50% 120%, #0f766e88 0%, transparent 55%)`,
  }, [
    bar,
    h('div', { display: 'flex', flexDirection: 'column', padding: '150px 72px 0', gap: 22 }, [
      h('div', { display: 'flex', alignItems: 'center', gap: 12, fontSize: 24, color: 'rgba(255,255,255,0.72)', fontWeight: 600 }, [
        h('div', { width: 10, height: 10, borderRadius: 5, background: accent }), opts.kicker,
      ]),
      h('div', { fontSize: opts.title.length > 48 ? 64 : 80, fontWeight: 700, letterSpacing: '-0.045em', lineHeight: 1.02, maxWidth: 980 }, opts.title),
    ]),
    h('div', { position: 'absolute', bottom: 46, left: 72, fontSize: 22, color: 'rgba(255,255,255,0.6)' }, opts.footer),
    dock,
  ]);
  const svg = await satori(tree as any, { width: 1200, height: 630, fonts: await loadFonts() });
  return new Resvg(svg, { fitTo: { mode: 'width', value: 1200 } }).render().asPng();
}

/** App icon PNGs (favicon fallback, apple-touch-icon, manifest icons). */
export function iconPng(size: number) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect width="64" height="64" rx="15" fill="#0b0b0f"/>
  <rect x="8" y="10" width="48" height="11" rx="5.5" fill="#fff" fill-opacity=".92"/>
  <rect x="24" y="12.5" width="16" height="6" rx="3" fill="#0b0b0f"/>
  <circle cx="28" cy="15.5" r="1.7" fill="#3B82F5"/>
  <rect x="16" y="45" width="32" height="9" rx="4.5" fill="#fff" fill-opacity=".35"/>
</svg>`;
  return new Resvg(svg, { fitTo: { mode: 'width', value: size } }).render().asPng();
}
