import { type PointerEvent, type ReactNode, useRef } from "react";
import { changePath, dragPoint, nudge } from "./area";
import type { Area, Point } from "./data";
import "./photo.css";

type PhotoProps = {
  image: string;
  alt: string;
  area: Area | null;
  marks?: number[] | undefined;
  children?: ReactNode;
};

/** Never crop or rotate the already-oriented photograph. All overlays share its rendered bounds. */
export function Photo({ image, alt, area, marks, children }: PhotoProps) {
  return (
    <div className="plate-photo">
      <img src={image} alt={alt} draggable={false} />
      {marks && marks.length > 0 && (
        <svg viewBox="0 0 160 100" preserveAspectRatio="none" role="img" aria-label="Changed areas">
          <path d={changePath(marks)} />
        </svg>
      )}
      {area && (
        <svg viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
          <polygon points={area.join(" ")} vectorEffect="non-scaling-stroke" />
        </svg>
      )}
      {children}
    </div>
  );
}

type Gesture = { id: number; x: number; y: number; point: Point };

export function Corners({ area, change, disabled }: { area: Area; change: (area: Area) => void; disabled: boolean }) {
  const gesture = useRef<Gesture | null>(null);
  function stop(event: PointerEvent) {
    if (gesture.current?.id === event.pointerId) gesture.current = null;
  }

  function corner(point: Point, index: number) {
    const [x, y] = point.map((value) => `${+(value * 100).toFixed(1)}%`);
    const move = (next: Point) => change(area.map((current, i) => (i === index ? next : current)));
    return (
      <button
        type="button"
        key={`corner-${index + 1}`}
        aria-label={`Corner ${index + 1}`}
        aria-description={`${x} from left, ${y} from top. Move with the arrow keys.`}
        disabled={disabled}
        style={{ left: x, top: y }}
        onPointerDown={(event) => {
          if (event.button !== 0 || gesture.current) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          gesture.current = { id: event.pointerId, x: event.clientX, y: event.clientY, point };
        }}
        onPointerMove={(event) => {
          const start = gesture.current;
          if (start?.id !== event.pointerId) return;
          const bounds = event.currentTarget.parentElement?.getBoundingClientRect();
          if (!bounds?.width || !bounds.height) return;
          move(dragPoint(start.point, event.clientX - start.x, event.clientY - start.y, bounds));
        }}
        onPointerCancel={stop}
        onPointerUp={stop}
        onLostPointerCapture={stop}
        onKeyDown={(event) => {
          const next = nudge(point, event.key);
          if (!next) return;
          event.preventDefault();
          move(next);
        }}
      >
        {index + 1}
      </button>
    );
  }
  return area.map(corner);
}
