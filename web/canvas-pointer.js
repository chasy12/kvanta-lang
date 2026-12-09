/**
 * Pointer input on the canvas for the running program: the `mouse` click
 * handler, `mouseDown`, `mouseUp`, `mouseMove`, `mouseDrag`, and the position
 * that `mouseX()` and `mouseY()` read.
 */

/** Largest gap, in canvas units, between two `mouseDrag` calls along a stroke. */
export const DRAG_STEP = 5;

/**
 * Convert a pointer event to whole canvas units (0–1000, origin top left).
 *
 * @param {{clientX: number, clientY: number}} e
 * @param {{left: number, top: number, width: number, height: number}} rect
 * @returns {[number, number]}
 */
export function canvasPoint(e, rect) {
  const clamp = (v) => Math.min(1000, Math.max(0, Math.round(v)));
  return [
    clamp((e.clientX - rect.left) / rect.width * 1000),
    clamp((e.clientY - rect.top) / rect.height * 1000),
  ];
}

/**
 * Points from just after `from` up to and including `to`, no more than
 * `step` apart, so a brush drawn at each one leaves an unbroken stroke.
 *
 * @param {[number, number]} from
 * @param {[number, number]} to
 * @param {number} [step]
 * @returns {Array<[number, number]>}
 */
export function dragPath(from, to, step = DRAG_STEP) {
  const [x0, y0] = from;
  const [x1, y1] = to;
  const count = Math.ceil(Math.hypot(x1 - x0, y1 - y0) / step);
  const points = [];
  for (let i = 1; i <= count; i++) {
    const point = [Math.round(x0 + (x1 - x0) * i / count), Math.round(y0 + (y1 - y0) * i / count)];
    const last = points.at(-1);
    if (!last || last[0] !== point[0] || last[1] !== point[1]) points.push(point);
  }
  return points;
}

/**
 * Listen for pointer input on `canvas` and forward it to the runtime that
 * `getRuntime()` returns at the time of each event.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {() => any} getRuntime - The running program's runtime, or a falsy value.
 * @returns {() => void} Removes the listeners.
 */
export function attachCanvasPointer(canvas, getRuntime) {
  // Last point sent to mouseDrag; null when no stroke is in progress.
  let strokeEnd = null;
  // Whether a press began on the canvas and has not been released yet.
  let pressed = false;
  const controller = new AbortController();
  const options = { signal: controller.signal };

  const send = (runtime, handler, [x, y]) => {
    try {
      runtime.execute_mouse_event(handler, x, y);
    } catch (err) {
      console.warn('Mouse runtime error:', err);
    }
  };

  canvas.addEventListener('pointerdown', (e) => {
    const runtime = getRuntime();
    if (!runtime || e.button !== 0) return;
    const point = canvasPoint(e, canvas.getBoundingClientRect());
    runtime.set_mouse_position(...point);
    strokeEnd = point;
    pressed = true;
    send(runtime, 'mouseDown', point);
  }, options);

  canvas.addEventListener('pointermove', (e) => {
    const runtime = getRuntime();
    if (!runtime) return;
    const rect = canvas.getBoundingClientRect();
    const point = canvasPoint(e, rect);
    runtime.set_mouse_position(...point);
    send(runtime, 'mouseMove', point);
    if (!(e.buttons & 1)) {
      strokeEnd = null;
      return;
    }
    // The browser merges fast moves into one event; its coalesced samples
    // keep the stroke on the path the pointer really took.
    const samples = e.getCoalescedEvents?.() ?? [];
    for (const sample of samples.length ? samples : [e]) {
      const target = canvasPoint(sample, rect);
      const points = strokeEnd ? dragPath(strokeEnd, target) : [target];
      for (const p of points) send(runtime, 'mouseDrag', p);
      if (points.length) strokeEnd = points.at(-1);
    }
  }, options);

  // Heard on the window so a press that ends off the canvas still gets its
  // mouseUp, at the nearest point on the canvas edge.
  window.addEventListener('pointerup', (e) => {
    if (!pressed || e.button !== 0) return;
    pressed = false;
    strokeEnd = null;
    const runtime = getRuntime();
    if (!runtime) return;
    const point = canvasPoint(e, canvas.getBoundingClientRect());
    runtime.set_mouse_position(...point);
    send(runtime, 'mouseUp', point);
  }, options);

  // A stroke that leaves the canvas starts afresh when it comes back.
  canvas.addEventListener('pointerleave', () => { strokeEnd = null; }, options);
  canvas.addEventListener('pointercancel', () => { strokeEnd = null; }, options);

  canvas.addEventListener('click', (e) => {
    const runtime = getRuntime();
    if (!runtime) return;
    send(runtime, 'mouse', canvasPoint(e, canvas.getBoundingClientRect()));
  }, options);

  return () => controller.abort();
}
