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

test("a person adds a printer", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Snapmaker U1/ }).click();
  await expect(page.getByRole("combobox", { name: "Model" }).getByText("Snapmaker U1", { exact: true })).toBeVisible();
  await page.getByLabel("Printer name").fill("U1");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "U1" }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Snapmaker U1", { exact: true })).toBeVisible();
  for (const tool of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    await expect(card.getByText(tool, { exact: true })).toBeVisible();
  }
  await expect(card.getByText(/^active/)).toBeVisible();
  await expect(card.getByText("PLA")).toBeVisible();

  // On a phone the card is compact, and each temperature tile's label is still whole.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const tool of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    const label = card.getByText(tool, { exact: true });
    expect(await label.evaluate((node) => node.scrollWidth > node.clientWidth)).toBe(false);
  }
});

test("a person edits a printer and then removes it", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Shelf");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  await expect(page.getByRole("heading", { name: "Shelf", exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Actions for Shelf" }).click();
  await page.getByRole("button", { name: "Edit printer" }).click();
  await expect(page.getByRole("heading", { name: "Edit printer" })).toBeVisible();
  await expect(page.getByLabel("API key")).toHaveAttribute("placeholder", "A key is saved");
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Other Moonraker printer/ }).click();
  await page.getByLabel("Printer name").fill("Spare");
  await page.getByRole("button", { name: "Save changes" }).click();

  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Spare", exact: true }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Other Moonraker printer", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Shelf", exact: true })).toHaveCount(0);

  await page.getByRole("button", { name: "Actions for Spare" }).click();
  await page.getByRole("button", { name: "Remove printer" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Remove Spare?" });
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(card).toBeVisible();
  await expect(page.getByRole("button", { name: "Actions for Spare" })).toBeFocused();

  await page.getByRole("button", { name: "Actions for Spare" }).click();
  await page.getByRole("button", { name: "Remove printer" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove printer" }).click();
  await expect(page.getByRole("heading", { name: "Spare", exact: true })).toHaveCount(0);
});

test("a person pauses, resumes, lights, and stops a print, then clears the plate", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Lit");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Lit", exact: true }) });

  const pause = card.getByRole("button", { name: "Pause" });
  // Keyboard focus, so its tooltip shows: over to Stop and back. Stop always follows Pause in the
  // job actions, while the card above them still fills in as the printer's first reports arrive,
  // so a step back from Pause could land on a control that then appears in between.
  await pause.focus();
  await page.keyboard.press("Tab");
  await expect(card.getByRole("button", { name: "Stop" })).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(pause).toBeFocused();
  await expect(card.getByRole("tooltip", { name: "Pause print" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(card.getByRole("tooltip")).toBeHidden();
  await expect(pause).toBeFocused();
  await page.keyboard.press("Enter");
  await card.getByRole("button", { name: "Resume" }).click();
  await expect(pause).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  const stop = card.getByRole("button", { name: "Stop" });
  const light = card.getByRole("switch", { name: "Light on Lit" });
  for (const control of [pause, stop, light]) {
    const rect = await control.boundingBox();
    expect(rect?.width).toBeGreaterThanOrEqual(44);
    expect(rect?.height).toBeGreaterThanOrEqual(44);
    expect(rect && rect.x >= 0 && rect.x + rect.width <= 390).toBe(true);
  }
  // A phone still spells the control out.
  await expect(stop.getByText("Stop", { exact: true })).toBeVisible();
  await expect(light).toHaveAttribute("aria-checked", "false");
  await light.click();
  await expect(light).toHaveAttribute("aria-checked", "true");

  await card.getByRole("button", { name: "Stop" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Stop the print on Lit?" });
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Stop" })).toBeFocused();
  await card.getByRole("button", { name: "Stop" }).click();
  await dialog.getByRole("button", { name: "Stop print" }).click();
  await expect(card.getByText("Stopped", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Stop" })).toHaveCount(0);

  await card.getByRole("button", { name: "Plate cleared" }).click();
  await expect(card.getByText("Idle", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Plate cleared" })).toHaveCount(0);
});

test("a heater's panel opens beside its tile, stays inside the window, and is a sheet on a phone", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Snapmaker U1/ }).click();
  await page.getByLabel("Printer name").fill("Idle");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("idle-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Idle", exact: true }) });
  const tile = card.getByRole("button", { name: /^T1/ });
  const setter = page.getByRole("dialog", { name: "T1" });
  const box = async (element: typeof tile) => {
    const found = await element.boundingBox();
    if (!found) throw new Error("not on screen");
    return found;
  };

  // A window tall enough to leave room under the tile.
  const size = page.viewportSize();
  if (!size) throw new Error("no viewport");
  await page.setViewportSize({ width: size.width, height: 2000 });
  await tile.click();
  const below = await box(setter);
  const under = await box(tile);
  expect(below.y).toBeGreaterThanOrEqual(under.y + under.height);
  // The graph shows what the printer service has read since it started watching the printer.
  const history = setter.getByRole("region", { name: "History" });
  await expect(history.getByRole("button", { name: "24 h" })).toHaveAttribute("aria-pressed", "true");
  const latest = history.getByRole("definition").first();
  await expect.poll(async () => Number.parseFloat((await latest.textContent()) ?? "")).toBe(25);
  await expect(history.locator("path.printers-history-reading, circle.printers-history-lone").first()).toBeVisible();
  // Set temperature is folded under it. Its refusal reads as a note, not as another tile.
  // Opening the fold shows the setter straight away, with no second Set temperature row.
  await setter.getByText("Details and Set temperature").click();
  await expect(setter.getByRole("button", { name: "Set temperature", exact: true })).toHaveCount(0);
  await setter.getByLabel("Temperature in degrees").fill("999");
  await setter.getByRole("button", { name: "Heat to 999°" }).click();
  await expect(setter.getByRole("alert")).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await page.keyboard.press("Escape");
  await expect(setter).toHaveCount(0);

  // With no room under the tile, it opens over it, and its top stays in the window.
  await page.setViewportSize({ width: size.width, height: Math.ceil(under.y + under.height + 24) });
  const tileNow = await box(tile);
  await tile.click();
  const above = await box(setter);
  expect(above.y + above.height).toBeLessThanOrEqual(tileNow.y);
  expect(above.y).toBeGreaterThanOrEqual(0);

  // Given room under the tile again, it moves back there.
  await page.setViewportSize({ width: size.width, height: 2000 });
  await expect(async () => {
    expect((await box(setter)).y).toBeGreaterThanOrEqual((await box(tile)).y);
  }).toPass();

  // Narrowed to a phone while open, it becomes a sheet across the bottom of the window, and
  // pressing above it closes it. Opened on a phone, it is a sheet from the start.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const opened of [false, true]) {
    if (opened) await tile.click();
    await expect(async () => {
      const sheet = await box(setter);
      expect(Math.round(sheet.x)).toBe(0);
      expect(Math.round(sheet.width)).toBe(390);
      expect(Math.round(sheet.y + sheet.height)).toBe(844);
    }).toPass();
    await page.mouse.click(195, 40);
    await expect(setter).toHaveCount(0);
  }
});

