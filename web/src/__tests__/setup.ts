// Gives `bun test` a browser DOM, and resets it and the fake API after every test.
import { afterEach, beforeEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import { setReleaseFixture } from "./release-fixture";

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
const { workshopClient } = await import("../settings/legacy-printers/query");
const { initializeLitSlice, placePublished, setLitSession } = await import("../lit-slice/document");
const { appHref } = await import("../app-path");

const publications: Readonly<Record<string, () => Promise<unknown>>> = {
  "@prism3d/printers/workshop": () => import("../../../apps/printers/web/src/elements/workshop/workshop"),
  "@prism3d/printers/fleet": () => import("../../../apps/printers/web/src/elements/fleet/fleet"),
  "@prism3d/printers/card": () => import("../../../apps/printers/web/src/elements/card/card"),
  "@prism3d/printers/editor": () => import("../../../apps/printers/web/src/elements/editor/editor"),
  "@prism3d/printers/controls": () => import("../../../apps/printers/web/src/elements/controls/controls"),
  "@prism3d/printers/job": () => import("../../../apps/printers/web/src/elements/job/job"),
  "@prism3d/printers/readings": () => import("../../../apps/printers/web/src/elements/readings/readings"),
  "@prism3d/printers/filament": () => import("../../../apps/printers/web/src/elements/filament/filament"),
  "@prism3d/printers/camera": () => import("../../../apps/printers/web/src/elements/camera/camera"),
  "@prism3d/printers/prusa": () => import("../../../apps/printers/web/src/elements/prusa/prusa"),
  "@prism3d/printers/history": () => import("../../../apps/printers/web/src/elements/history/history"),
  "@prism3d/printers/timelapses": () => import("../../../apps/printers/web/src/elements/timelapses/timelapses"),
  "@prism3d/printers/plate-check": () => import("../../../apps/printers/web/src/elements/plate-check/plate-check"),
  "@prism3d/filament/spool": () => import("../../../apps/filament/web/src/elements/spool/spool"),
  "@prism3d/production/page": () => import("../../../apps/production/web/src/elements/page/page"),
  "@prism3d/settings/page": () => import("../../../apps/settings/web/src/elements/page/page"),
  "@prism3d/printers/settings": () => import("../../../apps/printers/web/src/elements/settings/settings"),
  "@prism3d/printers/streaming-overlays": () =>
    import("../../../apps/printers/web/src/elements/streaming-overlays/streaming-overlays"),
  "@prism3d/printers/connected-account": () =>
    import("../../../apps/printers/web/src/elements/connected-account/connected-account"),
  "@prism3d/filament/settings": () => import("../../../apps/filament/web/src/elements/settings/settings"),
  "@prism3d/projects/settings": () => import("../../../apps/projects/web/src/elements/settings/settings"),
  "@prism3d/projects/connected-account": () =>
    import("../../../apps/projects/web/src/elements/connected-account/connected-account"),
};

// Bun's DOM has no import map. Resolve the test document's publications to the real entry modules.
setReleaseFixture();
initializeLitSlice({
  async runtime() {
    const runtime = await import("../../../shared/web/src/runtime");
    return {
      ...runtime,
      installRuntime: (document, options) =>
        runtime.installRuntime(document, {
          ...options,
          // Component scenarios reuse this DOM, unlike a real release which
          // installs one runtime per prefixed document. Translate the fixture's
          // current prefix at the fake transport boundary.
          fetch: (path, init) => (options.fetch ?? fetch)(appHref(path), init),
        }),
    };
  },
  element: (name) => {
    const load = publications[name];
    if (!load) throw new Error(`No test publication for ${name}`);
    return load();
  },
});
await placePublished("filament", "filament-spool");

// Even a plain printer card can look up a holder. Unconfigured reads must stay off the network.
beforeEach(() => {
  fakeApi();
  setLitSession({ epoch: 0, access: { role: "admin", profile: "ada", version: 0 } });
});

afterEach(() => {
  cleanup();
  setReleaseFixture();
  setLitSession(null);
  resetFakeApi();
  window.history.replaceState(null, "", "/");
  sessionStorage.clear();
  workshopClient.clear();
});
