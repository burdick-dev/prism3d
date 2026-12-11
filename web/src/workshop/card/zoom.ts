import { type PointerEvent, useCallback, useRef, useState } from "react";

const LEAST = 1;
const MOST = 4;
const STEP = 0.25;

type View = { scale: number; x: number; y: number };

const whole: View = { scale: 1, x: 0, y: 0 };

function scaled(view: View, scale: number): View {
  // Kept exact, so a slow pinch of many small moves still adds up; only the percentage is rounded.
  const next = Math.min(MOST, Math.max(LEAST, scale));
  // Back at its full size, the picture is centered again.
  return next === LEAST ? whole : { ...view, scale: next };
}

/**
 * Zoom and pan for a camera feed: buttons and the wheel step the zoom, two fingers pinch it, and a
 * zoomed picture can be dragged.
 */
export function useZoom() {
  const [view, setView] = useState<View>(whole);
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<number | null>(null);

  /** Steps the zoom; the feed listens for the wheel itself, so the page doesn't scroll too. */
  const wheel = useCallback(
    (event: { deltaY: number }) =>
      setView((current) => scaled(current, current.scale + (event.deltaY < 0 ? STEP : -STEP))),
    [],
  );

  function spread() {
    const [a, b] = [...pointers.current.values()];
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : null;
  }

  function onPointerMove(event: PointerEvent) {
    const last = pointers.current.get(event.pointerId);
    if (!last) return;
    pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
    const now = spread();
    if (now !== null && pinch.current) {
      const ratio = now / pinch.current;
      pinch.current = now;
      setView((current) => scaled(current, current.scale * ratio));
    } else if (pointers.current.size === 1) {
      const dx = event.clientX - last.x;
      const dy = event.clientY - last.y;
      setView((current) => (current.scale === LEAST ? current : { ...current, x: current.x + dx, y: current.y + dy }));
    }
  }

  function onPointerUp(event: PointerEvent) {
    pointers.current.delete(event.pointerId);
    pinch.current = spread();
  }

  return {
    scale: view.scale,
    transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})`,
    zoomIn: () => setView((current) => scaled(current, current.scale + STEP)),
    zoomOut: () => setView((current) => scaled(current, current.scale - STEP)),
    canZoomIn: view.scale < MOST,
    canZoomOut: view.scale > LEAST,
    wheel,
    handlers: {
      onPointerDown: (event: PointerEvent) => {
        (event.target as Element).setPointerCapture?.(event.pointerId);
        pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
        pinch.current = spread();
      },
      onPointerMove,
      onPointerUp,
      onPointerCancel: onPointerUp,
    },
  };
}
