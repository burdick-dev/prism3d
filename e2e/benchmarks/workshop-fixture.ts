import { execFileSync } from "node:child_process";
import { type APIRequestContext, expect, type Page } from "@playwright/test";
import { required } from "../required";
import { setupCode } from "../sign-in";

export const FLEET_SIZE = 24;
export const FIRST_PRINTER = "Benchmark printer 01";
export const SPOOL_COLOR = "Fixture blue";
const SPOOL_BATCH = 12;
const PRINTERS = "/api/printers";
const SPOOLS = "/api/filament/spools";

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("Expected a workshop record");
  // The caller still narrows the fields it consumes.
  return value as Record<string, unknown>;
}

function records(value: unknown) {
  if (!Array.isArray(value)) throw new Error("Expected a list of workshop records");
  return value.map(record);
}

function text(value: unknown) {
  if (typeof value !== "string" || !value) throw new Error("Expected a nonempty workshop identifier");
  return value;
}

/** Verify this browser can only seed the named, newly created local Compose project. */
export async function enrollWorkshop(page: Page, baseURL: string) {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  if (!/^prism3d-(552|556)-[a-z0-9-]+$/.test(project)) {
    throw new Error("Name the disposable project prism3d-552-<run> or prism3d-556-<run>.");
  }
  const code = process.env["WORKSHOP_BENCH_SETUP_CODE"] ?? localSetupCode(project, baseURL);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  await page.goto("/login");
  await expect(page.getByRole("heading", { name: "Set up this workshop" })).toBeVisible();
  await page.getByRole("textbox", { name: "Your name" }).fill("Benchmark Admin");
  const submit = page.getByRole("button", { name: "Set up with a passkey" });
  // Keep the one-time setup code out of locator diagnostics and later DOM snapshots.
  await submit.evaluate((button: HTMLButtonElement, value) => {
    const field = button.form?.elements.namedItem("code");
    if (!(field instanceof HTMLInputElement)) throw new Error("Missing setup code field");
    field.value = value;
    try {
      button.click();
    } finally {
      field.value = "";
    }
  }, code);
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  expect((await page.request.post("/api/sign-in-policy", { data: { required: true } })).status()).toBe(204);
}

function localSetupCode(project: string, baseURL: string) {
  const binding = execFileSync("docker", ["port", `${project}-proxy-1`, "8080/tcp"], { encoding: "utf8" });
  expect(binding.trim()).toBe(`127.0.0.1:${new URL(baseURL).port}`);
  return setupCode();
}

async function createPrinters(api: APIRequestContext) {
  const ids: string[] = [];
  for (let number = 1; number <= FLEET_SIZE; number++) {
    const created = await api.post(PRINTERS, {
      data: {
        name: `Benchmark printer ${String(number).padStart(2, "0")}`,
        address: "127.0.0.1:9090",
        token: "sandbox-token",
        model: "snapmaker-u1",
      },
    });
    expect(created.status(), `create printer ${number}: ${await created.text()}`).toBe(201);
    ids.push(text(record(await created.json())["id"]));
  }
  return ids;
}

async function createSpools(api: APIRequestContext) {
  const codes: string[] = [];
  for (let createdCount = 0; createdCount < FLEET_SIZE; createdCount += SPOOL_BATCH) {
    const count = Math.min(SPOOL_BATCH, FLEET_SIZE - createdCount);
    const created = await api.post(SPOOLS, {
      data: {
        custom: {
          from: null,
          values: {
            brand: "Benchmark Plastics",
            "filament.name": "Fixture PLA",
            "filament.material": "PLA",
            "color.name": SPOOL_COLOR,
            "color.hex": "#3456A8",
          },
        },
        count,
        starting_weight_grams: 1000,
        bought_as: "spool",
        size: { weight: 1000, diameter: 1.75, refill: false },
      },
    });
    expect(created.status(), `create benchmark spools: ${await created.text()}`).toBe(201);
    codes.push(...records(record(await created.json())["spools"]).map((spool) => text(spool["code"])));
  }
  expect(codes).toHaveLength(FLEET_SIZE);
  return codes;
}

async function assignSpool(api: APIRequestContext, printer: string, code: string) {
  const params = { printer, holder: "external:1" };
  await expect(async () => {
    const slot = await api.get("/api/filament/printer-slot", { params });
    expect(slot.status()).toBe(200);
    const answer = record(await slot.json());
    expect(answer["place"], "the fixture reported its first external holder").not.toBeNull();
    const place = text(record(answer["place"])["code"]);
    const assigned = await api.put(`${SPOOLS}/${code}/place`, { data: { place } });
    expect(assigned.ok(), `assign ${code}: ${await assigned.text()}`).toBe(true);
  }).toPass({ timeout: 10_000 });
}

export async function printerList(api: APIRequestContext) {
  const printers = await api.get(PRINTERS);
  expect(printers.status()).toBe(200);
  return records(await printers.json());
}

/** Seed real workshop/Filament storage. Only Moonraker is the repository's existing MSW fixture. */
export async function seedWorkshop(api: APIRequestContext) {
  expect(await printerList(api), "only seed a fresh benchmark database").toEqual([]);
  const shelf = await api.get(SPOOLS);
  expect(shelf.status()).toBe(200);
  expect(record(record(await shelf.json())["counts"])["spools"]).toBe(0);
  const ids = await createPrinters(api);
  const codes = await createSpools(api);
  for (const [index, id] of ids.entries()) await assignSpool(api, id, required(codes[index], "one spool per printer"));
  await expect
    .poll(async () => (await printerList(api)).filter((printer) => printer["job_progress"] === 0.4).length)
    .toBe(FLEET_SIZE);
}
