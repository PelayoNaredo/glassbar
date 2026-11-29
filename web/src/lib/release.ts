import { REPO, RELEASE_FALLBACK, LATEST_RELEASE_URL } from '../config/site';

export interface ReleaseInfo {
  tag: string;
  date: string;
  exeName: string;
  exeSize: number;
  sizeLabel: string;
  zipName: string | null;
  zipUrl: string | null;
  stars: number;
  downloadUrl: string;
  pageUrl: string;
  fromApi: boolean;
}

function sizeLabel(bytes: number) {
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

async function getJson(url: string): Promise<any | null> {
  try {
    const ctrl = new AbortController();
    const t = setTimeout(() => ctrl.abort(), 6000);
    const headers: Record<string, string> = { Accept: 'application/vnd.github+json', 'User-Agent': 'glassbar-web-build' };
    if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
    const res = await fetch(url, { signal: ctrl.signal, headers });
    clearTimeout(t);
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  }
}

let pending: Promise<ReleaseInfo> | null = null;

/**
 * Assets a release can carry. Since the rename the app ships as `glassbar.exe` plus
 * `glassbar-vX.Y.Z-windows-x64.zip`. Releases up to v0.7.0 shipped `macbar.exe` and
 * `macbar-vX.Y.Z-windows-x64.zip`: they are still accepted, so the links keep working
 * while the latest release on GitHub is one of those.
 */
const EXE_PREFERENCE = [/^glassbar\.exe$/i, /^macbar\.exe$/i, /\.exe$/i];
const ZIP_PREFERENCE = [/^glassbar-v[\d.]+-windows-x64\.zip$/i, /^macbar-v[\d.]+-windows-x64\.zip$/i, /windows.*\.zip$/i];

function pick(assets: unknown, prefs: RegExp[]): any {
  if (!Array.isArray(assets)) return undefined;
  for (const re of prefs) {
    const a = assets.find((x: any) => typeof x?.name === 'string' && re.test(x.name));
    if (a) return a;
  }
  return undefined;
}

/** Latest release, read once per build from the GitHub API, with a static fallback. */
export function getRelease(): Promise<ReleaseInfo> {
  pending ??= (async () => {
    const offline = process.env.MACBAR_WEB_OFFLINE === '1';
    const [rel, repo] = offline
      ? [null, null]
      : await Promise.all([
          getJson(`https://api.github.com/repos/${REPO}/releases/latest`),
          getJson(`https://api.github.com/repos/${REPO}`),
        ]);
    const exe = pick(rel?.assets, EXE_PREFERENCE);
    const zip = pick(rel?.assets, ZIP_PREFERENCE);
    const tag: string = rel?.tag_name ?? RELEASE_FALLBACK.tag;
    const exeName: string = exe?.name ?? RELEASE_FALLBACK.exeName;
    const exeSize: number = exe?.size ?? RELEASE_FALLBACK.exeSize;
    // With the API, only a zip the release really has; without it, the one in the fallback
    const zipName: string | null = rel ? (zip?.name ?? null) : RELEASE_FALLBACK.zipName;
    return {
      tag,
      date: (rel?.published_at ?? RELEASE_FALLBACK.date).slice(0, 10),
      exeName,
      exeSize,
      sizeLabel: sizeLabel(exeSize),
      stars: repo?.stargazers_count ?? RELEASE_FALLBACK.stars,
      downloadUrl: `https://github.com/${REPO}/releases/download/${tag}/${exeName}`,
      zipName,
      zipUrl: zipName ? `https://github.com/${REPO}/releases/download/${tag}/${zipName}` : null,
      pageUrl: rel?.html_url ?? LATEST_RELEASE_URL,
      fromApi: Boolean(rel),
    };
  })();
  return pending;
}

export function formatDate(iso: string, lang: string) {
  return new Date(`${iso}T12:00:00Z`).toLocaleDateString(lang, { year: 'numeric', month: 'short', day: 'numeric' });
}
