/** Pinned Dynamic Island story: the stage sticks while each step scrolls past (ScrollTrigger picks the state). */
import { gsap } from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';

gsap.registerPlugin(ScrollTrigger);

export default function init(root: HTMLElement) {
  const island = root.querySelector<HTMLElement>('[data-bi]')!;
  const steps = [...root.querySelectorAll<HTMLElement>('[data-step]')];
  const dots = [...root.querySelectorAll<HTMLElement>('[data-dot]')];
  const set = (i: number) => {
    island.dataset.state = steps[i].dataset.state!;
    steps.forEach((s, n) => s.classList.toggle('is-active', n === i));
    dots.forEach((d, n) => d.classList.toggle('is-on', n === i));
  };
  set(0);
  steps.forEach((step, i) => {
    ScrollTrigger.create({
      trigger: step,
      start: 'top 60%',
      end: 'bottom 60%',
      onToggle: (self) => { if (self.isActive) set(i); },
    });
  });
}
