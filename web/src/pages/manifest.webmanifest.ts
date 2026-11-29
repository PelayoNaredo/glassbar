import type { APIRoute } from 'astro';
import { useT, DEFAULT_LOCALE } from '../i18n';

export const GET: APIRoute = () => {
  const t = useT(DEFAULT_LOCALE);
  return new Response(
    JSON.stringify({
      name: 'Glassbar',
      short_name: 'Glassbar',
      description: t.footer.tagline,
      start_url: '/',
      display: 'standalone',
      background_color: '#0a0a0c',
      theme_color: '#0a0a0c',
      icons: [
        { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
        { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
        { src: '/favicon.svg', sizes: 'any', type: 'image/svg+xml' },
      ],
    }),
    { headers: { 'Content-Type': 'application/manifest+json' } },
  );
};