test("on a phone, the menu shows the navigation and long names stay on one line", async ({ page }) => {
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

  // The printer's name and its job's file are each cut short on one line, whole in their title.
  const card = page.getByRole("article").filter({ has: name });
  for (const [text, element] of [
    [long, name],
    [file, card.getByText(file, { exact: true })],
  ] as const) {
    await expect(element).toHaveAttribute("title", text);
    const line = await element.evaluate((node) => {
      const range = document.createRange();
      range.selectNodeContents(node);
      const tops = new Set([...range.getClientRects()].map((rect) => Math.round(rect.top)));
      return { lines: tops.size, cut: node.scrollWidth > node.clientWidth };
    });
    expect(line.lines).toBe(1);
    expect(line.cut).toBe(true);
  }

  await page.setViewportSize({ width: 1280, height: 900 });
  await expect(menu).toBeHidden();
  await expect(settings).toBeVisible();
});

test("cards pack into the columns the window allows, and follow it when it narrows", async ({ page }) => {
  await signIn(page);
  const printers: [string, string][] = [
    ["Pack A", "sandbox-token"],
    ["Pack B", "idle-token"],
    ["Pack C", "idle-token"],
    ["Pack D", "long-job-token"],
  ];
  for (const [name, token] of printers) {
    await page.getByRole("button", { name: "Add printer" }).first().click();
    await page.getByLabel("Printer name").fill(name);
    await page.getByLabel("Address").fill("127.0.0.1:9090");
    await page.getByLabel("API key").fill(token);
    await page.getByRole("button", { name: "Connect" }).click();
    await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  }
  // Pack D's fans have names wider than a card: one fan can be set, and the firmware runs the
  // other, which says auto. Both open their graph.
  const fans = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Pack D", exact: true }) });
  await expect(fans.getByRole("button", { name: /^Rear electronics enclosure/ })).toBeVisible();
  await expect(fans.getByRole("button", { name: /^Mainboard\+power supply enclosure.*auto$/ })).toBeVisible();
  const list = page.locator(".cards");
  const layout = () =>
    list.evaluate((grid) => {
      const outer = grid.getBoundingClientRect();
      const cards = Array.from(grid.children).map((card) => card.getBoundingClientRect());
      const overlap = cards.some((a, i) =>
        cards.some(
          (b, j) =>
            i < j && a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1,
        ),
      );
      return {
        sized: cards.every((card) => card.width > 0 && card.height > 0),
        columns: new Set(cards.map((card) => Math.round(card.left))).size,
        overlap,
        inside: cards.every((card) => card.left >= outer.left - 1 && card.right <= outer.right + 1),
        // Nothing in a card, such as a tile with a long name, reaches past the card's edges.
        contained: Array.from(grid.children).every((card) => {
          const edge = card.getBoundingClientRect();
          return Array.from(card.querySelectorAll("*")).every((part) => {
            const box = part.getBoundingClientRect();
            return box.width === 0 || (box.left >= edge.left - 1 && box.right <= edge.right + 1);
          });
        }),
        count: cards.length,
      };
    });

  // The Connect button's last click can land over a filament slot after
  // resizing. Measure the cards, not a hover panel positioned over them.
  await page.mouse.move(0, 0);
  // Standard cards at 1900, 1280 and 600; compact ones at 720 and 390.
  for (const [width, columns] of [
    [1900, 3],
    [1280, 2],
    [720, 2],
    [600, 1],
    [390, 1],
    [1280, 2],
  ] as const) {
    await page.setViewportSize({ width, height: 1000 });
    await expect(async () => {
      const now = await layout();
      expect(now.sized).toBe(true);
      expect(now.columns).toBe(Math.min(columns, now.count));
      expect(now.overlap).toBe(false);
      expect(now.inside).toBe(true);
      expect(now.contained).toBe(true);
    }).toPass();
  }
});

