/** Sample data and chart geometry for the desktop widgets demo, worked out at build time. */
export type Pt = [number, number];

/** Deterministic random walk. */
export function series(n: number, seed: number, drift = 0, step = 9, start = 50): number[] {
  let s = seed, v = start;
  const out: number[] = [];
  for (let i = 0; i < n; i++) {
    s = (s * 9301 + 49297) % 233280;
    v += (s / 233280 - 0.5 + drift) * step;
    out.push(v);
  }
  return out;
}

/** Smooth curve through evenly spaced points (Catmull-Rom). */
export function smooth(p: Pt[]): string {
  const at = (i: number) => p[Math.max(0, Math.min(p.length - 1, i))];
  const f = (n: number) => n.toFixed(1);
  let d = `M${f(p[0][0])} ${f(p[0][1])}`;
  for (let i = 1; i < p.length; i++) {
    const [a, b, c, e] = [at(i - 2), at(i - 1), at(i), at(i + 1)];
    d += `C${f(b[0] + (c[0] - a[0]) / 6)} ${f(b[1] + (c[1] - a[1]) / 6)} ${f(c[0] - (e[0] - b[0]) / 6)} ${f(c[1] - (e[1] - b[1]) / 6)} ${f(c[0])} ${f(c[1])}`;
  }
  return d;
}

/** A quote line fitted to w × h, with its high, low and last points and the previous close. */
export function quote(seed: number, up: boolean, w: number, h: number, n = 30) {
  const v = series(n, seed, up ? 0.12 : -0.12, 22);
  const lo = Math.min(...v), hi = Math.max(...v);
  const pts = v.map((y, i): Pt => [(i / (n - 1)) * w, 3 + (1 - (y - lo) / (hi - lo)) * (h - 6)]);
  const line = smooth(pts);
  return {
    line, fill: `${line}L${w} ${h}L0 ${h}Z`, last: pts[n - 1], hi: pts[v.indexOf(hi)], lo: pts[v.indexOf(lo)],
    base: Math.min(h - 4, Math.max(4, pts[0][1])),
  };
}

/** The next 24 hours from a morning: temperature curve, rain chance and the labels under it. */
export const HOURS = Array.from({ length: 25 }, (_, i) => {
  const h = (9 + i) % 24;
  return { h, temp: 18 + 5 * Math.sin(((h - 9) / 24) * Math.PI * 2), rain: Math.max(0, 60 * Math.exp(-((i - 17) ** 2) / 22)) };
});

export const PROJECTS = [
  { name: 'glassbar', lang: 'Rust', branch: 'main', changes: 3, age: [1, 'h'], dot: '#dea584' },
  { name: 'portfolio-web', lang: 'TypeScript', branch: 'main', changes: 0, age: [20, 'h'], dot: '#3178c6' },
  { name: 'tasks-api', lang: 'Go', branch: 'dev', changes: 7, age: [2, 'd'], dot: '#00add8' },
  { name: 'platformer', lang: 'C#', branch: 'main', changes: 0, age: [5, 'd'], dot: '#5fbf3f' },
  { name: 'dotfiles', lang: 'Shell', branch: 'main', changes: 1, age: [1, 'w'], dot: '#89e051' },
  { name: 'notes', lang: 'Markdown', branch: 'main', changes: 0, age: [3, 'w'], dot: '#8b8b8b' },
] as const;

export const QUOTES = [
  { sym: 'DEMO', px: '182.40', pct: 1.84, seed: 11, open: true },
  { sym: 'ACRN', px: '6.92', pct: -1.11, seed: 23, open: true },
  { sym: 'NOVA', px: '228.41', pct: 0.52, seed: 5, open: false },
  { sym: 'COIN', px: '61,204.50', pct: 2.31, seed: 42, open: true },
  { sym: 'LMNT', px: '415.20', pct: -0.88, seed: 77, open: false },
] as const;
