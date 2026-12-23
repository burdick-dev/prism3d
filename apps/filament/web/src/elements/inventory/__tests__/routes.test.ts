import { expect, test } from "bun:test";
import { open, screen, waitFor } from "../../../__tests__/fixture";
import { navigate } from "../../../data/location";
import { routeAt, scannedSpool } from "../../../routes";

test.each([
  ["/filament/spools", "filament-my-spools", undefined],
  ["/filament/spools/new", "filament-add-spool", undefined],
  ["/filament/spools/k7q2m", "filament-spool-detail", "K7Q2M"],
  ["/filament/catalog", "filament-catalog", undefined],
  ["/filament/catalog/vendor%2Fblend", "filament-filament-detail", "vendor/blend"],
  ["/filament/catalog/colors/light%20blue", "filament-color-detail", "light blue"],
  ["/filament/places", "filament-places", undefined],
  ["/filament/places/sh2", "filament-place-detail", "SH2"],
  ["/filament/import", "filament-import", undefined],
  ["/filament/invoice", "filament-invoice", undefined],
  ["/filament/receive", "filament-receive", undefined],
])("matches shipped route %s", (path, tag, id) => {
  const route = routeAt(path);
  expect(route?.tag).toBe(tag);
  expect(route?.id).toBe(id);
});

test("invalid identifiers are not interpreted as catalog records or aliases", () => {
  expect(routeAt("/filament/catalog/%E0%A4")).toBeUndefined();
  expect(routeAt("/filament/catalog/colors/one/two")).toBeUndefined();
  expect(routeAt("/filament/places/000")).toBeUndefined();
  expect(scannedSpool("/filament/s/k7q2m")).toBe("K7Q2M");
  expect(scannedSpool("/filament/s/00000")).toBeUndefined();
});

test("a guest keeps the guarded deep link for sign-in and makes no inventory request", async () => {
  const next = "/filament/receive?spools=K7Q2M";
  const { api } = await open(next, {}, { access: { role: "guest" }, standalone: true });
  const signIn = await screen.findByRole("link", { name: "Sign in" });
  expect(signIn.getAttribute("href")).toBe(`/login?next=${encodeURIComponent(next)}`);
  expect(api.sent("GET", "/api/filament/spools/on-order")).toEqual([]);
  expect(api.sent("GET", "/api/filament/places")).toEqual([]);
});

test("an unknown path offers an in-app return and focuses its heading on arrival", async () => {
  const { api, shown } = await open("/filament/receive", {}, { access: { role: "guest" } });
  expect(shown.shadowRoot).toBeNull();
  await screen.findByRole("link", { name: "Sign in" });
  navigate("/filament/not-a-place");
  const heading = await screen.findByRole("heading", { name: "Page not found" });
  expect(document.activeElement).toBe(heading);
  expect(screen.getByRole("link", { name: "Go to my spools" }).getAttribute("href")).toBe("/filament/spools");
  expect(api.sent("GET", "/api/filament/spools")).toEqual([]);
});

test("a scan under ingress replaces the short address while keeping its query", async () => {
  const prefix = "/api/hassio_ingress/fixture";
  const { api } = await open("/filament/s/k7q2m?from=label", {}, { ingress: prefix });
  expect(location.pathname + location.search).toBe(`${prefix}/filament/spools/K7Q2M?from=label`);
  await waitFor(() => expect(api.sent("GET", `${prefix}/api/filament/spools/K7Q2M`)).toHaveLength(1));
  expect(api.sent("GET", "/api/filament/spools/K7Q2M")).toEqual([]);
});
