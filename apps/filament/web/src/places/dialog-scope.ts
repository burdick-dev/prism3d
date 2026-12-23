/** Shared templates select the owning publication's light-DOM style hooks. */
export function dialogScope(node: Element) {
  return node.closest("filament-place-detail") ? "filament-place-detail" : "filament-places";
}
