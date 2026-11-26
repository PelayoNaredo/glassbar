import type { ImageMetadata } from 'astro';

/** Real app screenshots, read straight from the repository's /docs folder (single source). */
const files = import.meta.glob<{ default: ImageMetadata }>('../../../docs/*.png', { eager: true });

export function shot(name: string): ImageMetadata {
  const key = Object.keys(files).find((k) => k.endsWith(`/${name}`));
  if (!key) throw new Error(`Screenshot not found in /docs: ${name}`);
  return files[key].default;
}
