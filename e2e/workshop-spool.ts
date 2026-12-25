import { expect, type Page } from "@playwright/test";
import { remainingWeight } from "./spool-reading";

export const slotPrinter = "Spool test U1";
export const slotSpoolColor = "Tangerine sample";
export const slotWeight = 800;

export async function addSlotPrinter(page: Page, name = slotPrinter) {
  const added = await page.request.post("/api/printers", {
    data: { name, model: "snapmaker-u1", address: "127.0.0.1:9090", token: "idle-token" },
  });
  expect(added.status()).toBe(201);
  const body: unknown = await added.json();
  if (!body || typeof body !== "object" || !("id" in body) || typeof body.id !== "string") {
    throw new Error("The added sandbox printer did not return an id");
  }
  return body.id;
}

export async function addSlotSpool(page: Page, printer: string) {
  const place = await printerSlotPlace(page, printer);
  const added = await page.request.post("/api/filament/spools", {
    data: {
      custom: {
        from: null,
        values: {
          brand: "Fixture",
          "filament.name": "Matte",
          "filament.material": "PLA",
          "color.name": slotSpoolColor,
          "color.hex": "#FF8800",
        },
      },
      bought_as: "spool",
      size: { weight: 1000, diameter: 1.75, refill: false },
      starting_weight_grams: 1000,
      remaining_weight_grams: slotWeight,
      place,
    },
  });
  expect(added.status()).toBe(201);
  const body: unknown = await added.json();
  if (!body || typeof body !== "object" || !("spools" in body) || !Array.isArray(body.spools)) {
    throw new Error("The added sandbox spool did not return a spool list");
  }
  const spool: unknown = body.spools[0];
  if (!spool || typeof spool !== "object" || !("code" in spool) || typeof spool.code !== "string") {
    throw new Error("The added sandbox spool did not return a code");
  }
  return { code: spool.code, path: `/filament/spools/${spool.code}` };
}

async function printerSlotPlace(page: Page, printer: string) {
  // The fixture reports loaded PLA in Ext 1. Its place exists after the printer's first poll.
  let code: string | undefined;
  await expect
    .poll(
      async () => {
        const answer = await page.request.get("/api/filament/printer-slot", {
          params: { printer, holder: "external:1" },
        });
        expect(answer.status()).toBe(200);
        const body: unknown = await answer.json();
        const place = body && typeof body === "object" && "place" in body ? body.place : null;
        if (place && typeof place === "object" && "code" in place && typeof place.code === "string") {
          code = place.code;
        }
        return code !== undefined;
      },
      { message: "Filament discovered the fixture printer's loaded slot" },
    )
    .toBe(true);
  if (!code) throw new Error("The fixture slot did not return a place code");
  return code;
}

export async function openSlotDetails(page: Page, name = slotPrinter) {
  const card = page.getByRole("article", { name, exact: true });
  await expect(card).toBeVisible();
  await card.getByRole("button", { name: "Ext 1 PLA", exact: true }).click();
  return card.getByRole("region", { name: "Filament in External 1", exact: true });
}

/** The packaged Printers consumer renders a real Filament publication without reloading. */
export async function expectLiveSlotSpool(page: Page) {
  const printer = await addSlotPrinter(page);
  const { code, path } = await addSlotSpool(page, printer);

  // Watch the browser's real stream without routing or replacing any requests.
  const changedSpools = new Set<string>();
  const network = await page.context().newCDPSession(page);
  await network.send("Network.enable");
  network.on("Network.eventSourceMessageReceived", ({ eventName, data }) => {
    if (eventName !== "spools") return;
    const event: unknown = JSON.parse(data);
    if (event && typeof event === "object" && "ids" in event && Array.isArray(event.ids)) {
      for (const id of event.ids) if (typeof id === "string") changedSpools.add(id);
    }
  });
  let streamType: string | undefined;
  page.on("response", (response) => {
    if (new URL(response.url()).pathname === "/api/filament/events") {
      streamType = response.headers()["content-type"];
    }
  });
  await page.goto("/");
  const details = await openSlotDetails(page);
  const openSpool = details.getByRole("link", { name: "Open spool →", exact: true });
  await expect(openSpool).toHaveAttribute("href", path);
  const reading = remainingWeight(details);
  await expect(reading).toBeVisible();
  await expect(reading).toHaveAttribute("value", String(slotWeight));
  await expect.poll(() => streamType).toBe("text/event-stream");

  const navigations: string[] = [];
  page.on("framenavigated", (frame) => {
    if (frame === page.mainFrame()) navigations.push(frame.url());
  });
  // Use the signed-in session, but no UI in this tab to trigger a local refresh.
  changedSpools.clear();
  const weighed = await page.request.post(`/api${path}/weight`, { data: { remaining_grams: 642.5 } });
  expect(weighed.status()).toBe(200);
  await expect.poll(() => changedSpools.has(code)).toBe(true);
  await expect(reading).toHaveAttribute("value", "642.5");
  await expect(reading).toBeVisible();
  expect(navigations).toEqual([]);
  await network.detach();

  await openSpool.click();
  await expect(page).toHaveURL(path);
  await expect(page.getByRole("heading", { name: slotSpoolColor, exact: true })).toBeVisible();
  const nav = page.getByRole("navigation", { name: "Main" });
  const inventory = nav.getByRole("link", { name: "Filament", exact: true });
  await expect(inventory).toHaveAttribute("href", "/filament");
  await expect(inventory).toHaveAttribute("aria-current", "page");
  await expect(nav.getByRole("link", { name: "Workspace" })).toHaveAttribute("href", "/workspace");
  return { printer, code, path };
}
