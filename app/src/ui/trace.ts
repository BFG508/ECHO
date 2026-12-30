import { element } from './dom.js';

const MARKS = 64;
const MARKS_PER_PULSE = 16;

/** Height of a mark in percent: a pulse that returns four times, weaker each time. */
function level(index: number): number {
  const echo = Math.floor(index / MARKS_PER_PULSE);
  const position = index % MARKS_PER_PULSE;
  return Math.max(5, 100 * 0.62 ** echo * Math.exp(-position / 4.5));
}

export interface Trace {
  readonly node: HTMLElement;
  /** Dims the share of the marks that corresponds to the time already used. */
  update(remainingSeconds: number): void;
}

/** Draws a lifetime as a fading echo. Decorative: the countdown next to it says the same in text. */
export function createTrace(lifetimeSeconds: number): Trace {
  const node = element('div', 'trace');
  node.setAttribute('aria-hidden', 'true');
  const marks = Array.from({ length: MARKS }, (_, index) => {
    const mark = element('i');
    mark.style.setProperty('--level', level(index).toFixed(1));
    return mark;
  });
  node.append(...marks);

  return {
    node,
    update(remainingSeconds: number): void {
      const left = lifetimeSeconds > 0 ? remainingSeconds / lifetimeSeconds : 0;
      const spent = Math.floor((1 - Math.min(1, Math.max(0, left))) * MARKS);
      marks.forEach((mark, index) => {
        mark.classList.toggle('spent', index < spent);
        mark.classList.toggle('now', index === spent);
      });
    },
  };
}
