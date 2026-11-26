import { defineConfig } from 'astro/config';
import sitemap from '@astrojs/sitemap';
import { SITE_URL } from './src/config/site';
import { DEFAULT_LOCALE, ENABLED_LOCALES, LOCALES } from './src/i18n/locales';

export default defineConfig({
  site: SITE_URL,
  trailingSlash: 'always',
  build: { format: 'directory', inlineStylesheets: 'always' },
  i18n: {
    defaultLocale: DEFAULT_LOCALE,
    locales: [...ENABLED_LOCALES],
    routing: { prefixDefaultLocale: false },
  },
  integrations: [
    sitemap({
      filter: (page) => !page.includes('/404'),
      i18n:
        ENABLED_LOCALES.length > 1
          ? {
              defaultLocale: DEFAULT_LOCALE,
              locales: Object.fromEntries(ENABLED_LOCALES.map((l) => [l, LOCALES[l].hreflang])),
            }
          : undefined,
    }),
  ],
  image: { responsiveStyles: false },
  markdown: { syntaxHighlight: false },
  prefetch: { prefetchAll: false, defaultStrategy: 'hover' },
  vite: {
    // Screenshots live in the repo's /docs folder, one level above the site.
    server: { fs: { allow: ['..'] } },
  },
});
