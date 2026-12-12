import type { APIRoute } from 'astro';
import { THEMES, themeFile } from '../../config/themes';

export const getStaticPaths = () => THEMES.map((t) => ({ params: { id: t.id }, props: { t } }));

export const GET: APIRoute = ({ props }) =>
  new Response(themeFile((props as any).t), { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
