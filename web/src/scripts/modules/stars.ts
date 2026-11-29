/** Live GitHub star count, fetched only when the GitHub menu is opened; falls back to the build-time value. */
import { REPO } from '../../config/site';

const KEY = 'glassbar-stars';

export default async function init(el: HTMLElement) {
  const show = (n: number) => {
    if (n < 1) return;
    el.textContent = (el.dataset.template || '{count}').replace('{count}', n.toLocaleString());
    el.hidden = false;
  };
  try {
    const cached = JSON.parse(sessionStorage.getItem(KEY) || 'null');
    if (cached && Date.now() - cached.at < 3600_000) return show(cached.n);
  } catch { /* storage unavailable */ }
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}`, { headers: { Accept: 'application/vnd.github+json' } });
    if (!res.ok) return;
    const n = (await res.json()).stargazers_count;
    if (typeof n === 'number') {
      show(n);
      try { sessionStorage.setItem(KEY, JSON.stringify({ n, at: Date.now() })); } catch { /* ignore */ }
    }
  } catch { /* offline: keep the build-time number */ }
}
