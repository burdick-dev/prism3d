// Gives `bun test` a browser DOM, and resets it and the fake API after every test.
import { afterEach, beforeEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

GlobalRegistrator.register({
  url: "http://localhost/",
  // Opening a listing in a new tab must not fetch the external site in component tests.
  settings: { navigation: { disableChildPageNavigation: true } },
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

// Even a plain printer card can look up a holder. Unconfigured reads must stay off the network.
beforeEach(() => {
  fakeApi();
});

afterEach(() => {
  cleanup();
  resetFakeApi();
  window.history.replaceState(null, "", "/");
  sessionStorage.clear();
  queryClient.clear();
  workshopClient.clear();
});
