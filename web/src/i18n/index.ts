import en, { type Dict } from './en';
import es from './es';
import { DEFAULT_LOCALE, ENABLED_LOCALES, LOCALES, type Locale } from './locales';

export { DEFAULT_LOCALE, ENABLED_LOCALES, LOCALES, type Locale };

export type DeepPartial<T> = T extends readonly (infer U)[]
  ? readonly DeepPartial<U>[] | T
  : T extends object
    ? { [K in keyof T]?: DeepPartial<T[K]> }
    : T;

const dictionaries: Record<Locale, DeepPartial<Dict>> = { en, es };

function merge<T>(base: T, over: unknown): T {
  if (over === undefined || over === null) return base;
  if (Array.isArray(base) || typeof base !== 'object' || base === null) return over as T;
  const out: Record<string, unknown> = { ...(base as Record<string, unknown>) };
  for (const [k, v] of Object.entries(over as Record<string, unknown>)) {
    out[k] = merge((base as Record<string, unknown>)[k], v);
  }
  return out as T;
}

const cache = new Map<Locale, Dict>();

/** Full dictionary for a locale; missing keys fall back to English. */
export function useT(lang: Locale = DEFAULT_LOCALE): Dict {
  let d = cache.get(lang);
  if (!d) {
    d = lang === DEFAULT_LOCALE ? en : merge(en, dictionaries[lang]);
    cache.set(lang, d);
  }
  return d;
}

/** Fills {placeholders}. */
export function fmt(str: string, vars: Record<string, string | number> = {}): string {
  return str.replace(/\{(\w+)\}/g, (_, k) => (k in vars ? String(vars[k]) : `{${k}}`));
}

/** Locale from the `[...lang]` route param. */
export function langFromParam(param: string | undefined): Locale {
  return param && (ENABLED_LOCALES as string[]).includes(param) ? (param as Locale) : DEFAULT_LOCALE;
}

/** getStaticPaths helper: one entry per enabled locale (default locale has no prefix). */
export function localeStaticPaths() {
  return ENABLED_LOCALES.map((l) => ({ params: { lang: l === DEFAULT_LOCALE ? undefined : l } }));
}

const BASE = (import.meta.env.BASE_URL ?? '/').replace(/\/$/, '');

/** Builds an internal URL for a locale: localizePath('/guide', 'es') -> '/es/guide'. */
export function localizePath(path: string, lang: Locale = DEFAULT_LOCALE): string {
  const [raw, hash] = path.split('#');
  let clean = raw.startsWith('/') ? raw : `/${raw}`;
  if (!clean.endsWith('/')) clean += '/'; // trailingSlash: 'always'
  const prefixed = lang === DEFAULT_LOCALE ? clean : `/${lang}${clean}`;
  return `${BASE}${prefixed}${hash ? `#${hash}` : ''}`;
}

/** Strips the locale prefix from a pathname: '/es/guide' -> '/guide'. */
export function unlocalizePath(pathname: string): string {
  let p = pathname.startsWith(BASE) ? pathname.slice(BASE.length) : pathname;
  for (const l of ENABLED_LOCALES) {
    if (l === DEFAULT_LOCALE) continue;
    if (p === `/${l}`) return '/';
    if (p.startsWith(`/${l}/`)) p = p.slice(l.length + 1);
  }
  return p.length > 1 ? p.replace(/\/$/, '') : '/';
}
