type Place = { readonly left: number; readonly top: number; readonly width: number };
type Mode = "move" | "resize";
type Viewport = { readonly width: number; readonly height: number };

const aspect = 16 / 9;
const defaultWidth = 408;
const minWidth = 288;
const defaultInset = 24;
const step = 16;
const arrows = new Map<string, readonly [number, number]>([
  ["ArrowLeft", [-1, 0]],
  ["ArrowRight", [1, 0]],
  ["ArrowUp", [0, -1]],
  ["ArrowDown", [0, 1]],
]);

function fit(place: Place, bounds: Viewport) {
  const width = Math.min(Math.max(minWidth, place.width), Math.floor(Math.min(bounds.width, bounds.height * aspect)));
  return {
    left: Math.min(Math.max(place.left, 0), bounds.width - width),
    top: Math.min(Math.max(place.top, 0), bounds.height - width / aspect),
    width,
  };
}

function bottomRight(bounds: Viewport) {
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
  // A pointer can pull on either axis. Project movement onto the aspect-ratio diagonal.
  const delta = byPointer ? (dx + dy / aspect) / (1 + 1 / aspect ** 2) : dx + dy;
  return { ...from, width: Math.round(from.width + delta) };
}

interface Gesture {
  readonly mode: Mode;
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly place: Place;
}

export class FloatingPlacement {
  private custom: Place | undefined;
  private gesture: Gesture | undefined;
  private view: Window | undefined;

  constructor(private readonly changed: () => void) {}

  private get bounds() {
    return { width: this.view?.innerWidth ?? 0, height: this.view?.innerHeight ?? 0 };
  }

  private get place() {
    return this.custom ?? bottomRight(this.bounds);
  }

  get style() {
    const { left, top, width } = this.place;
    return `left:${left}px;top:${top}px;width:${width}px`;
  }

  attach(view: Window | undefined) {
    if (this.view === view) return;
    this.detach();
    this.view = view;
    view?.addEventListener("resize", this.resize);
  }

  detach() {
    this.view?.removeEventListener("resize", this.resize);
    this.view = undefined;
    this.custom = this.gesture = undefined;
  }

  private resize = () => {
    this.gesture = undefined;
    if (this.custom) this.custom = fit(this.custom, this.bounds);
    this.changed();
  };

  start(mode: Mode, event: PointerEvent) {
    if (event.button !== 0 || this.gesture || !(event.currentTarget instanceof HTMLElement)) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    this.gesture = { mode, id: event.pointerId, x: event.clientX, y: event.clientY, place: this.place };
  }

  move = (event: PointerEvent) => {
    const start = this.gesture;
    if (start?.id !== event.pointerId) return;
    this.custom = fit(
      nextPlace(start.mode, start.place, event.clientX - start.x, event.clientY - start.y, true),
      this.bounds,
    );
    this.changed();
  };

  stop = (event: PointerEvent) => {
    if (this.gesture?.id === event.pointerId) this.gesture = undefined;
  };

  key(mode: Mode, event: KeyboardEvent) {
    const direction = arrows.get(event.key);
    if (!direction) return;
    event.preventDefault();
    const [x, y] = direction;
    this.custom = fit(nextPlace(mode, this.place, x * step, y * step, false), this.bounds);
    this.changed();
  }
}