test("desktop search and controls share a row without shifting the printer count or cards", async ({ page }) => {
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
  await page.setViewportSize({ width: 1280, height: 900 });
  await signIn(page);

  async function gaps(tile: string, total: string, controls: readonly string[] = []) {
    await page.getByRole("button", { name: tile, exact: true }).click();
    const search = await page.getByRole("textbox", { name: "Find a printer" }).boundingBox();
    const heading = await page.getByRole("heading", { name: total, exact: true }).boundingBox();
    const card = await page.getByRole("article").first().boundingBox();
    if (!search || !heading || !card) throw new Error("Missing search field, printer count, or first card");
    for (const control of controls) {
      const select = await page.getByRole("combobox", { name: control }).boundingBox();
      if (!select) throw new Error(`Missing ${control}`);
      expect(select.x).toBeGreaterThan(search.x + search.width);
      expect(select.y).toBeCloseTo(search.y);
    }
    return { belowSearch: heading.y - (search.y + search.height), aboveCards: card.y - (heading.y + heading.height) };
  }

  const idle = await gaps("Idle: 1", "1 printer");
  for (const [tile, total, controls] of [
    ["All printers: 3", "3 printers", ["Group by"]],
    ["Printing: 2", "2 printers", ["Group by", "Sort printing jobs"]],
  ] as const) {
    const shown = await gaps(tile, total, controls);
    expect(shown.belowSearch, `${tile}: search to count`).toBeCloseTo(idle.belowSearch);
    expect(shown.aboveCards, `${tile}: count to cards`).toBeCloseTo(idle.aboveCards);
  }
  await page.getByRole("combobox", { name: "Group by" }).selectOption({ label: "Printer model" });
  const grouped = await gaps("Printing: 2", "2 printers", ["Group by", "Only show", "Sort printing jobs"]);
  expect(grouped.belowSearch).toBeCloseTo(idle.belowSearch);

  // Model the space a classic scrollbar takes without depending on the runner's scrollbar style.
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.addStyleTag({ content: "main { padding-inline-end: calc(2.5rem + 16px); }" });
  const narrowHeading = await page.getByRole("heading", { name: "2 printers", exact: true }).boundingBox();
  const narrowGroup = await page.getByRole("combobox", { name: "Group by" }).boundingBox();
  if (!narrowHeading || !narrowGroup) throw new Error("Missing count or grouping control at narrow desktop width");
  expect(narrowHeading.y + narrowHeading.height).toBeLessThan(narrowGroup.y);

  await page.setViewportSize({ width: 390, height: 844 });
  const heading = await page.getByRole("heading", { name: "2 printers", exact: true }).boundingBox();
  const group = await page.getByRole("combobox", { name: "Group by" }).boundingBox();
  if (!heading || !group) throw new Error("Missing phone printer count or grouping control");
  expect(heading.y + heading.height).toBeLessThan(group.y);
});

