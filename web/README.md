# Glassbar website

The official site for [Glassbar](https://github.com/PelayoNaredo/glassbar). It is a static [Astro](https://astro.build) site. The page is itself a desktop running Glassbar: the menu bar, the island, the Dock, the Control Center, the widgets and the search all work in the browser.

## Commands

Run everything from `web/`:

| Command | What it does |
|---|---|
| `npm install` | Install dependencies (Node 22+) |
| `npm run dev` | Dev server at `http://localhost:4321` |
| `npm run build` | Production build into `web/dist/` |
| `npm run preview` | Serve the production build locally |

The build reads the latest release and the star count from the GitHub API. Without network access it falls back to `RELEASE_FALLBACK` in `src/config/site.ts`. Set `MACBAR_WEB_OFFLINE=1` to skip the API, or `GITHUB_TOKEN` to avoid rate limits in CI.

## Configuration

Everything that depends on the deploy target lives in **`src/config/site.ts`**:

- `SITE_URL`: the domain (placeholder `https://glassbar.pages.dev`). Change it here or set `PUBLIC_SITE_URL` at build time. Canonical URLs, Open Graph, hreflang, the sitemap, `robots.txt` and `llms.txt` all derive from it.
- `METRICS`: the numbers quoted on the site (measured RAM, the Electron range, which is labelled as an estimate).
- `RELEASE_FALLBACK`: used when GitHub is unreachable at build time.
- `ACCENTS`: the 8 accents, the same values as `src/profiles.rs` in the app.

## Structure

```
web/
  astro.config.ts          site, i18n routing, sitemap
  public/favicon.svg
  src/
    config/site.ts         domain, repo, metrics, accents
    config/nav.ts          route map shared by the menu bar, footer and search
    i18n/
      locales.ts           locale registry + ENABLED_LOCALES
      en.ts                every UI string (source of truth)
      es.ts                partial Spanish sample (disabled)
      index.ts             useT(), fmt(), localizePath(), getStaticPaths helper
    content/               long-form content, one folder per locale
      features/en/*.md     the 4 SEO feature pages
      guide/en/guide.md    install, settings, shortcuts
      changelog/en/*.md    one file per release (+ unreleased.md)
      faq/en.json          FAQ (also feeds FAQPage JSON-LD)
      legal/en/privacy.md
    layouts/Base.astro     <head>: SEO, OG/Twitter, hreflang, JSON-LD, theme boot script
    components/
      MenuBar.astro        the site navigation, built as a Glassbar menu bar
      demos/               Island, Dock, DockStage, ControlCenter, Widgets, Spotlight, BeforeAfter, MenuBarDemo
      sections/            Hero, Stats, IslandStory, FinalCta
    scripts/
      boot.ts              always loaded: menus, clock, theme/accent, Ctrl+K, lazy hydration
      modules/*.ts         one module per demo, imported only when it scrolls into view
    pages/
      [...lang]/...        every page, generated once per enabled locale
      og/[slug].png.ts     Open Graph images rendered at build time (Satori + resvg)
      [icon].png.ts        favicon/apple-touch/manifest icons
      robots.txt.ts, llms.txt.ts, manifest.webmanifest.ts, 404.astro
```

### Demos that match the app

Every demo takes its sizes, colours, fonts and curves from **`src/styles/app-tokens.css`**, where each value names the Rust constant or drawing call it comes from (bar, island, card, panels, Control Center, search, Dock, widgets). 1 CSS px = 1 DIP of the app. When the app changes, update the token there.

The reference images come from the app's offscreen renders, run with `MACBAR_DEMO=1` (demo data) and a temporary `APPDATA`: `MACBAR_PANELSHOT=<dir>` (panels and Control Center, dark and light; `MACBAR_PANELSHOT_IDIOMA=en`), `MACBAR_DOCKSHOT=<dir>` and `MACBAR_WIDGETSHOT=<dir>`. The English ones used on the feature pages live in `src/assets/shots/`.

Screenshots are read straight from the repository's `/docs` folder (`src/lib/shots.ts`), so the app's README and the site share the same files. `astro:assets` turns them into AVIF/WebP at several widths.

### Interactive demos without a framework

Each demo is plain HTML rendered at build time, so it shows up with JavaScript disabled. Its behaviour lives in `src/scripts/modules/<name>.ts`. Elements marked `data-island="<name>"` are hydrated by `boot.ts` with an `IntersectionObserver` and a dynamic `import()`: the same idea as Astro's `client:visible`, without shipping a UI runtime. GSAP and ScrollTrigger load only with the Dynamic Island story. GSAP Flip loads on the first interaction with the widgets. Lenis (smooth scrolling) loads on idle, on desktop, and only when motion is allowed.

Motion uses CSS springs (`linear()` easing) and respects `prefers-reduced-motion`. Page navigation uses native cross-document View Transitions.

## Adding a language (3 steps)

1. Create `src/i18n/<code>.ts` exporting a `DeepPartial<Dict>`. Anything you leave out falls back to English. `src/i18n/es.ts` is a working example. Add it to the `dictionaries` map in `src/i18n/index.ts`.
2. Optionally translate long-form content by copying `src/content/*/en/` to `src/content/*/<code>/`. Missing entries fall back to English.
3. Add the code to `ENABLED_LOCALES` in `src/i18n/locales.ts` (and to `LOCALES` if it is new).

The new locale is then built under `/<code>/`. `hreflang` + `x-default`, sitemap alternates, the language picker in the menu bar (shown only with more than one locale), `<html lang>` and the OG images follow automatically.

## SEO checklist (built in)

- Unique `<title>` and meta description per page, canonical URL, trailing slashes.
- Open Graph and Twitter cards with a generated 1200×630 image per page (`/og/<lang>-<page>.png`).
- JSON-LD: `WebSite`, `SoftwareApplication` (home, download), `FAQPage` (home, guide, feature pages), `BreadcrumbList` (inner pages).
- `sitemap-index.xml` (@astrojs/sitemap, with i18n alternates when several locales are on), `robots.txt`, `llms.txt`, web manifest, favicons, custom 404.

## Deploy

The output is a static folder (`web/dist`).

### Cloudflare Pages (how the official site is published)

[`.github/workflows/web.yml`](../.github/workflows/web.yml) builds the site and publishes it to the Cloudflare Pages project `glassbar` on every push to `main` that changes `web/` or the screenshots in `docs/`. It can also be run by hand from the *Actions* tab. It needs two repository secrets:

- `CLOUDFLARE_API_TOKEN`: an API token with the **Cloudflare Pages: Edit** permission.
- `CLOUDFLARE_ACCOUNT_ID`: the account that owns the project.

To publish from your own machine instead: `npm run build`, then `npx wrangler pages deploy dist --project-name glassbar --branch main`.

For a custom domain, add it to the Pages project and set `SITE_URL` (or `PUBLIC_SITE_URL`) to it. The build reads screenshots from `../docs`, which is inside the repository clone, so it works as is.

### GitHub Pages

Use a workflow that runs `npm ci && npm run build` in `web/` and uploads `web/dist` with `actions/upload-pages-artifact`. Use a custom domain. If you serve the site from `https://<user>.github.io/glassbar/` instead, add `base: '/glassbar'` to `astro.config.ts`; internal links go through `localizePath()`, which respects `BASE_URL`.

## Privacy

The site has no analytics, cookies or third-party scripts. Fonts are self-hosted. The only outside request is the GitHub star count, fetched by the browser when the GitHub menu is opened.
