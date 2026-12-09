import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { attachCanvasPointer, canvasPoint, dragPath, DRAG_STEP } from '../../web/canvas-pointer.js';

describe('canvasPoint', () => {
  const rect = { left: 10, top: 20, width: 500, height: 500 };

  it('scales client coordinates to 0–1000 canvas units', () => {
    expect(canvasPoint({ clientX: 10, clientY: 20 }, rect)).toEqual([0, 0]);
    expect(canvasPoint({ clientX: 260, clientY: 270 }, rect)).toEqual([500, 500]);
    expect(canvasPoint({ clientX: 510, clientY: 520 }, rect)).toEqual([1000, 1000]);
  });

  it('keeps points on the canvas', () => {
    expect(canvasPoint({ clientX: -50, clientY: 900 }, rect)).toEqual([0, 1000]);
  });
});

describe('dragPath', () => {
  it('fills a long move with points no more than DRAG_STEP apart', () => {
    const points = dragPath([0, 0], [100, 0]);
    expect(points.at(-1)).toEqual([100, 0]);
    expect(points).toHaveLength(100 / DRAG_STEP);
    let previous = [0, 0];
    for (const point of points) {
      expect(Math.hypot(point[0] - previous[0], point[1] - previous[1])).toBeLessThanOrEqual(DRAG_STEP);
      previous = point;
    }
  });

  it('follows diagonals', () => {
    const points = dragPath([0, 0], [30, 40]);
    expect(points).toEqual([[3, 4], [6, 8], [9, 12], [12, 16], [15, 20], [18, 24], [21, 28], [24, 32], [27, 36], [30, 40]]);
  });

  it('sends a short move as one point and no move as none', () => {
    expect(dragPath([10, 10], [12, 11])).toEqual([[12, 11]]);
    expect(dragPath([10, 10], [10, 10])).toEqual([]);
  });
});

describe('attachCanvasPointer', () => {
  let canvas;
  let runtime;
  let calls;
  let detach;

  const fire = (type, x, y, init = {}) => canvas.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, bubbles: true, ...init }));

  beforeEach(() => {
    canvas = document.body.appendChild(document.createElement('canvas'));
    canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 1000, height: 1000 });
    calls = [];
    runtime = {
      execute_mouse_event: vi.fn((name, x, y) => calls.push([name, x, y])),
      set_mouse_position: vi.fn(),
    };
    detach = attachCanvasPointer(canvas, () => runtime);
  });

  afterEach(() => { detach(); canvas.remove(); });

  it('runs mouseDown, mouseDrag along the path, and mouseUp', () => {
    fire('pointerdown', 100, 100, { button: 0, buttons: 1 });
    fire('pointermove', 120, 100, { buttons: 1 });
    fire('pointerup', 120, 100, { button: 0 });

    expect(calls).toEqual([
      ['mouseDown', 100, 100],
      ['mouseMove', 120, 100],
      ['mouseDrag', 105, 100],
      ['mouseDrag', 110, 100],
      ['mouseDrag', 115, 100],
      ['mouseDrag', 120, 100],
      ['mouseUp', 120, 100],
    ]);
  });

  it('runs mouseUp when the button is released off the canvas', () => {
    fire('pointerdown', 900, 900, { button: 0, buttons: 1 });
    window.dispatchEvent(new MouseEvent('pointerup', { clientX: 1200, clientY: 500, button: 0 }));
    expect(calls.at(-1)).toEqual(['mouseUp', 1000, 500]);
    window.dispatchEvent(new MouseEvent('pointerup', { clientX: 1200, clientY: 500, button: 0 }));
    expect(calls.filter(([name]) => name === 'mouseUp')).toHaveLength(1);
  });

  it('runs only mouseMove when no button is held', () => {
    fire('pointermove', 300, 400, { buttons: 0 });
    expect(calls).toEqual([['mouseMove', 300, 400]]);
    expect(runtime.set_mouse_position).toHaveBeenLastCalledWith(300, 400);
  });

  it('starts a new stroke after the pointer leaves the canvas', () => {
    fire('pointerdown', 100, 100, { button: 0, buttons: 1 });
    canvas.dispatchEvent(new MouseEvent('pointerleave'));
    fire('pointermove', 500, 500, { buttons: 1 });
    expect(calls.filter(([name]) => name === 'mouseDrag')).toEqual([['mouseDrag', 500, 500]]);
  });

  it('sends clicks to the mouse handler', () => {
    fire('click', 250, 750);
    expect(calls).toEqual([['mouse', 250, 750]]);
  });

  it('does nothing without a running program', () => {
    runtime = undefined;
    fire('pointermove', 1, 1, { buttons: 1 });
    fire('click', 1, 1);
    expect(calls).toEqual([]);
  });
});
