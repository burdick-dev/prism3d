export type { Change } from "../../import/flow";

export function fieldValue(event: Event) {
  const { target } = event;
  return target instanceof HTMLInputElement || target instanceof HTMLSelectElement ? target.value : "";
}

export function checked(event: Event) {
  return event.target instanceof HTMLInputElement && event.target.checked;
}

/** Apply the draft after Lit has inserted the options, including asynchronously loaded places. */
export function syncSelections(root: HTMLElement) {
  for (const field of root.querySelectorAll<HTMLSelectElement>("select[data-import-selection]")) {
    const selected = field.dataset["importSelection"];
    if (
      selected !== undefined &&
      field.value !== selected &&
      Array.from(field.options).some(({ value }) => value === selected)
    ) {
      field.value = selected;
    }
  }
}
