// Gives `bun test` a browser DOM, and resets it and the fake API after every test.
import { afterEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

GlobalRegistrator.register({ url: "http://localhost/" });

const { cleanup } = await import("@testing-library/react");
const { resetFakeApi } = await import("./fake-api");
const { queryClient } = await import("../filament/data/query");

afterEach(() => {
  cleanup();
  resetFakeApi();
  window.history.replaceState(null, "", "/");
  sessionStorage.clear();
  queryClient.clear();
});
