// The map's ground after the game's helper failed to build it: asked for again by itself.

const FIRST = 10000;
const LONGEST = 120000;

/**
 * `ground` failed: after a while it may be asked for again, and `redraw` draws the map, which asks
 * (nothing else draws a map that nobody touches). Each failure in a row doubles the wait, up to
 * two minutes, so that a helper that cannot do it is not kept busy. `wanted` says whether the page
 * still shows this ground.
 */
export function retryGround(ground, wanted, redraw, later = setTimeout) {
  const failures = ground.failures || 0;
  ground.failures = failures + 1;
  later(() => {
    if (!wanted()) return;
    ground.failed = false;
    redraw();
  }, Math.min(FIRST * 2 ** failures, LONGEST));
}
