const worlds = ["filament-places", "filament-place-detail", "filament-spool-detail"];

/** Each publication ships its own stylesheet. Keep hooks local to drying markup, not generic descendants. */
export function dryingClass(hook: string, base = hook) {
  return [base, ...worlds.map((owner) => `${owner}-drying-${hook}`)].join(" ");
}

/** Reuse each route's styled control vocabulary without styling another owner's descendants. */
export function dryingControl(
  role: "pill" | "text-link" | "form" | "field" | "input" | "actions" | "note",
  base: string = role,
) {
  const shared = role === "pill" ? " filament-inventory-pill" : "";
  return `${base}${shared} ${worlds.map((owner) => `${owner}-${role}`).join(" ")}`;
}

export const formClass = dryingControl("form", "spool-form");
export const actionsClass = dryingControl("actions", "spool-actions");
export const inputClass = dryingControl("input");
export const fieldClass = dryingControl("field");
export const primaryClass = dryingControl("pill", "pill primary");
export const secondaryClass = dryingControl("pill", "pill secondary");
export const dangerClass = dryingControl("pill", "pill secondary danger");
export const linkClass = dryingControl("text-link", "text-link link");
export const noteClass = dryingControl("note", "spool-note");
