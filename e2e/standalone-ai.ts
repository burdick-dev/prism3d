import { expect, type Page, test } from "@playwright/test";

const providers = "/api/ai/providers";
const choices = "/api/ai/models/invoice";
const preferred = "/api/ai/invoices/read?model=preferred";
const photo = {
  name: "receipt.png",
  mimeType: "image/png",
  buffer: Buffer.from("\x89PNG\r\n\x1a\n an invented receipt", "binary"),
};

export async function deniedAi(page: Page, headers: Record<string, string>) {
  const options = { headers, maxRedirects: 0 };
  for (const path of [providers, choices]) {
    expect((await page.request.get(path, options)).status(), path).toBe(401);
  }
  expect((await page.request.put(choices, { ...options, data: { preferred: null } })).status()).toBe(401);
  expect((await page.request.post(preferred, { ...options, data: photo.buffer })).status()).toBe(401);
}

export async function emptyAi(page: Page) {
  const connections = await page.request.get(providers);
  expect(connections.status()).toBe(200);
  expect(await connections.json()).toEqual({ providers: [], keeps_keys: false });
  const models = await page.request.get(choices);
  expect(models.status()).toBe(200);
  expect(await models.json()).toEqual({ preferred: null, backup: null });
  expect((await page.request.put(choices, { data: { preferred: null } })).status()).toBe(200);
}

// Use the real standalone reader both before setup and after losing a previously selected provider.
async function missingModel(page: Page, needs: "provider" | "model", prefix: string) {
  const [response] = await Promise.all([
    page.waitForResponse(prefix + preferred),
    page.getByLabel("Choose file").setInputFiles(photo),
  ]);
  expect(response.status()).toBe(409);
  expect(await response.json()).toMatchObject({ code: "no_model" });
  const name = needs === "provider" ? "A provider is needed" : "Choose a model to read this invoice";
  await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
  if (needs === "model") {
    await expect(page.getByRole("alert")).toContainText("Nothing was sent");
    await expect(page.getByRole("main").getByRole("link", { name: "Add a spool" })).toBeVisible();
    await page.getByRole("link", { name: "Choose a model" }).press("Enter");
    await expect(page).toHaveURL(`${prefix}/settings?category=filament`);
    await expect(page.getByRole("heading", { name: "Invoice reading" })).toBeVisible();
    return;
  }
  await expect(page.getByText(/enter a spool by hand/)).toBeVisible();
  await page.getByRole("link", { name: "Connect a provider" }).press("Enter");
  await expect(page).toHaveURL(`${prefix}/settings#ai-providers`);
  const card = page.getByRole("region", { name: "AI providers" });
  await expect(card.getByRole("button", { name: "Add a provider" })).toBeVisible();
}

const local = "http://invoice-reader:11434/v1";

async function connect(admin: Page) {
  const card = admin.getByRole("region", { name: "AI providers" });
  await card.getByRole("button", { name: "Add a provider" }).press("Enter");
  await card.getByRole("button", { name: /^OpenAI-compatible/ }).press("Enter");
  const address = card.getByRole("textbox", { name: "Address" });
  await address.fill(local);
  const categories = admin.getByRole("navigation", { name: "Settings categories" });
  await categories.getByRole("link", { name: "Filament" }).press("Enter");
  await categories.getByRole("link", { name: "General" }).press("Enter");
  await expect(address).toHaveValue(local);
  await card.getByRole("button", { name: "Connect", exact: true }).press("Enter");
  await expect(card).toContainText(/shared local service/i);
  await card.getByRole("button", { name: /Confirm host/ }).press("Enter");
  await expect(card.getByRole("status")).toContainText("Saved after a successful check");
}

