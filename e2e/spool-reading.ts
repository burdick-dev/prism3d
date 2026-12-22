import type { Locator } from "@playwright/test";

/** Require the public Filament element and its machine-readable weight, not an imitation in the host. */
export function remainingWeight(inRegion: Locator) {
  const label = { exact: true };
  return inRegion
    .page()
    .locator("filament-spool")
    .getByLabel("Remaining weight", label)
    .and(inRegion.getByLabel("Remaining weight", label))
    .and(inRegion.locator("data"));
}
