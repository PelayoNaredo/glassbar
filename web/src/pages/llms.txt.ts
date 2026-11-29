import type { APIRoute } from 'astro';
import { SITE_URL, REPO_URL, METRICS } from '../config/site';
import { useT, DEFAULT_LOCALE } from '../i18n';
import { getFeatures, getFaq } from '../lib/content';
import { getRelease } from '../lib/release';

export const GET: APIRoute = async () => {
  const t = useT(DEFAULT_LOCALE);
  const rel = await getRelease();
  const abs = (p: string) => new URL(p, SITE_URL).href;
  const feats = (await getFeatures(DEFAULT_LOCALE)) as any[];
  const faq = await getFaq(DEFAULT_LOCALE);
  const body = `# Glassbar

> ${t.meta.home.description}

Glassbar is a free, open-source (MIT) app for Windows 11 written in Rust with Win32, Direct2D and DirectComposition (no Electron, no WebView). It ships as a single .exe (${rel.tag}, ${rel.sizeLabel}), uses about ${METRICS.ramMB} MB of private memory with the bar, island and widgets running, and about 0% CPU when idle. It collects no data.

## Pages

- [Home](${abs('/')}): overview with interactive demos
- [Download](${abs('/download/')}): latest release, requirements, install steps
- [Guide](${abs('/guide/')}): install, settings, shortcuts, search commands, FAQ
- [Changelog](${abs('/changelog/')}): release notes
- [Privacy](${abs('/privacy/')}): the app and site collect no data
${feats.map((f) => `- [${f.data.h1}](${abs(`/features/${f.data.route}/`)}): ${f.data.description}`).join('\n')}

## FAQ

${faq.map((q) => `- **${q.q}** ${q.a}`).join('\n')}

## Source

- Repository: ${REPO_URL}
- Latest release: ${rel.pageUrl}
`;
  return new Response(body, { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
};
