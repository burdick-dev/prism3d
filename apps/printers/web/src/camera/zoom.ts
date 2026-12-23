const least = 1;
const most = 4;
const step = 0.25;
const whole = { scale: least, x: 0, y: 0 };

export class CameraZoom {
  private view = whole;
  private readonly pointers = new Map<number, { x: number; y: number }>();
  private pinch: number | null = null;

  constructor(private readonly changed: () => void) {}

  get percent() {
    return Math.round(this.view.scale * 100);
  }

  get transform() {
    return `translate(${this.view.x}px, ${this.view.y}px) scale(${this.view.scale})`;
  }

  get canZoomIn() {
    return this.view.scale < most;
  }

  get canZoomOut() {
    return this.view.scale > least;
  }

  reset() {
    this.view = whole;
    this.pointers.clear();
    this.pinch = null;
  }

  private scale(value: number) {
    // Keep slow pinches precise; only the displayed percentage is rounded.
    const scale = Math.min(most, Math.max(least, value));
    this.view = scale === least ? whole : { ...this.view, scale };
    this.changed();
  }

  zoomIn = () => this.scale(this.view.scale + step);
  zoomOut = () => this.scale(this.view.scale - step);

  wheel = (event: WheelEvent) => {
    event.preventDefault();
    this.scale(this.view.scale + (event.deltaY < 0 ? step : -step));
  };

  private spread() {
    const [a, b] = this.pointers.values();
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : null;
  }

  start = (event: PointerEvent) => {
    if (!(event.target instanceof HTMLImageElement || event.target instanceof HTMLVideoElement)) return;
    event.target.setPointerCapture(event.pointerId);
    this.pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    this.pinch = this.spread();
  };

  move = (event: PointerEvent) => {
    const before = this.pointers.get(event.pointerId);
    if (!before) return;
    this.pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    const now = this.spread();
    if (now !== null && this.pinch) {
      const ratio = now / this.pinch;
      this.pinch = now;
      this.scale(this.view.scale * ratio);
    } else if (this.pointers.size === 1 && this.view.scale > least) {
      this.view = {
        ...this.view,
        x: this.view.x + event.clientX - before.x,
        y: this.view.y + event.clientY - before.y,
      };
      this.changed();
    }
  };

  stop = (event: PointerEvent) => {
    this.pointers.delete(event.pointerId);
    this.pinch = this.spread();
  };
}
