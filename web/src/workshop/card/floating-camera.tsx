import "./floating-camera.css";
import { type PointerEvent, useEffect, useRef, useState } from "react";
import type { PrinterError } from "../data/errors";
import type { Camera } from "../data/printers";
import { CameraView } from "./camera";
import type { FeedLight } from "./feed-controls";
import { PlaceMessage } from "./place-message";

type Place = { left: number; top: number; width: number };

const KEPT = "prism3d.floating-camera";

/** Where the viewer was last left, if this browser kept it. */
function keptPlace(): Place | null {
  try {
    const kept = JSON.parse(localStorage.getItem(KEPT) ?? "null") as Place | null;
    return kept && [kept.left, kept.top, kept.width].every(Number.isFinite) ? kept : null;
  } catch {
    return null;
  }
}

function keep(place: Place) {
  try {
    localStorage.setItem(KEPT, JSON.stringify(place));
  } catch {
    // A browser that keeps nothing opens the viewer in its corner next time.
  }
}

/** Keeps the title bar on screen, so the viewer can always be dragged back. */
function onScreen(place: Place): Place {
  const left = Math.min(Math.max(place.left, 0), Math.max(window.innerWidth - 120, 0));
  const top = Math.min(Math.max(place.top, 0), Math.max(window.innerHeight - 48, 0));
  return { ...place, left, top };
}

/**
 * The floating viewer (Figma frame 27): the full-size view of one printer's camera, on the
 * printers page. Its title bar drags it and its corner resizes it; Back to the card returns the
 * feed to the card.
 */
export function FloatingCamera({
  printerId,
  name,
  camera,
  light,
  message = null,
  onDock,
}: {
  printerId: string;
  name: string;
  camera: Camera;
  light: FeedLight;
  /** A message about the camera, shown under the view as in the card. */
  message?: PrinterError | null;
  onDock: () => void;
}) {
  const viewer = useRef<HTMLElement>(null);
  const [place, setPlace] = useState<Place | null>(() => {
    const kept = keptPlace();
    return kept ? onScreen(kept) : null;
  });
  const drag = useRef<{ x: number; y: number; from: Place } | null>(null);

  // Where it is once it shows, and its width whenever a person resizes it.
  useEffect(() => {
    const node = viewer.current;
    if (!node || typeof ResizeObserver === "undefined") return;
    const watcher = new ResizeObserver(() => {
      const box = node.getBoundingClientRect();
      if (box.width === 0) return;
      setPlace((was) =>
        was && Math.abs(was.width - box.width) < 1 ? was : onScreen({ left: box.left, top: box.top, width: box.width }),
      );
    });
    watcher.observe(node);
    return () => watcher.disconnect();
  }, []);

  // A smaller window could leave the title bar out of reach.
  useEffect(() => {
    const fit = () => setPlace((was) => (was ? onScreen(was) : was));
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, []);

  useEffect(() => {
    if (place) keep(place);
  }, [place]);

  function start(event: PointerEvent<HTMLElement>) {
    if ((event.target as Element).closest("button")) return;
    const node = viewer.current;
    if (!node) return;
    const box = node.getBoundingClientRect();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.current = { x: event.clientX, y: event.clientY, from: { left: box.left, top: box.top, width: box.width } };
  }

  function move(event: PointerEvent<HTMLElement>) {
    const from = drag.current;
    if (!from) return;
    setPlace(
      onScreen({
        left: from.from.left + event.clientX - from.x,
        top: from.from.top + event.clientY - from.y,
        width: from.from.width,
      }),
    );
  }

  const style = place ? { left: place.left, top: place.top, right: "auto", bottom: "auto", width: place.width } : {};
  return (
    <section ref={viewer} className="floating-camera" aria-label={`${name} camera`} style={style}>
      <header
        onPointerDown={start}
        onPointerMove={move}
        onPointerUp={() => (drag.current = null)}
        onPointerCancel={() => (drag.current = null)}
      >
        <span className="grip" aria-hidden="true" />
        <h2>{name}</h2>
        <button type="button" className="icon-button" aria-label="Back to the card" onClick={onDock}>
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <rect x="2" y="3" width="12" height="10" rx="1.5" />
            <path d="M12 5 7.5 9.5M7.5 6.5v3h3" />
          </svg>
        </button>
      </header>
      <CameraView printerId={printerId} camera={camera} light={light} />
      {message ? <PlaceMessage error={message} /> : null}
    </section>
  );
}
