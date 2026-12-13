import type { APIRoute } from 'astro';
import { ENABLED_LOCALES, useT, fmt } from '../../i18n';
import { getFeatures } from '../../lib/content';
import { getRelease } from '../../lib/release';
import { ogPng } from '../../lib/og';

export async function getStaticPaths() {
  const rel = await getRelease();
  const out: { params: { slug: string }; props: { title: string; kicker: string; footer: string; nav: string; cta: string } }[] = [];
  for (const lang of ENABLED_LOCALES) {
    const t = useT(lang);
    const footer = `${rel.tag} · ${rel.sizeLabel} · Windows 11 · ${t.hero.chipNative}`;
    const add = (key: string, title: string, kicker: string) => out.push({ params: { slug: `${lang}-${key}` }, props: { title, kicker, footer, nav: [t.nav.menuFeatures, t.nav.menuDownload, t.nav.menuGuide].join('   '), cta: t.nav.download } });
    add('home', t.hero.title, t.hero.eyebrow);
    add('features', t.feature.allTitle, t.nav.menuFeatures);
    add('download', fmt(t.cta.button, { version: rel.tag }), t.nav.menuDownload);
    add('guide', t.meta.guide.title.replace(/^Glassbar guide: /i, ''), t.nav.menuGuide);
    add('changelog', t.changelog.lead, t.nav.menuChangelog);
    add('themes', t.themes.lead.split('.')[0] + '.', t.themes.h1);
    add('privacy', t.meta.privacy.description.split('.')[0] + '.', t.privacy.h1);
    for (const f of (await getFeatures(lang)) as any[]) add(`feature-${f.data.route}`, f.data.h1, f.data.kicker);
  }
  return out;
}

export const GET: APIRoute = async ({ props }) => {
  const png = await ogPng(props as any);
  return new Response(new Uint8Array(png), { headers: { 'Content-Type': 'image/png' } });
};