async function chooseModels(member: Page, prefix: string) {
  await member.goto(`${prefix}/settings`);
  const card = member.getByRole("region", { name: "AI providers" });
  await card.getByRole("button", { name: /Shared local service/ }).press("Enter");
  await expect(card.getByRole("button", { name: "Done" })).toBeVisible();
  await expect(card.getByRole("button", { name: /Edit connection|Remove provider/ })).toHaveCount(0);
  await member.goto(`${prefix}/filament/invoice`);
  await expect(member.getByText("No model chosen for reading invoices yet.")).toBeVisible();
  await missingModel(member, "model", prefix);
  const invoice = member.getByRole("region", { name: "Invoice reading" });
  await invoice.getByRole("button", { name: "Choose a model" }).press("Enter");
  await invoice.getByRole("button", { name: /^First reader/ }).press("Enter");
  await invoice.getByRole("button", { name: "Add a backup model" }).press("Enter");
  await expect(invoice.getByRole("button", { name: /^First reader/ })).toBeDisabled();
  await invoice.getByRole("button", { name: /^Second reader/ }).press("Enter");
  await expect(invoice.getByRole("button", { name: "Remove backup" })).toBeEnabled();
  await member.reload();
  await expect(invoice.getByRole("button", { name: /^Preferred model/ })).toContainText("First reader");
  await expect(invoice.getByRole("button", { name: /^Backup model/ })).toContainText("Second reader");
  expect(await member.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
}

async function importPhoto(page: Page, prefix: string) {
  const ordered = async () => (await (await page.request.get(`${prefix}/api/filament/spools/on-order`)).json()).spools;
  await page.goto(`${prefix}/filament/invoice`);
  await expect(page.getByText("A model is chosen for reading invoices.")).toBeVisible();
  await page.getByLabel("Choose file").setInputFiles(photo);
  await expect(page.getByRole("heading", { name: "Read with AI · receipt.png" })).toBeVisible();
  await expect(page.getByText(/Read with your backup model.*provider answered with an error/)).toBeVisible();
  await expect(page.getByRole("region", { name: "Order details" })).toContainText("ORDER-493");
  await expect(page.getByRole("article", { name: "Line 01" })).toContainText("USD 19.99");
  await page.getByRole("button", { name: "Choose arrival" }).press("Enter");
  await page.getByRole("button", { name: /^On order/ }).press("Enter");
  expect(await ordered()).toEqual([]);
  await page.getByRole("button", { name: "Import on order" }).press("Enter");
  await expect(page.getByRole("heading", { name: "Waiting for delivery" })).toBeVisible();
  expect(await ordered()).toMatchObject([{ order_number: "ORDER-493", price: 19.99 }]);
}

export async function invoiceFlow(admin: Page, member: Page, prefix = "") {
  await test.step("follow a receipt photo with no provider to General settings", async () => {
    await admin.goto(`${prefix}/filament/invoice`);
    await expect(admin.getByText("No model chosen for reading invoices yet.")).toBeVisible();
    await missingModel(admin, "provider", prefix);
  });
  await test.step("connect a shared reader as Admin and choose personal models on the Member's phone", async () => {
    await connect(admin);
    await chooseModels(member, prefix);
    expect(await (await admin.request.get(prefix + choices)).json()).toEqual({ preferred: null, backup: null });
    await admin.goto(`${prefix}/settings?category=filament`);
    await expect(admin.getByRole("button", { name: "Choose a model" })).toBeEnabled();
    await expect(admin.getByRole("button", { name: "Register a client" })).toBeEnabled();
  });
  await test.step("review the backup reader's purchase and import it on order", () => importPhoto(member, prefix));
  await test.step("remove the shared provider while the Member's file picker is open", async () => {
    await member.goto(`${prefix}/filament/invoice`);
    await expect(member.getByText("A model is chosen for reading invoices.")).toBeVisible();
    await admin.goto(`${prefix}/settings`);
    const card = admin.getByRole("region", { name: "AI providers" });
    await card.getByRole("button", { name: /Shared local service/ }).press("Enter");
    await card.getByRole("button", { name: "Remove provider" }).press("Enter");
    const confirm = admin.getByRole("alertdialog", { name: "Remove OpenAI-compatible?" });
    await confirm.getByRole("button", { name: "Remove provider" }).press("Enter");
    await expect(card.getByText(/No AI provider is connected/)).toBeVisible();
    await missingModel(member, "provider", prefix);
  });
}
