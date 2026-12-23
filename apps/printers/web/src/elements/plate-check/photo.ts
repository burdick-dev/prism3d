import { html, nothing, svg, type TemplateResult } from "lit";
import { changePath, dragPoint, moveCorner, nudge } from "./area";
import type { Area, Point } from "./model";

interface Photo {
  readonly image: string;
  readonly alt: string;
  readonly area: Area | null;
  readonly marks?: readonly number[];
  readonly corners?: TemplateResult[];
}

/** The already-oriented image and both overlays share the same, uncropped bounds. */
export function photo({ image, alt, area, marks, corners }: Photo) {
  return html`<div class="printers-plate-check-photo">
    <img class="printers-plate-check-image" src=${image} alt=${alt} draggable="false">
    ${
      marks?.length
        ? html`<svg class="printers-plate-check-overlay" viewBox="0 0 160 100" preserveAspectRatio="none" role="img" aria-label="Changed areas">
            ${svg`<path class="printers-plate-check-mask" d=${changePath(marks)} />`}
          </svg>`
        : nothing
    }
    ${
      area
        ? html`<svg class="printers-plate-check-overlay" viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
            ${svg`<polygon class="printers-plate-check-outline" points=${area.join(" ")} vector-effect="non-scaling-stroke" />`}
          </svg>`
        : nothing
    }
    ${corners ?? nothing}
  </div>`;
}

interface Gesture {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly point: Point;
}

export class Corners {
  private gesture: Gesture | undefined;

  reset() {
    this.gesture = undefined;
  }

  render(uid: string, area: Area, change: (area: Area) => void, disabled: boolean) {
    return area.map((point, index) => {
      const [left, top] = point.map((value) => `${+(value * 100).toFixed(1)}%`);
      const move = (next: Point) => change(moveCorner(area, index, next));
      const description = `${uid}-corner-${index + 1}`;
      return html`<button type="button" class="printers-plate-check-corner" aria-label=${`Corner ${index + 1}`}
        aria-describedby=${description}
        ?disabled=${disabled} style=${`left: ${left}; top: ${top};`}
        @pointerdown=${(event: PointerEvent) => this.start(event, point)}
        @pointermove=${(event: PointerEvent) => this.drag(event, move)}
        @pointercancel=${this.stop} @pointerup=${this.stop} @lostpointercapture=${this.stop}
        @keydown=${(event: KeyboardEvent) => adjust(event, point, move)}
      >${index + 1}</button>
      <span id=${description} hidden>${left} from left, ${top} from top. Move with the arrow keys.</span>`;
    });
  }

  private start(event: PointerEvent, point: Point) {
    const button = event.currentTarget;
    if (event.button !== 0 || this.gesture || !(button instanceof HTMLButtonElement)) return;
    button.setPointerCapture(event.pointerId);
    this.gesture = { id: event.pointerId, x: event.clientX, y: event.clientY, point };
  }

  private drag(event: PointerEvent, move: (point: Point) => void) {
    const start = this.gesture;
    const button = event.currentTarget;
    if (start?.id !== event.pointerId || !(button instanceof HTMLButtonElement)) return;
    const bounds = button.parentElement?.getBoundingClientRect();
    if (!bounds?.width || !bounds.height) return;
    move(dragPoint(start.point, event.clientX - start.x, event.clientY - start.y, bounds));
  }

  private readonly stop = (event: PointerEvent) => {
    if (this.gesture?.id === event.pointerId) this.reset();
  };
}

function adjust(event: KeyboardEvent, point: Point, move: (point: Point) => void) {
  const next = nudge(point, event.key);
  if (!next) return;
  event.preventDefault();
  move(next);
}
