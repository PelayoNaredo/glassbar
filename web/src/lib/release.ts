import { REPO, RELEASE_FALLBACK, LATEST_RELEASE_URL } from '../config/site';

export interface ReleaseInfo {
  tag: string;
  date: string;
  exeName: string;
  exeSize: number;
  sizeLabel: string;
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
    const headers: Record<string, string> = { Accept: 'application/vnd.github+json', 'User-Agent': 'macbar-web-build' };
    if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
    const res = await fetch(url, { signal: ctrl.signal, headers });
    clearTimeout(t);
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  }
}

let pending: Promise<ReleaseInfo> | null = null;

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
    const exe = rel?.assets?.find((a: any) => /\.exe$/i.test(a.name));
    const tag: string = rel?.tag_name ?? RELEASE_FALLBACK.tag;
    const exeName: string = exe?.name ?? RELEASE_FALLBACK.exeName;
    const exeSize: number = exe?.size ?? RELEASE_FALLBACK.exeSize;
    return {
      tag,
      date: (rel?.published_at ?? RELEASE_FALLBACK.date).slice(0, 10),
      exeName,
      exeSize,
      sizeLabel: sizeLabel(exeSize),
      stars: repo?.stargazers_count ?? RELEASE_FALLBACK.stars,
      downloadUrl: `https://github.com/${REPO}/releases/download/${tag}/${exeName}`,
      pageUrl: rel?.html_url ?? LATEST_RELEASE_URL,
      fromApi: Boolean(rel),
    };
  })();
  return pending;
}

export function formatDate(iso: string, lang: string) {
  return new Date(`${iso}T12:00:00Z`).toLocaleDateString(lang, { year: 'numeric', month: 'short', day: 'numeric' });
}
