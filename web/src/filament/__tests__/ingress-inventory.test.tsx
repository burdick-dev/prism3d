import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { cleanup, render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { act, render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { appHref, appPath, isIngress } from "../../app-path";
import { FilamentRoot, FilamentScreen } from "../../lit-slice/filament-route";
import { getOverview } from "../data/catalog";
import { readInvoice } from "../data/invoice";
import { SignedOut } from "../data/request";
import { send } from "../data/spool-changes";
import { FilamentHost, homeAssistantApp } from "../host";
import { card, overview, page, polyterra } from "./fixtures";
import { choose, pdf, review } from "./invoice-fixtures";
import { DRYER, places, SHELF_A } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const prefix = "/api/hassio_ingress/opaque";
const apiRoot = `${prefix}/api/filament`;
const inventory = (
  <FilamentHost value={homeAssistantApp}>
    <FilamentScreen />
  </FilamentHost>
);

beforeEach(() => {
  document.documentElement.dataset["filamentHost"] = "home-assistant";
  document.documentElement.dataset["ingressPath"] = prefix;
});

afterEach(() => {
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
});

const link = (name: string) => screen.getByRole("link", { name }).getAttribute("href");

test("an App Member keeps inventory and identity during an outage and sees the dryer recover", async () => {
  jest.useFakeTimers();
  try {
    window.history.replaceState(null, "", `${prefix}/filament/places`);
    const source = { source: "", source_id: "installation" };
    const entities = { power: "sensor.load", energy: "sensor.total" };
    const route = `POST ${prefix}/api/home-assistant/climate/readings`;
    const api = fakeApi({
      [`GET ${prefix}/api/session/permissions`]: {
        body: { profile: "ada", role: "member", version: 0, printer_ids: [] },
      },
      [`GET ${apiRoot}/places`]: { body: places },
      [`GET ${apiRoot}/place-climate`]: { body: { bindings: [{ place: DRYER, ...source, entities }] } },
      [route]: { status: 503 },
    });
    guest(
      <FilamentHost value={homeAssistantApp}>
        <FilamentRoot />
      </FilamentHost>,
    );
    await act(async () => {});
    const card = within(screen.getByRole("region", { name: "Sunlu dryer" }));
    expect(card.getAllByText("Unavailable")).toHaveLength(2);
    expect(card.queryByText("Temperature")).toBeNull();
    expect(card.getByRole("button", { name: /Record drying/ })).toBeTruthy();
    const readings = {
      "sensor.load": { kind: "power", state: "unavailable", unit: "W" },
      "sensor.total": { kind: "energy", state: "13.4", unit: "kWh" },
    };
    api.route(route, { body: { ...source, readings } });
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(card.getByText("13.4 kWh")).toBeTruthy();
    expect(card.getByText("Unavailable")).toBeTruthy();
    readings["sensor.load"].state = "32";
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(card.getByText("32 W")).toBeTruthy();
    expect(card.queryByText("Unavailable")).toBeNull();
    expect(api.navigations()).toEqual([]);
  } finally {
    cleanup();
    jest.useRealTimers();
  }
});

test("only the declared host and exact path segments select the ingress mount", () => {
  window.history.replaceState(null, "", `${prefix}?q=red`);
  expect(appPath()).toBe("/");
  expect(appHref(`${prefix}?q=red`)).toBe(`${prefix}?q=red`);
  const path = "/filament/catalog/a%2Fb";
  const href = `${path}?q=blue%20silk#color`;
  expect(appHref(appHref(href))).toBe(prefix + href);
  window.history.replaceState(null, "", prefix + href);
  expect(appPath()).toBe(path);
  for (const url of ["//example.org/shop", "https://example.org/shop", "#data"]) expect(appHref(url)).toBe(url);
  window.history.replaceState(null, "", `${prefix}2${path}`);
  expect(appPath()).toBe(`${prefix}2${path}`);
  expect(appHref(`${prefix}2${path}`)).toBe(`${prefix}${prefix}2${path}`);
  document.documentElement.dataset["filamentHost"] = "standalone";
  window.history.replaceState(null, "", prefix + href);
  expect(isIngress()).toBe(false);
  expect(appPath()).toBe(prefix + path);
  expect(appHref(href)).toBe(href);
});

test("deep links, catalog filters and browser history stay under ingress; source links stay external", async () => {
  const user = userEvent.setup();
  const catalog = `${prefix}/filament/catalog`;
  window.history.replaceState(null, "", `${catalog}?material=PLA`);
  const api = fakeApi({
    [`GET ${apiRoot}/catalog`]: { body: overview },
    [`GET ${apiRoot}/catalog/filaments`]: { body: page([card("polymaker-polyterra-pla", "PolyTerra PLA")]) },
    [`GET ${apiRoot}/catalog/filaments/polymaker-polyterra-pla`]: { body: polyterra },
    [`GET ${apiRoot}/spools`]: { body: shelf },
  });
  render(inventory);
  const item = await screen.findByRole("link", { name: "PolyTerra PLA" });
  expect(item.getAttribute("href")).toBe(`${catalog}/polymaker-polyterra-pla`);
  expect(link("Catalog")).toBe(`${catalog}?material=PLA`);
  expect(link("Filament")).toBe(`${prefix}/filament`);
  expect(link("Settings")).toBe(`${prefix}/settings`);
  expect(nth(api.sent("GET", `${apiRoot}/catalog/filaments`), 0).query).toBe("?material=PLA");

  await user.click(item);
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  expect(window.location.pathname).toBe(`${catalog}/polymaker-polyterra-pla`);
  expect(link("← Catalog")).toBe(`${catalog}?material=PLA`);
  expect(link("Data sheet")).toBe("https://example.com/polyterra.pdf");
  await act(async () => window.history.back());
  await screen.findByRole("link", { name: "PolyTerra PLA" });
  expect(window.location.pathname + window.location.search).toBe(`${catalog}?material=PLA`);
  await act(async () => window.history.forward());
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  expect(window.location.pathname).toBe(`${catalog}/polymaker-polyterra-pla`);
});

test("a scanned spool opens its prefixed page, subscribes to stock changes and prints labels", async () => {
  window.history.replaceState(null, "", `${prefix}/filament/s/k7q2m`);
  const api = fakeApi({ [`GET ${apiRoot}/spools/K7Q2M`]: { body: spool12 } });
  const stream = api.stream(`${apiRoot}/events`);
  render(inventory);
  const card = within(await screen.findByRole("region", { name: "Library label" }));
  expect(window.location.pathname).toBe(`${prefix}/filament/spools/K7Q2M`);
  expect(stream.opened()).toBe(1);
  const label = `${apiRoot}/labels/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber`;
  expect(card.getByRole("img").getAttribute("src")).toBe(`${label}&v=2`);
  expect(link("View")).toBe(label);
  expect(link("Download")).toBe(`${label}&download=`);
});

const add = `${prefix}/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black`;

test("a new spool previews its label and saves under the same mount", async () => {
  window.history.replaceState(null, "", add);
  fakeApi({
    [`GET ${apiRoot}/catalog/filaments/polymaker-polyterra-pla`]: { body: polyterra },
    [`POST ${apiRoot}/spools`]: { status: 201, body: { spools: [{ code: "K7Q2M" }] } },
    [`GET ${apiRoot}/spools/K7Q2M`]: { body: spool12 },
  });
  render(inventory);
  const preview = await screen.findByRole("img", { name: "Label preview" });
  expect(preview.getAttribute("src")).toBe(`${apiRoot}/labels/new/spool.png?color=polyterra-black&grams=1000`);
  await userEvent.setup().click(screen.getByRole("button", { name: "Save" }));
  await screen.findByRole("region", { name: "Library label" });
  expect(window.location.pathname).toBe(`${prefix}/filament/spools/K7Q2M`);
});

test("a place code keeps its fragment and uses ingress for the image and PDF", async () => {
  const user = userEvent.setup();
  window.history.replaceState(null, "", `${prefix}/filament/places`);
  fakeApi({
    [`GET ${apiRoot}/places`]: { body: places },
    [`GET ${apiRoot}/places/${SHELF_A}`]: {
      body: { place: { ...places.places[0], path: "Shelf A" }, shelf: { ...shelf, groups: [] } },
    },
  });
  render(inventory);
  await user.click(await screen.findByRole("link", { name: "Code for Shelf A" }));
  const preview = await screen.findByRole("img", { name: "Place code for Shelf A" });
  expect(window.location.pathname + window.location.hash).toBe(`${prefix}/filament/places/${SHELF_A}#place-code`);
  expect(preview.getAttribute("src")).toBe(`${apiRoot}/labels/places/${SHELF_A}.png`);
  expect(link("Print place code")).toBe(`${apiRoot}/labels/places/${SHELF_A}.pdf`);
});

test("invoice uploads, AI fallback and review all go through the same ingress", async () => {
  window.history.replaceState(null, "", `${prefix}/filament/invoice`);
  const file = pdf();
  const api = fakeApi({
    [`POST ${apiRoot}/invoices/review`]: { status: 422, body: { code: "no_parser", kind: "pdf" } },
    [`POST ${prefix}/api/ai/invoices/read`]: { body: { found: { purchase: true } } },
    [`POST ${apiRoot}/invoices/review/found`]: { body: { ...review, vendor: null } },
  });
  render(inventory);
  await choose(userEvent.setup(), file);
  await screen.findByRole("heading", { name: "Read with AI · invoice.pdf" });
  expect(nth(api.sent("POST", `${apiRoot}/invoices/review`), 0).body).toBe(file);
  const [upload] = firstItems(api.sent("POST", `${prefix}/api/ai/invoices/read`), 1);
  expect(upload.body).toBe(file);
  expect(upload.query).toBe("?model=preferred");
});

test("expired inventory access reports to the host instead of redirecting to local sign-in", async () => {
  window.history.replaceState(null, "", add);
  const headers = { "X-Filament-Access": "denied" };
  const api = fakeApi({
    [`GET ${apiRoot}/catalog/filaments/polymaker-polyterra-pla`]: { body: polyterra },
    [`GET ${apiRoot}/catalog`]: { status: 401 },
    [`POST ${apiRoot}/spools`]: { status: 403, headers },
    [`POST ${apiRoot}/invoices/review`]: { status: 503, headers },
    [`DELETE ${apiRoot}/places/SH2`]: { status: 403 },
    [`DELETE ${apiRoot}/places/SH3`]: { status: 503 },
  });
  const denials: number[] = [];
  const denied = (event: Event) => denials.push((event as CustomEvent<number>).detail);
  window.addEventListener("prism3d:ingress-denied", denied);
  try {
    await expect(getOverview()).rejects.toBeInstanceOf(SignedOut);
    render(inventory);
    await userEvent.setup().click(await screen.findByRole("button", { name: "Save" }));
    expect((await readInvoice(pdf())).ok).toBe(false);
    expect((await send("DELETE", "/api/filament/places/SH2")).ok).toBe(false);
    expect((await send("DELETE", "/api/filament/places/SH3")).ok).toBe(false);
    expect(denials).toEqual([401, 403, 503]);
    expect(api.navigations()).toEqual([]);
  } finally {
    window.removeEventListener("prism3d:ingress-denied", denied);
  }
});

test("without an access provider the inventory fallback exposes no local sign-in on ingress", async () => {
  window.history.replaceState(null, "", `${prefix}/filament/spools`);
  fakeApi({ [`GET ${apiRoot}/spools`]: { body: shelf } });
  guest(inventory);
  await screen.findByRole("heading", { level: 1, name: "Filament" });
  expect(screen.queryByRole("link", { name: "Sign in" })).toBeNull();
});
