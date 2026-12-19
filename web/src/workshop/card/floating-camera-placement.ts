import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";

type Place = { left: number; top: number; width: number };
type Mode = "move" | "resize";

const aspect = 16 / 9;
const defaultWidth = 408;
const minWidth = 288;
const defaultInset = 24;
const step = 16;
const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};
const viewport = () => ({ width: window.innerWidth, height: window.innerHeight });

function fit(place: Place, bounds: ReturnType<typeof viewport>) {
  const maxWidth = Math.floor(Math.min(bounds.width, bounds.height * aspect));
  const width = Math.min(Math.max(minWidth, place.width), maxWidth);
  return {
    left: Math.min(Math.max(place.left, 0), bounds.width - width),
    top: Math.min(Math.max(place.top, 0), bounds.height - width / aspect),
    width,
  };
}

function bottomRight(bounds: ReturnType<typeof viewport>) {
  return fit(
    {
      width: defaultWidth,
      left: bounds.width - defaultWidth - defaultInset,
      top: bounds.height - defaultWidth / aspect - defaultInset,
    },
    bounds,
  );
}

function nextPlace(mode: Mode, from: Place, dx: number, dy: number, byPointer: boolean) {
  if (mode === "move") return { ...from, left: from.left + dx, top: from.top + dy };
  // A pointer can pull on either axis. Project its movement onto the aspect-ratio diagonal.
  const delta = byPointer ? (dx + dy / aspect) / (1 + 1 / aspect ** 2) : dx + dy;
  return { ...from, width: Math.round(from.width + delta) };
}

/** Temporary geometry for a single viewer, shared by its pointer and keyboard handles. */
export function useFloatingPlacement() {
  const [bounds, setBounds] = useState(viewport);
  const [custom, setCustom] = useState<Place | null>(null);
  const gesture = useRef<{ id: number; x: number; y: number; place: Place } | null>(null);
  const place = custom ?? bottomRight(bounds);

  useEffect(() => {
    function update() {
      const next = viewport();
      gesture.current = null;
      setBounds(next);
      setCustom((before) => (before ? fit(before, next) : null));
    }
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);

  function handle(mode: Mode) {
    function stop(event: PointerEvent) {
      if (gesture.current?.id === event.pointerId) gesture.current = null;
    }
    return {
      onPointerDown(event: PointerEvent<HTMLButtonElement>) {
        if (event.button !== 0 || gesture.current) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        gesture.current = { id: event.pointerId, x: event.clientX, y: event.clientY, place };
      },
      onPointerMove(event: PointerEvent) {
        const start = gesture.current;
        if (start?.id !== event.pointerId) return;
        setCustom(fit(nextPlace(mode, start.place, event.clientX - start.x, event.clientY - start.y, true), bounds));
      },
      onPointerUp: stop,
      onPointerCancel: stop,
      onLostPointerCapture: stop,
      onKeyDown(event: KeyboardEvent) {
        const direction = arrows[event.key];
        if (!direction) return;
        event.preventDefault();
        const [x, y] = direction;
        setCustom(fit(nextPlace(mode, place, x * step, y * step, false), bounds));
      },
    };
  }

  return { place, move: handle("move"), resize: handle("resize") };
}
