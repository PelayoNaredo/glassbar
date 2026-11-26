/** Raw Lucide SVG strings for icons that client scripts insert at runtime. */
const icons = import.meta.glob<string>('/node_modules/lucide-static/icons/*.svg', { query: '?raw', import: 'default', eager: true });

export function iconSvg(name: string, size = 18): string {
  const raw = icons[`/node_modules/lucide-static/icons/${name}.svg`];
  if (!raw) throw new Error(`Unknown icon: ${name}`);
  return raw
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\swidth="\d+"/, ` width="${size}"`)
    .replace(/\sheight="\d+"/, ` height="${size}"`)
    .replace(/stroke-width="2"/, 'stroke-width="1.75"')
    .replace(/class="[^"]*"/, 'aria-hidden="true"')
    .replace(/\s+/g, ' ')
    .trim();
}

export function iconMap(names: string[], size = 18) {
  return Object.fromEntries(names.map((n) => [n, iconSvg(n, size)]));
}
