import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { z } from 'astro/zod';

const isoDate = z.union([z.string(), z.date()]).transform((d) => (typeof d === 'string' ? d : d.toISOString().slice(0, 10)));

/** Long-form content lives in one folder per locale: src/content/<collection>/<locale>/... */

const features = defineCollection({
  loader: glob({ pattern: '**/*.md', base: './src/content/features' }),
  schema: z.object({
    route: z.string(),
    order: z.number(),
    navKey: z.enum(['menubar', 'island', 'control', 'widgets', 'dock', 'search']),
    h1: z.string(),
    metaTitle: z.string(),
    description: z.string(),
    kicker: z.string(),
    lead: z.string(),
    demo: z.enum(['island', 'dock', 'widgets', 'menubar']),
    demoCaption: z.string(),
    shots: z.array(z.object({ file: z.string(), alt: z.string(), caption: z.string().optional() })).default([]),
    faq: z.array(z.object({ q: z.string(), a: z.string() })).default([]),
  }),
});

const guide = defineCollection({
  loader: glob({ pattern: '**/*.md', base: './src/content/guide' }),
  schema: z.object({ title: z.string() }),
});

const changelog = defineCollection({
  loader: glob({ pattern: '**/*.md', base: './src/content/changelog' }),
  schema: z.object({
    version: z.string(),
    date: isoDate.optional(),
    title: z.string(),
    unreleased: z.boolean().default(false),
  }),
});

const faq = defineCollection({
  loader: glob({ pattern: '**/*.json', base: './src/content/faq' }),
  schema: z.object({
    items: z.array(z.object({ id: z.string(), q: z.string(), a: z.string() })),
  }),
});

const legal = defineCollection({
  loader: glob({ pattern: '**/*.md', base: './src/content/legal' }),
  schema: z.object({ title: z.string(), updated: isoDate }),
});

export const collections = { features, guide, changelog, faq, legal };
