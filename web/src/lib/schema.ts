import { SITE_URL, REPO_URL, LICENSE_URL } from '../config/site';
import type { ReleaseInfo } from './release';

const abs = (path: string) => new URL(path, SITE_URL).href;

export function softwareApplication(rel: ReleaseInfo, description: string, screenshot: string) {
  return {
    '@context': 'https://schema.org',
    '@type': 'SoftwareApplication',
    name: 'Glassbar',
    description,
    applicationCategory: 'UtilitiesApplication',
    applicationSubCategory: 'Desktop customization',
    operatingSystem: 'Windows 11',
    processorRequirements: 'x64',
    softwareVersion: rel.tag.replace(/^v/, ''),
    datePublished: rel.date,
    fileSize: rel.sizeLabel,
    downloadUrl: rel.downloadUrl,
    installUrl: rel.downloadUrl,
    url: abs('/'),
    image: abs(screenshot),
    screenshot: abs(screenshot),
    license: LICENSE_URL,
    isAccessibleForFree: true,
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
    author: { '@type': 'Person', name: 'Pelayo Naredo', url: 'https://github.com/PelayoNaredo' },
    sameAs: [REPO_URL],
  };
}

export function faqPage(items: { q: string; a: string }[]) {
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: items.map((i) => ({
      '@type': 'Question',
      name: i.q,
      acceptedAnswer: { '@type': 'Answer', text: i.a },
    })),
  };
}

export function breadcrumbs(items: { name: string; path: string }[]) {
  return {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: items.map((i, n) => ({ '@type': 'ListItem', position: n + 1, name: i.name, item: abs(i.path) })),
  };
}

export function website(name: string, description: string) {
  return {
    '@context': 'https://schema.org',
    '@type': 'WebSite',
    name,
    description,
    url: abs('/'),
  };
}
