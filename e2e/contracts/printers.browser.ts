import { expect } from "@playwright/test";
import { test } from "./fixture";

const name = "Contract printer";
const model = { id: "snapmaker-u1", name: "Snapmaker U1" };
const missing = "missing-printer";
const exact = { exact: true };

test("reads a saved printer by ID and leaves its details disclosure to the caller", async ({ host }) => {
  const { page, prefix } = host;
  await host.open();
  const added = await host.write("/api/printers", {
    name,
    model: model.id,
    // The disposable Compose mocks listen on this address inside the Printers container.
    address: "127.0.0.1:9090",
    token: "idle-token",
  });
  expect(added.status()).toBe(201);
  const saved: unknown = await added.json();
  if (!saved || typeof saved !== "object" || !("id" in saved) || typeof saved.id !== "string") {
    throw new Error("Printer creation did not return an ID");
  }
  const { id } = saved;
  const fleet = page.waitForResponse((reply) => new URL(reply.url()).pathname === `${prefix}/api/printers/`);
  await page.evaluate((id) => window.contractHost.mountCard(id), id);
  const reply = await fleet;
  expect(reply.status()).toBe(200);
  expect(await reply.json()).toEqual(
    expect.arrayContaining([expect.objectContaining({ id, name, model: expect.objectContaining(model) })]),
  );

  const card = page.getByRole("article", { name, ...exact });
  await expect(card.getByRole("heading", { name, level: 2, ...exact })).toBeVisible();
  await expect(card.getByText(model.name, exact)).toBeVisible();
  const main = page.getByRole("main");
  const tag = page.locator("printers-card");
  await main.evaluate((main) => {
    main.addEventListener("printers-card-disclosure", (event) => {
      if (!(event instanceof CustomEvent)) return;
      const { detail, composed } = event;
      main.dataset["disclosure"] = JSON.stringify({ detail, composed });
    });
  });

  const collapse = card.getByRole("button", { name: `Hide details, ${name}`, ...exact });
  await expect(collapse).toHaveAttribute("aria-expanded", "true");
  await collapse.click();
  await expect(main).toHaveAttribute("data-disclosure", JSON.stringify({ detail: { printerId: id }, composed: true }));
  await expect(collapse).toHaveAttribute("aria-expanded", "true");

  await tag.evaluate((node) => Object.assign(node, { expanded: false }));
  await expect(card.getByRole("button", { name: `Show details, ${name}`, ...exact })).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await tag.evaluate((node, id) => node.setAttribute("printer-id", id), missing);
  await expect(card).toHaveCount(0);
  await tag.evaluate((node, id) => node.setAttribute("printer-id", id), id);
  await expect(card.getByRole("button", { name: `Show details, ${name}`, ...exact })).toBeEnabled();
});
