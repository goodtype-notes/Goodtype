import { dampedVelocity, type Point } from "./coordinates";

/** Shared frame timing, edge stop and velocity limits for paper and PDF viewports. */
export function createTouchInertia(
  viewport: () => HTMLElement | undefined,
  settings: () => { reducedMotion: boolean; touchGlide: number },
) {
  let touchInertiaFrame: number | undefined;
  const TOUCH_INERTIA_RETENTION = 0.86;

  function stopTouchInertia() {
    if (touchInertiaFrame) cancelAnimationFrame(touchInertiaFrame);
    touchInertiaFrame = undefined;
  }

  function startTouchInertia(initialVelocity: Point) {
    stopTouchInertia();
    if (settings().reducedMotion || !viewport()) return;
    let velocity = {
      x: Math.max(-1.5, Math.min(1.5, initialVelocity.x)) * settings().touchGlide,
      y: Math.max(-1.5, Math.min(1.5, initialVelocity.y)) * settings().touchGlide,
    };
    if (Math.hypot(velocity.x, velocity.y) < 0.04) return;
    let previous = performance.now();
    const glide = (now: number) => {
      const node = viewport();
      if (!node) { touchInertiaFrame = undefined; return; }
      // Real time, so a busy frame (a page loading nearby) keeps the glide's distance instead of
      // quietly stealing it; capped only so a frame after a long stall cannot leap a whole page.
      const elapsed = Math.min(now - previous, 100);
      previous = now;
      node.scrollLeft += velocity.x * elapsed;
      node.scrollTop += velocity.y * elapsed;
      // Stop at an edge, not whenever one frame happened not to move.
      const maxLeft = node.scrollWidth - node.clientWidth;
      const maxTop = node.scrollHeight - node.clientHeight;
      if ((velocity.x < 0 && node.scrollLeft <= 0) || (velocity.x > 0 && node.scrollLeft >= maxLeft - 1)) velocity.x = 0;
      if ((velocity.y < 0 && node.scrollTop <= 0) || (velocity.y > 0 && node.scrollTop >= maxTop - 1)) velocity.y = 0;
      velocity = dampedVelocity(velocity, elapsed, TOUCH_INERTIA_RETENTION);
      if (Math.hypot(velocity.x, velocity.y) < 0.025) {
        touchInertiaFrame = undefined;
        return;
      }
      touchInertiaFrame = requestAnimationFrame(glide);
    };
    touchInertiaFrame = requestAnimationFrame(glide);
  }

  return { start: startTouchInertia, stop: stopTouchInertia, get frame() { return touchInertiaFrame; } };
}
