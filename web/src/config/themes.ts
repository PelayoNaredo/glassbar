/**
 * Theme gallery. A Glassbar theme is three settings: the accent, the ink of the desktop widgets and their
 * style; optionally also the glass (blur, tint, edge, corners, shadow) and the font. To add one, append an entry here and open a pull request: the page, the `glassbar://` install link
 * and the downloadable `.glassbartema` file follow automatically.
 */
export type Theme = {
  id: string;
  name: string;
  by: string;
  /** `#RRGGBB`, or `windows` to follow the Windows accent. */
  accent: string;
  /** Widget ink: `auto` follows the wallpaper; `claro` is light text (dark wallpapers), `oscuro` dark text. */
  ink: 'auto' | 'claro' | 'oscuro';
  /** `flotante`: no background; `tarjeta`: dark glass cards. */
  style: 'flotante' | 'tarjeta';
  /** Wallpaper used for the preview only (CSS background). */
  preview: string;
  /**
   * Optional glass (Configuración → Perfiles y temas → Cristal). Each value is the option index; leave a
   * key out for the default look. Themes without `glass` install the default glass.
   * blur: 0 none · 1 soft (default) · 2 strong; tint: 0 less · 1 normal · 2 more; edge: 0 none · 1 normal
   * · 2 bright; radius: 0 less · 1 normal · 2 more; shadow: 0 none · 1 soft · 2 normal (default) · 3 strong.
   */
  glass?: Partial<Record<GlassKey, number>>;
  /** Optional font family, one of the app's list: `Segoe UI`, `Bahnschrift`, `Cascadia Mono`. */
  font?: 'Segoe UI' | 'Bahnschrift' | 'Cascadia Mono';
};

/** Glass settings and their key in the app's config (`cristal_*`). */
type GlassKey = 'blur' | 'tint' | 'edge' | 'radius' | 'shadow';
const GLASS_KEYS: Record<GlassKey, string> = { blur: 'cristal_desenfoque', tint: 'cristal_tinte', edge: 'cristal_borde', radius: 'cristal_radio', shadow: 'cristal_sombra' };

/** The optional keys of a theme (glass and font), as `key=value` pairs. */
const extras = (t: Theme): [string, string][] => [
  ...(Object.entries(t.glass ?? {}) as [GlassKey, number][]).map(([k, v]): [string, string] => [GLASS_KEYS[k], String(v)]),
  ...(t.font ? [['tipografia', t.font] as [string, string]] : []),
];

export const THEMES: Theme[] = [
  { id: 'default', name: 'Glassbar', by: 'Glassbar', accent: '#3B82F5', ink: 'auto', style: 'flotante', preview: 'linear-gradient(160deg, #3a4a63 0%, #1b2333 55%, #0d1018 100%)' },
  { id: 'midnight', name: 'Midnight', by: 'Glassbar', accent: '#8B5CF6', ink: 'claro', style: 'tarjeta', preview: 'linear-gradient(165deg, #2a2140 0%, #141022 60%, #08070d 100%)' },
  { id: 'blossom', name: 'Blossom', by: 'Glassbar', accent: '#EC4899', ink: 'oscuro', style: 'flotante', preview: 'linear-gradient(160deg, #fbe3ec 0%, #f3cfdc 50%, #e7b9cb 100%)' },
  { id: 'ember', name: 'Ember', by: 'Glassbar', accent: '#F97316', ink: 'claro', style: 'flotante', preview: 'linear-gradient(165deg, #5b2c17 0%, #2b150c 55%, #110906 100%)' },
  { id: 'fern', name: 'Fern', by: 'Glassbar', accent: '#22C55E', ink: 'auto', style: 'tarjeta', preview: 'linear-gradient(160deg, #2f4a3a 0%, #172a20 55%, #0a130e 100%)' },
  { id: 'paper', name: 'Paper', by: 'Glassbar', accent: '#EF4444', ink: 'oscuro', style: 'tarjeta', preview: 'linear-gradient(160deg, #f1efe9 0%, #e3e0d8 60%, #d4d0c6 100%)' },
  { id: 'graphite', name: 'Graphite', by: 'Glassbar', accent: '#9CA3AF', ink: 'claro', style: 'tarjeta', preview: 'linear-gradient(160deg, #3b3d42 0%, #1f2024 60%, #0e0e10 100%)' },
  { id: 'native', name: 'Native', by: 'Glassbar', accent: 'windows', ink: 'auto', style: 'flotante', preview: 'linear-gradient(160deg, #1d4f86 0%, #0f2a4d 55%, #07152a 100%)' },
];

/** The link the app registers: opens Glassbar, which asks before applying anything. */
export const themeLink = (t: Theme) =>
  `glassbar://tema?nombre=${encodeURIComponent(t.name)}&acento=${encodeURIComponent(t.accent)}&texto=${t.ink}&estilo=${t.style}` +
  extras(t).map(([k, v]) => `&${k}=${encodeURIComponent(v)}`).join('');

/** The same theme as a file for *Configuración → Perfiles → Importar tema*. */
export const themeFile = (t: Theme) =>
  `# Tema de Glassbar: ${t.name}\nacento = ${t.accent}\ntexto = ${t.ink}\nestilo = ${t.style}\n` + extras(t).map(([k, v]) => `${k} = ${v}\n`).join('');

/** Colour for the preview swatch (the Windows accent shows as the default Windows blue). */
export const swatch = (t: Theme) => (t.accent === 'windows' ? '#0078D4' : t.accent);
