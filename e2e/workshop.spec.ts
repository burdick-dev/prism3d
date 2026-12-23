import { expect, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { publishedUrl, releaseManifest } from "./release-document";
import { signIn } from "./sign-in";
import { remainingWeight } from "./spool-reading";
import { addSlotPrinter, addSlotSpool, openSlotDetails, slotSpoolColor, slotWeight } from "./workshop-spool";

test("a person signs in", async ({ page }) => {
  await signIn(page);
  await expect(page.getByRole("heading", { name: "No printers yet" })).toBeVisible();
});

test("the phone shell opens and closes navigation without losing the running print", async ({ page }) => {
  await signIn(page);
  const long = "Garage enclosure printer by the back door";
  const file = "enclosure-lid-with-hinges-and-cable-pass-through-v12-final.gcode";
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill(long);
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("long-job-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const name = page.getByRole("heading", { name: long, exact: true });
  await expect(name).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  const menu = page.getByRole("button", { name: "Menu" });
  const settings = page.getByRole("link", { name: "Settings" });
  await expect(settings).toBeHidden();
  await menu.click();
  await expect(settings).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await expect(menu).toBeFocused();

  // The card's own one-line clipping and full titles are checked in the isolated fleet suite.
  const card = page.getByRole("article").filter({ has: name });
  await expect(card.getByText(file, { exact: true })).toBeVisible();

  await page.setViewportSize({ width: 1280, height: 900 });
  await expect(menu).toBeHidden();
  await expect(settings).toBeVisible();
});

test("the desktop shell leaves space for fleet controls when a classic scrollbar takes width", async ({ page }) => {
  const printers = ["standby", "printing", "printing"].map((job_state, index) =>
    printerFixture({
      id: String(index),
      name: `Printer ${index + 1}`,
      model: snapmakerU1,
      status: "connected",
      job_state,
    }),
  );
  await page.route("**/api/printers", (route) => route.fulfill({ json: printers }));
  // The list here is made up, so the stack's change stream must not add the printers other tests
  // save to it: without the stream, the workshop reads this list on its timer.
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.setViewportSize({ width: 1100, height: 900 });
  await signIn(page);
  await expect(page.getByRole("navigation", { name: "Main" })).toBeVisible();
  await page.getByRole("button", { name: "Printing: 2", exact: true }).click();

  // Model the space a classic scrollbar takes without depending on the runner's scrollbar style.
  await page.addStyleTag({ content: "main { padding-inline-end: calc(2.5rem + 16px); }" });
  const narrowHeading = await page.getByRole("heading", { name: "2 printers", exact: true }).boundingBox();
  const narrowGroup = await page.getByRole("combobox", { name: "Group by" }).boundingBox();
  if (!narrowHeading || !narrowGroup) throw new Error("Missing count or grouping control at narrow desktop width");
  expect(narrowHeading.y + narrowHeading.height).toBeLessThan(narrowGroup.y);
});

test("the theme saved in Settings follows navigation to Printers and Filament", async ({ page }) => {
  await signIn(page);
  await page.emulateMedia({ colorScheme: "light" });
  await page.getByRole("link", { name: "Settings" }).click();

  const theme = page.getByRole("radiogroup", { name: "Theme" });
  const darkChoice = theme.getByRole("radio", { name: "Dark" });
  const body = page.locator("body");
  const dark = "rgb(31, 36, 44)";
  await darkChoice.click();
  await expect(darkChoice).toBeChecked();

  const navigation = page.getByRole("navigation", { name: "Main" });
  await navigation.getByRole("link", { name: "Printers" }).click();
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  await expect(body).toHaveCSS("background-color", dark);
  await navigation.getByRole("link", { name: "Filament" }).click();
  await expect(page.getByRole("heading", { name: "Filament", exact: true })).toBeVisible();
  await expect(body).toHaveCSS("background-color", dark);
});

test("every app uses the saved dark canvas before its bundles load", async ({ page }) => {
  await signIn(page);
  await page.emulateMedia({ colorScheme: "light" });
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("radio", { name: "Dark" }).click();
  await expect(page.getByRole("radio", { name: "Dark" })).toBeChecked();

  // A slow load should not show a light page while waiting for the app styles or module.
  await page.route("**/assets/*.{js,css}", (route) => route.abort());
  for (const path of ["/", "/filament/", "/projects/"]) {
    const document = await page.goto(path, { waitUntil: "load" });
    expect(document?.ok(), path).toBe(true);
    const canvas = page.locator("html");
    await expect(canvas, path).toHaveCSS("color-scheme", "dark");
    await expect(canvas, path).toHaveCSS("background-color", "rgb(31, 36, 44)");
  }
});

test("an open printer slot shows its Filament spool, live weight, and link to the spool", async ({ page }) => {
  await signIn(page);
  const { code, path } = await addSlotSpool(page, await addSlotPrinter(page));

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
});

test("a printer card remains usable when Filament cannot load and shows the spool after reload", async ({ page }) => {
  await signIn(page);
  const name = "Spool publication U1";
  const { path } = await addSlotSpool(page, await addSlotPrinter(page, name));
  const { apps } = await releaseManifest(page);
  expect(apps.map(({ id }) => id)).toEqual(["printers", "filament", "projects", "production", "settings"]);
  const publication = new URL(await publishedUrl(page, "@prism3d/filament/spool"), page.url());
  expect(publication.origin).toBe(new URL(page.url()).origin);

  // Fail only the registered module's publication, not any service endpoint.
  await page.route(publication.href, (route) => route.fulfill({ status: 503 }));
  await page.reload();
  const details = await openSlotDetails(page, name);
  const unavailable = details
    .getByLabel("Filament unavailable", { exact: true })
    .or(details.getByLabel("Spool unavailable", { exact: true }));
  await expect(unavailable).toBeVisible();
  await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  await expect(details.getByRole("link", { name: "Open spool →", exact: true })).toHaveCount(0);
  expect((await page.request.get(`/api${path}`)).status()).toBe(200);

  await page.unroute(publication.href);
  await page.reload();
  await openSlotDetails(page, name);
  await expect(unavailable).toHaveCount(0);
  await expect(remainingWeight(details)).toBeVisible();
  await expect(remainingWeight(details)).toHaveAttribute("value", String(slotWeight));
  await expect(details.getByRole("link", { name: "Open spool →", exact: true })).toHaveAttribute("href", path);
});
