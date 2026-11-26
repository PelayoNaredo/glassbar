import type { ImageMetadata } from 'astro';

/**
 * Real app screenshots: the repository's /docs folder (shared with the README) and, for the site, the
 * English offscreen renders in src/assets/shots (MACBAR_PANELSHOT, MACBAR_DOCKSHOT, MACBAR_WIDGETSHOT
 * with MACBAR_DEMO=1: demo data only).
 */
const files = {
  ...import.meta.glob<{ default: ImageMetadata }>('../../../docs/*.png', { eager: true }),
  ...import.meta.glob<{ default: ImageMetadata }>('../assets/shots/*.png', { eager: true }),
};

export function shot(name: string): ImageMetadata {
  const key = Object.keys(files).find((k) => k.endsWith(`/${name}`));
  if (!key) throw new Error(`Screenshot not found: ${name}`);
  return files[key].default;
}
