import { fixture, listing } from "../../../intake/__tests__/fixtures";
import { element } from "../import-project";

export function open(overrides?: Parameters<typeof fixture>[0], path?: string) {
  const api = fixture(overrides, path);
  api.mount("projects-import-project", element, { context: { results: [listing] }, arrived: true });
  return api;
}
