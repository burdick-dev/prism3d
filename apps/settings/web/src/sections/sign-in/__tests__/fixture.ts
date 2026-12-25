import { spyOn } from "bun:test";
import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, screen } from "@testing-library/dom";
import type { SectionContext, SettingsSession } from "../../../../../../../shared/web/src/settings";
import type { LocalSettingsSection } from "../session";

export { screen };

let current: BrowserRuntime | undefined;
export function runtime() {
  if (!current) throw new Error("Expected a Settings test runtime");
  return current;
}

export function cleanup() {
  document.body.replaceChildren();
  current?.setSession(null);
  current = undefined;
}

export function place<T extends LocalSettingsSection>(element: T) {
  element.runtime = runtime();
  document.body.append(element);
  return element;
}

export function settings(
  fetch: FetchApi,
  input: Partial<Omit<SectionContext, "session">> = {},
  access: SettingsSession["access"] = { role: "admin", profile: "ada", version: 1 },
): SectionContext {
  current = new BrowserRuntime({
    installed: [
      { id: "host", apiBase: "/api/" },
      { id: "filament", apiBase: "/api/filament/" },
      {
        id: "help",
        apiBase: "/api/help/",
        help: { label: "General", index: "/general/index.json", ids: ["help.https-address", "help.tailscale"] },
      },
    ],
    fetch,
  });
  const session: SettingsSession = { epoch: 1, access };
  current.setSession(session);
  return {
    session,
    installed: [
      { id: "filament", settingsSections: [] },
      { id: "printers", settingsSections: [] },
    ],
    ingressPath: "",
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    visible: true,
    policy: "loading",
    returnUrl: new URL("http://localhost/settings"),
    reportAvailable() {},
    reportPolicy() {},
    navigate() {},
    ...input,
  };
}

export const status = (code: number) => new Response(null, { status: code });

export async function click(name: string) {
  fireEvent.click(await screen.findByRole("button", { name }));
}

export function enter(label: string, value: string) {
  fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

export async function submit(label: string) {
  const button = await screen.findByRole("button", { name: label });
  if (!(button instanceof HTMLButtonElement) || !button.form) throw new Error("Expected a submit button");
  fireEvent.submit(button.form);
}

/** Observe the browser redirect contract without following a real login return. */
export async function signInReturn(next: string, action: () => Promise<void>) {
  const previous = window.location.href;
  window.history.replaceState(null, "", next);
  const navigation = Promise.withResolvers<string>();
  const assign = spyOn(window.location, "assign").mockImplementation((url) => navigation.resolve(String(url)));
  try {
    await action();
    return await navigation.promise;
  } finally {
    assign.mockRestore();
    window.history.replaceState(null, "", previous);
  }
}
