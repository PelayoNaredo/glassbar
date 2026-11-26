/** Before/after divider: the native range input drives --x (keyboard and screen readers work for free). */
export default function init(root: HTMLElement) {
  const range = root.querySelector<HTMLInputElement>('.ba-range')!;
  const set = () => root.style.setProperty('--x', `${range.value}%`);
  range.addEventListener('input', set);
  set();
}
