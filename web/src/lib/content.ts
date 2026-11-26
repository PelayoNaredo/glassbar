import { getCollection, getEntry, type CollectionKey } from 'astro:content';
import { DEFAULT_LOCALE, type Locale } from '../i18n';

/** Entry for a locale, falling back to the default locale when it has not been translated. */
export async function getLocalized<C extends CollectionKey>(collection: C, id: string, lang: Locale) {
  return (
    (await getEntry(collection, `${lang}/${id}` as any)) ??
    (await getEntry(collection, `${DEFAULT_LOCALE}/${id}` as any))
  );
}

/** Every entry of a collection for a locale, filling untranslated ones from the default locale. */
export async function getLocalizedAll<C extends CollectionKey>(collection: C, lang: Locale) {
  const all = await getCollection(collection);
  const byKey = new Map<string, (typeof all)[number]>();
  for (const e of all) {
    const [loc, ...rest] = e.id.split('/');
    const key = rest.join('/');
    if (loc === DEFAULT_LOCALE && !byKey.has(key)) byKey.set(key, e);
    if (loc === lang) byKey.set(key, e);
  }
  return [...byKey.values()];
}

export async function getFeatures(lang: Locale) {
  const list = await getLocalizedAll('features', lang);
  return list.sort((a: any, b: any) => a.data.order - b.data.order);
}

export async function getFaq(lang: Locale) {
  const entry = (await getEntry('faq', lang as any)) ?? (await getEntry('faq', DEFAULT_LOCALE as any));
  return entry?.data.items ?? [];
}
