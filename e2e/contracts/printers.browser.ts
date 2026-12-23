import { expect, type Page } from "@playwright/test";
import { remainingWeight } from "../spool-reading";
import { type ContractHost, createSpool, test } from "./fixture";

const exact = { exact: true };
const printer = { name: "Contract printer", model: "Snapmaker U1", state: "idle" };

function mount(page: Page, input: typeof printer) {
  return page.evaluate((input) => window.contractHost.mountCard(input), input);
}

async function savedPrinter(host: ContractHost) {
  const { page, prefix } = host;
  // The disposable Compose mocks listen on this address inside the Printers container.
  const added = await host.write("/api/printers", {
    name: printer.name,
    model: "snapmaker-u1",
    address: "127.0.0.1:9090",
    token: "idle-token",
  });
  expect(added.status()).toBe(201);
  const saved: unknown = await added.json();
  if (!saved || typeof saved !== "object" || !("id" in saved) || typeof saved.id !== "string") {
    throw new Error("Printer creation did not return an ID");
  }
  const reply = await page.evaluate(async (path) => {
    const answer = await fetch(path);
    const body: unknown = await answer.json();
    return { status: answer.status, body };
  }, `${prefix}/api/printers`);
  expect(reply.status).toBe(200);
  if (!Array.isArray(reply.body)) throw new Error("Printer list was not an array");
  const record: unknown = reply.body.find(
    (item: unknown) => item && typeof item === "object" && "id" in item && item.id === saved.id,
  );
  if (
    !record ||
    typeof record !== "object" ||
    !("name" in record) ||
    typeof record.name !== "string" ||
    !("model" in record)
  ) {
    throw new Error("Saved printer was absent from its owner list");
  }
  const { model } = record;
  if (!model || typeof model !== "object" || !("name" in model) || typeof model.name !== "string") {
    throw new Error("Saved printer did not publish its model");
  }
  expect(model).toMatchObject({ id: "snapmaker-u1", name: "Snapmaker U1" });
  return { name: record.name, model: model.name, state: printer.state };
}

test("keeps caller-owned controls usable on a card showing a saved printer", async ({ host }) => {
  const { page } = host;
  await host.open();
  await mount(page, await savedPrinter(host));
  const card = page.getByRole("article", { name: printer.name, ...exact });
  await expect(card.getByRole("heading", { name: printer.name, level: 2, ...exact })).toBeVisible();
  const controls = card.getByRole("button", { name: "Show printer controls", ...exact });
  await expect(controls).toBeEnabled();
  await controls.click();
  await expect(card.getByRole("region", { name: "Printer controls", ...exact })).toBeVisible();

  await page.locator("printers-card").evaluate((element) => element.setAttribute("printer-name", "Renamed printer"));
  await expect(page.getByRole("article", { name: "Renamed printer", ...exact })).toBeVisible();
  await expect(page.getByRole("region", { name: "Printer controls", ...exact })).toBeVisible();
});

test("reports Filament not installed without losing the card's controls", async ({ host }) => {
  const { page } = host;
  const filamentRequests: string[] = [];
  page.on("request", (request) => {
    const path = new URL(request.url()).pathname;
    if (path.startsWith("/published/stand-in/filament/") || path.startsWith(`${host.prefix}/api/filament/`)) {
      filamentRequests.push(path);
    }
  });
  await host.open();
  await mount(page, printer);
  expect(await page.evaluate(() => window.contractHost.placeCardSpool("K7Q2M"))).toBe("not-installed");
  const card = page.getByRole("article", { name: printer.name, ...exact });
  await card.getByRole("button", { name: "Show printer controls", ...exact }).click();
  await expect(card.getByRole("region", { name: "Printer controls", ...exact })).toBeVisible();
  expect(filamentRequests).toEqual([]);
});

test("places the independently published Filament stand-in in the caller's material region", async ({ host }) => {
  const { page, prefix } = host;
  // This case supplies only the peer's test HTTP surface, even when exercising the real Printers API in other cases.
  const standInStock: ContractHost = {
    ...host,
    write: (path, data) => page.request.post(`${prefix}${path}`, { data }),
  };
  const code = await createSpool(standInStock);
  await host.open(true);
  await mount(page, printer);
  expect(await page.evaluate((code) => window.contractHost.placeCardSpool(code), code)).toBe("filament-spool");
  const material = page.getByRole("article", { name: printer.name, ...exact }).getByRole("region", {
    name: "Printer material",
    ...exact,
  });
  await expect(remainingWeight(material)).toHaveAttribute("value", "799.6");
  await expect(material.getByRole("link", { name: "Open spool →", ...exact })).toHaveAttribute(
    "href",
    `/filament/spools/${code}`,
  );
});
