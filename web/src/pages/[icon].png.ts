import type { APIRoute } from 'astro';
import { iconPng } from '../lib/og';

const SIZES: Record<string, number> = { 'apple-touch-icon': 180, 'icon-192': 192, 'icon-512': 512, 'favicon-32': 32 };

export function getStaticPaths() {
  return Object.keys(SIZES).map((icon) => ({ params: { icon } }));
}

export const GET: APIRoute = ({ params }) =>
  new Response(new Uint8Array(iconPng(SIZES[params.icon!])), { headers: { 'Content-Type': 'image/png' } });
