/** Smooth scrolling (Lenis) driven by GSAP's ticker so ScrollTrigger stays in sync. Desktop + motion only. */
import Lenis from 'lenis';
import { gsap } from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';

gsap.registerPlugin(ScrollTrigger);

let lenis: Lenis | null = null;

export function startLenis() {
  if (lenis) return lenis;
  lenis = new Lenis({ duration: 1.05, anchors: { offset: -64 }, prevent: (node) => !!node.closest?.('dialog,[data-lenis-prevent]') });
  lenis.on('scroll', ScrollTrigger.update);
  gsap.ticker.add((time) => lenis!.raf(time * 1000));
  gsap.ticker.lagSmoothing(0);
  (window as any).__lenis = lenis;
  return lenis;
}

export function getLenis() { return lenis; }
export { gsap, ScrollTrigger };
