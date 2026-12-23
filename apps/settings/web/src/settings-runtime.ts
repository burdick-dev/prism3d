import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";

interface RuntimeHost extends HTMLElement {
  runtime?: BrowserRuntime | undefined;
}

export function settingsRuntime(element: HTMLElement) {
  const host = element.closest<RuntimeHost>("settings-page");
  return host?.runtime ?? runtimeFor(element.ownerDocument);
}
