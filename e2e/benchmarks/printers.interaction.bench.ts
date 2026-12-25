import { expect } from "@playwright/test";
import { test } from "../owner-session";
import { connectPrinter, printerProtocol } from "../printers-protocol";
import { benchmark, clickToRender } from "./interaction";

test("Printers: pause to updated fleet control", async ({ page }, info) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Benchmark U1");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("controls-fixture");
  expect((await connectPrinter(page)).status()).toBe(201);
  const card = page.getByRole("article", { name: "Benchmark U1", exact: true });
  const pause = card.getByRole("button", { name: "Pause", exact: true });
  const resume = card.getByRole("button", { name: "Resume", exact: true });
  await benchmark(info, info.title, async () => {
    await expect(pause).toBeEnabled();
    const sample = await clickToRender(pause, { selector: 'article button[aria-label="Resume"]:enabled' });
    await expect(resume).toBeEnabled();
    const state = await page.request.get(`${printerProtocol()}/printer/objects/query?print_stats`, {
      headers: { "X-Api-Key": "controls-fixture" },
    });
    expect(state.status()).toBe(200);
    expect(await state.json()).toMatchObject({ result: { status: { print_stats: { state: "paused" } } } });
    await resume.click();
    await expect(pause).toBeEnabled();
    return sample;
  });
});
