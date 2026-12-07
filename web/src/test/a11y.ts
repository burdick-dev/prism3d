// Accessible names and descriptions, read the way assistive technology reads them.

/** The text an element's `aria-describedby` points at. */
export function description(element: Element): string {
  const ids = element.getAttribute("aria-describedby")?.split(/\s+/) ?? [];
  return ids
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ")
    .trim();
}
