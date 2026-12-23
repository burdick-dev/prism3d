import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

for (const width of [390, 1356]) {
  test(`U1 reports local firmware, nozzles and configured mode without a cloud connection at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const printer = {
      id: "u1",
      name: "Workshop U1",
      status: "connected",
      model: { id: "snapmaker-u1", name: "Snapmaker U1", protocol: "moonraker", drawing: "toolchanger" },
      job_state: "printing",
      job_name: "Fixture.gcode",
      job_progress: 0.42,
      remaining_seconds: 2100,
      bed_temp: 58,
      chamber_temp: 34,
      light_on: null,
      details: {
        firmware_version: "2.0.0",
        configured_mode: "cloud",
        bed_target: 60,
        fans: [],
        units: [],
        nozzles: [],
      },
      toolheads: [0.4, 0.4, 0.6, null].map((diameter, i) => ({
        label: `T${i + 1}`,
        temperature: [32, 210, null, 27][i],
        target: i === 1 ? 215 : 0,
        active: i === 1,
        nozzle: { diameter },
      })),
    };
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    const commands: string[] = [];
    page.on("request", (request) => {
      if (request.method() !== "GET" && request.url().includes("/api/printers/u1/")) commands.push(request.url());
    });
    await signIn(page);
    const card = page.getByRole("article", { name: printer.name });
    const connections = card.locator("button.connection-pill");
    const pill = card.getByRole("button", { name: "Moonraker · on your network" });
    await expect(card.getByText("Firmware 2.0.0")).toBeVisible();
    await expect(connections).toHaveCount(1);
    await expect(pill).toBeVisible();
    const tiles = card.getByRole("list", { name: "Nozzle diameters" }).getByRole("listitem");
    await expect(tiles).toHaveCount(4);
    const size = (tile: number) => tiles.nth(tile).getByRole("strong");
    await expect.poll(async () => Number.parseFloat((await size(2).textContent()) ?? "")).toBe(0.6);
    // A toolhead that reports no nozzle has no size to show.
    await expect(size(3)).toHaveCount(0);
    await pill.click();
    const panel = page.getByRole("dialog", { name: "Connection" });
    const details = await panel
      .getByRole("term")
      .evaluateAll((terms) => terms.map((term) => [term.textContent, term.nextElementSibling?.textContent]));
    expect(details).toEqual([
      ["Moonraker on your network", "Connected"],
      ["Firmware", "2.0.0"],
      ["Nozzles", "T1 0.4 mm · T2 0.4 mm · T3 0.6 mm"],
      ["Mode set on the printer", "Cloud mode"],
    ]);
    await panel.getByRole("button", { name: "Close" }).click();
    await expect(pill).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(commands).toEqual([]);
  });
}
