import { resetFakeApi } from "../../../../../../../shared/web/__tests__/fake-api";
import { type fakeApi, mount } from "../../../__tests__/fixture";
import { places, preview } from "../../../import/__tests__/sample";
import { element } from "../import";

export const previewRequest = "POST /api/filament/import/preview";
export const importRequest = "POST /api/filament/import";
export const placesRequest = "GET /api/filament/places";

let mounted: Awaited<ReturnType<typeof mount>> | undefined;

export function resetImport() {
  mounted?.element.remove();
  mounted?.runtime.setSession(null);
  mounted = undefined;
  resetFakeApi();
  sessionStorage.clear();
}

export async function mountImport(
  routes: Parameters<typeof fakeApi>[0] = {},
  options: Parameters<typeof mount>[2] = {},
) {
  window.history.replaceState(null, "", "/filament/import");
  mounted = await mount(
    "filament-import",
    {
      [previewRequest]: { body: preview },
      [importRequest]: {
        status: 201,
        body: { spools: 12, codes: ["F4JTZ"], places_created: 2, reusable_spools_created: 1, skipped: 2 },
      },
      [placesRequest]: { body: places },
      ...routes,
    },
    {
      narrow: false,
      ...options,
      beforeMount(api) {
        api.stream(`${options.ingress ?? ""}/api/filament/events`);
        options.beforeMount?.(api);
      },
    },
  );
  const { api, element: shown, runtime } = mounted;
  if (!(shown instanceof element)) throw new Error("The host did not mount the import wizard");
  await shown.updateComplete;
  return {
    shown,
    runtime,
    stream: () => api.stream(`${options.ingress ?? ""}/api/filament/events`),
    route: api.route,
    sent: (key: typeof previewRequest | typeof importRequest) => api.sent("POST", key.slice(5)).at(-1)?.body,
  };
}