test("appearance follows the system or a saved theme across Prism3D", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Settings" }).click();

  const theme = page.getByRole("radiogroup", { name: "Theme" });
  const system = theme.getByRole("radio", { name: "System" });
  const lightChoice = theme.getByRole("radio", { name: "Light" });
  const darkChoice = theme.getByRole("radio", { name: "Dark" });
  const body = page.locator("body");
  const main = page.getByRole("main");
  const light = "rgb(246, 241, 231)";
  const dark = "rgb(31, 36, 44)";

  await expect(system).toBeChecked();
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(body).toHaveCSS("background-color", dark);
  await expect(main).toHaveCSS("color", "rgb(236, 238, 241)");

  await lightChoice.click();
  await expect(body).toHaveCSS("background-color", light);
  await expect(main).toHaveCSS("color", "rgb(35, 38, 45)");
  await expect(theme).toHaveCSS("color-scheme", "light");

  await page.emulateMedia({ colorScheme: "light" });
  await lightChoice.press("ArrowRight");
  await expect(darkChoice).toBeFocused();
  await expect(darkChoice).toBeChecked();
  await expect(body).toHaveCSS("background-color", dark);
  await expect(theme).toHaveCSS("color-scheme", "dark");
  await page.reload();
  await expect(darkChoice).toBeChecked();
  await expect(body).toHaveCSS("background-color", dark);

  const navigation = page.getByRole("navigation", { name: "Main" });
  await navigation.getByRole("link", { name: "Printers" }).click();
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  await expect(body).toHaveCSS("background-color", dark);
  await navigation.getByRole("link", { name: "Filament" }).click();
  await expect(page.getByRole("heading", { name: "Filament", exact: true })).toBeVisible();
  await expect(body).toHaveCSS("background-color", dark);

  await page.getByRole("link", { name: "Settings" }).click();
  await page.setViewportSize({ width: 390, height: 844 });
  await theme.scrollIntoViewIfNeeded();
  await expect(theme).toBeInViewport({ ratio: 1 });
  await system.click();
  await expect(body).toHaveCSS("background-color", light);
  await page.emulateMedia({ colorScheme: "dark" });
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

// The change stream (ADR 0020): a printer added in another tab shows in the workshop without a
// reload, and without the list being read again: the stream carries the printer itself.
test("a printer added in another tab shows in the workshop without reading the list again", async ({
  page,
  context,
}) => {
  // Sign-in opens its own fleet and stream. Don't count its in-flight reads.
  const login = await context.newPage();
  await signIn(login);
  await login.close();
  let reads = 0;
  page.on("request", (request) => {
    if (request.method() === "GET" && new URL(request.url()).pathname === "/api/printers") reads += 1;
  });
  const stream = page.waitForResponse("**/api/printers/events");
  await page.goto("/");
  expect((await stream).headers()["content-type"]).toBe("text/event-stream");
  // The list is read as the page opens and again as the stream opens.
  await expect.poll(() => reads).toBeGreaterThanOrEqual(2);
  const settled = reads;

  const other = await context.newPage();
  await other.goto("/");
  const status = await other.evaluate(async () => {
    const answer = await fetch("/api/printers", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: "Streamed", address: "127.0.0.1:9090", token: "sandbox-token" }),
    });
    return answer.status;
  });
  expect(status).toBeLessThan(300);

  await expect(page.getByRole("heading", { name: "Streamed" })).toBeVisible();
  expect(reads).toBe(settled);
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
  expect(apps.map(({ id }) => id)).toEqual(["printers", "filament", "projects", "settings"]);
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
