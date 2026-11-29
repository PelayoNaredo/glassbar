/**
 * Single source of truth for the deploy target.
 * Change SITE_URL once the domain is decided (or set PUBLIC_SITE_URL at build time).
 */
export const SITE_URL: string =
  (typeof process !== 'undefined' && process.env?.PUBLIC_SITE_URL) || 'https://glassbar.pages.dev';

export const REPO = 'PelayoNaredo/glassbar';
export const REPO_URL = `https://github.com/${REPO}`;
export const RELEASES_URL = `${REPO_URL}/releases`;
export const LATEST_RELEASE_URL = `${REPO_URL}/releases/latest`;
export const LICENSE_URL = `${REPO_URL}/blob/main/LICENSE`;
export const ISSUES_URL = `${REPO_URL}/issues`;

/**
 * Used when the GitHub API is unreachable at build time. Keep it in sync with the latest tag.
 * v0.7.0 is the last release published as macbar, so its real assets are still `macbar.exe` and
 * `macbar-v0.7.0-windows-x64.zip`. From the first Glassbar release on, set them to `glassbar.exe`
 * and `glassbar-vX.Y.Z-windows-x64.zip` (with the API reachable they are picked automatically).
 */
export const RELEASE_FALLBACK = {
  tag: 'v0.7.0',
  date: '2026-11-29',
  exeName: 'macbar.exe',
  zipName: 'macbar-v0.7.0-windows-x64.zip',
  exeSize: 3270656,
  stars: 0,
};

/** Measured numbers quoted on the site. Update them when you re-measure. */
export const METRICS = {
  ramMB: 230, // private working set, measured on Windows 11 with bar + island + widgets
  idleCpu: '~0%',
  electronTypicalMin: 300, // estimate, typical Electron desktop app (varies a lot)
  electronTypicalMax: 600,
};

export const ACCENTS = [
  { id: 'blue', hex: '#3B82F5' },
  { id: 'violet', hex: '#8B5CF6' },
  { id: 'pink', hex: '#EC4899' },
  { id: 'orange', hex: '#F97316' },
  { id: 'green', hex: '#22C55E' },
  { id: 'red', hex: '#EF4444' },
  { id: 'graphite', hex: '#9CA3AF' },
  { id: 'windows', hex: '#0078D4' },
] as const;

export type AccentId = (typeof ACCENTS)[number]['id'];
