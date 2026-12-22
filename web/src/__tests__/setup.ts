// Gives `bun test` a browser DOM, and resets it and the fake API after every test.
import { afterEach, beforeEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

GlobalRegistrator.register({
  url: "http://localhost/",
  // Opening a listing in a new tab must not fetch the external site in component tests.
  settings: {
    navigation: { disableChildPageNavigation: true },
    enableCSSFileLoading: true,
    fetch: {
      interceptor: {
        async beforeAsyncRequest({ request, window }) {
          if (new URL(request.url).pathname === "/lit-test.css") {
            return new window.Response("", { headers: { "content-type": "text/css" } });
          }
          return undefined;
        },
      },
    },
  },
});

const { cleanup } = await import("@testing-library/react");
const { fakeApi, resetFakeApi } = await import("./fake-api");
const { notifyManager } = await import("@tanstack/react-query");
// TanStack Query batches its updates on a zero timeout. A test that runs the app's clock on fake
// timers would hold that batch, and every update after it, until it moved the clock; batching on
// a microtask leaves the app's timers the test's alone.
notifyManager.setScheduler(queueMicrotask);
const { queryClient } = await import("../filament/data/query");
const { workshopClient } = await import("../workshop/data/query");
const { initializeLitSlice, placePublished, setLitSession } = await import("../lit-slice/document");

// Bun's DOM has no import map. Resolve the test document's publications to the real entry modules.
const outlets = document.createElement("script");
outlets.id = "prism3d-placements";
outlets.type = "application/json";
outlets.textContent = JSON.stringify({
  installed: [
    { id: "filament", apiBase: "/api/filament/" },
    { id: "printers", apiBase: "/api/printers/" },
  ],
  elements: [
    { owner: "printers", tag: "printers-card", module: "@prism3d/printers/card", stylesheet: "/lit-test.css" },
    { owner: "filament", tag: "filament-spool", module: "@prism3d/filament/spool", stylesheet: "/lit-test.css" },
  ],
});
document.head.append(outlets);
initializeLitSlice({
  runtime: () => import("../../../shared/web/src/runtime"),
  element: (name) =>
    name === "@prism3d/printers/card"
      ? import("../../../apps/printers/web/src/elements/card/card")
      : import("../../../apps/filament/web/src/elements/spool/spool"),
});
await placePublished("printers", "printers-card");
await placePublished("filament", "filament-spool");

// Even a plain printer card can look up a holder. Unconfigured reads must stay off the network.
beforeEach(() => {
  fakeApi();
  setLitSession({ epoch: 0, access: { role: "admin", profile: "ada", version: 0 } });
});

afterEach(() => {
  cleanup();
  setLitSession(null);
  resetFakeApi();
  window.history.replaceState(null, "", "/");
  sessionStorage.clear();
  queryClient.clear();
  workshopClient.clear();
});
