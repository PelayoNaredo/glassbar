/**
 * Locale registry. To publish a new language:
 *   1. Add its dictionary in src/i18n/<code>.ts (partial is fine, it falls back to English).
 *   2. Add its long-form content under src/content/<collection>/<code>/ (optional, falls back to English).
 *   3. Add the code to ENABLED_LOCALES below. Routes, hreflang, sitemap and the language picker follow automatically.
 */
export const DEFAULT_LOCALE = 'en' as const;

export const LOCALES = {
  en: { label: 'English', hreflang: 'en', ogLocale: 'en_US', dir: 'ltr' },
  es: { label: 'Español', hreflang: 'es', ogLocale: 'es_ES', dir: 'ltr' },
} as const;

export type Locale = keyof typeof LOCALES;

/** Only these locales are built. `es` ships as a sample and stays disabled until translated. */
export const ENABLED_LOCALES: Locale[] = ['en'];
