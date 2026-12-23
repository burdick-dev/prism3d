import { html, nothing } from "lit";
import type { Calibration, Reference, Result } from "./model";
import { photo } from "./photo";

const guidance = {
  change: "Inspect the highlighted area for a part or debris. Remove anything left and check again.",
  match:
    "The plate looks similar to an empty reference. Small or low-contrast objects may be missed. Always inspect it in person before starting.",
  lighting: "The lighting is too different. Restore the reference lighting or add an empty reference in this light.",
  alignment:
    "Large changes may mean an obstruction or a shifted camera. Inspect the plate and check the camera position before trying again.",
  proportions: "The image proportions changed. Check the camera settings and recalibrate with a new photo.",
};

const views = ["Current", "Reference", "Changes"] as const;
export type PhotoView = (typeof views)[number];

function comparable({ verdict }: Result) {
  return verdict === "match" || verdict === "change";
}

export function outcome(result: Result, closest: Reference | undefined) {
  const { verdict, ratio } = result;
  const title = verdict === "match" ? "No obvious change" : "Possible obstruction";
  return html`<section class="printers-plate-check-result" aria-label="Comparison result" data-verdict=${verdict}>
    <h2 class=${`printers-plate-check-heading printers-plate-check-verdict-${verdict}`}>${comparable(result) ? title : "Unable to compare"}</h2>
    <p class="printers-plate-check-copy">${guidance[verdict]}</p>
    ${
      comparable(result)
        ? html`<dl class="printers-plate-check-metrics">
        ${
          ratio === null
            ? nothing
            : html`<div class="printers-plate-check-metric">
              <dt>Visible area changed</dt>
              <dd class="printers-plate-check-metric-value">${(ratio * 100).toFixed(1)}%</dd>
            </div>`
        }
        ${
          closest
            ? html`<div class="printers-plate-check-metric printers-plate-check-metric-reference"><dt>Closest reference</dt><dd class="printers-plate-check-metric-value">${closest.name}</dd></div>`
            : nothing
        }
      </dl>`
        : nothing
    }
  </section>`;
}

interface Comparison {
  readonly area: Calibration["area"];
  readonly closest: Reference | undefined;
  readonly result: Result | undefined;
  readonly view: PhotoView;
  readonly busy: boolean;
  select(view: PhotoView): void;
  check(): void;
}

export function comparisonCamera(props: Comparison) {
  const { result, busy, check } = props;
  return html`<section class="printers-plate-check-card printers-plate-check-camera">
    ${
      result
        ? photoViews(props, result)
        : html`<h2 class="printers-plate-check-heading">Plate camera</h2>
        <div class="printers-plate-check-placeholder">
          ${busy ? "Checking plate…" : "Check now to compare a fresh photo with your empty references."}
        </div>`
    }
    <div>
      <button type="button" class="printers-plate-check-button printers-plate-check-camera-action" ?disabled=${busy} @click=${check}>
        ${result ? "Check again" : "Check now"}
      </button>
    </div>
  </section>`;
}

function photoViews({ view, area, closest, select }: Comparison, result: Result) {
  const reference = view === "Reference" ? closest : undefined;
  const available = { Current: true, Reference: !!closest, Changes: comparable(result) };
  return html`
    <header class="printers-plate-check-camera-header">
      <h2 class="printers-plate-check-heading">Plate camera</h2>
      <fieldset aria-label="Photo view" class="printers-plate-check-buttons printers-plate-check-view-buttons">
        ${views.map(
          (choice) => html`<button type="button" aria-pressed=${choice === view}
            class="printers-plate-check-button printers-plate-check-view"
            data-tone=${choice === view ? "primary" : "secondary"}
            ?disabled=${!available[choice]} @click=${() => select(choice)}>${choice}</button>`,
        )}
      </fieldset>
    </header>
    ${photo({
      area,
      image: reference?.image ?? result.image,
      alt: reference ? `Empty reference: ${reference.name}` : "Current plate photo",
      ...(view === "Changes" ? { marks: result.marks } : {}),
    })}
    <p class="printers-plate-check-hint printers-plate-check-detail">${view === "Changes" ? "Orange marks changed areas." : (reference?.name ?? "Current plate photo")}</p>`;
}
