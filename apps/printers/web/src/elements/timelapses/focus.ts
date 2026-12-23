type FocusAnchor = { readonly printer: string } | { readonly record: string; readonly action: string | undefined };

export function identifyFocus(target: Element | null): FocusAnchor | undefined {
  if (!(target instanceof HTMLElement)) return undefined;
  const printer = target.dataset["tlPrinter"];
  if (printer !== undefined) return { printer };
  const record = target.closest<HTMLElement>("[data-tl-record]")?.dataset["tlRecord"];
  if (record !== undefined) return { record, action: target.dataset["tlAction"] };
  return undefined;
}

export function focusTarget(root: HTMLElement, anchor: FocusAnchor) {
  if ("printer" in anchor) {
    return Array.from(root.querySelectorAll<HTMLSelectElement>("select[data-tl-printer]")).find(
      (select) => select.dataset["tlPrinter"] === anchor.printer && !select.disabled,
    );
  }
  const record = Array.from(root.querySelectorAll<HTMLElement>("[data-tl-record]")).find(
    (row) => row.dataset["tlRecord"] === anchor.record,
  );
  const control =
    record &&
    Array.from(record.querySelectorAll<HTMLButtonElement>("button[data-tl-action]")).find(
      (button) => button.dataset["tlAction"] === anchor.action && !button.disabled,
    );
  return control ?? record;
}
