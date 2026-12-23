import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

// The Spoolman-compatible API has no sign-in and admits only the addresses on its allowlist
// (ADR 0014). The proxy reports the address a request came from in its own header, so a caller
// can't claim another address, and a browser is refused whatever its address.
test("the proxy reports the caller's own address, not one the caller claims", async ({ page, playwright, baseURL }) => {
  await signIn(page);
  const added = await page.request.post("/api/filament/spoolman/addresses", {
    data: { network: "198.51.100.42", name: `Claimed ${Date.now()}` },
  });
  expect(added.status()).toBe(201);
  const entry = await added.json();

  const printer = await playwright.request.newContext({ ...(baseURL === undefined ? {} : { baseURL }) });
  const claimed = await printer.get("/spoolman/api/v1/spool", {
    headers: { "X-Prism3D-Client-Address": "198.51.100.42", "X-Forwarded-For": "198.51.100.42" },
  });
  expect(claimed.status()).toBe(403);
  expect(await claimed.json()).toEqual({ message: "This address may not use the Spoolman-compatible API." });

  expect((await page.request.delete(`/api/filament/spoolman/addresses/${entry.id}`)).status()).toBe(204);
});

test("an address added in Settings is listed with the server address, and removed there", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings?category=filament");
  const section = page.getByRole("region", { name: "Spoolman-compatible API" });
  await section.getByRole("button", { name: "Add an address" }).click();
  const name = `Bench printer ${Date.now()}`;
  await section.getByRole("textbox", { name: "Address" }).fill("203.0.113.7");
  await section.getByRole("textbox", { name: "What it is" }).fill(name);
  await section.getByRole("button", { name: "Add", exact: true }).click();

  await expect(section.getByText("203.0.113.7")).toBeVisible();
  await expect(section.getByText(/\/spoolman$/)).toBeVisible();
  await section.getByRole("button", { name: `Remove ${name}` }).click();
  await page
    .getByRole("alertdialog", { name: `Remove ${name}?` })
    .getByRole("button", { name: "Remove" })
    .click();
  await expect(section.getByRole("button", { name: `Remove ${name}` })).toHaveCount(0);
});

// A trusted proxy is believed about who it forwards for (ADR 0025). Settings shows the address this
// page's own request came from, so the proxy in front can be recognised and trusted.
test("a trusted proxy is added in Settings beside the address this request came from, and removed there", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/settings");
  const section = page.getByRole("region", { name: "Trusted proxies" });
  await expect(section.getByText(/^This request came from /)).toBeVisible();
  await section.getByRole("button", { name: "Add a proxy" }).click();
  const name = `NAS proxy ${Date.now()}`;
  await section.getByRole("textbox", { name: "Address" }).fill("192.0.2.77");
  await section.getByRole("textbox", { name: "What it is" }).fill(name);
  await section.getByRole("button", { name: "Add", exact: true }).click();

  await expect(section.getByText("192.0.2.77")).toBeVisible();
  await section.getByRole("button", { name: `Remove ${name}` }).click();
  await page
    .getByRole("alertdialog", { name: `Stop trusting ${name}?` })
    .getByRole("button", { name: "Stop trusting" })
    .click();
  await expect(section.getByRole("button", { name: `Remove ${name}` })).toHaveCount(0);
});

// Without a Tailscale token nothing asks Tailscale's API, and the allowlist takes addresses typed in
// (ADR 0025).
test("without a Tailscale token, Settings offers to add one and the allowlist has no tailnet to pick from", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/settings");
  const tailscale = page.getByRole("region", { name: "Tailscale" });
  await expect(tailscale.getByRole("button", { name: "Add a token" })).toBeVisible();
  await tailscale.getByRole("button", { name: "Add a token" }).click();
  await tailscale.getByRole("button", { name: "Save" }).click();
  await expect(tailscale.getByRole("alert")).toHaveAttribute("data-error", "no_credential");
  await page.getByRole("navigation", { name: "Settings categories" }).getByRole("link", { name: "Filament" }).click();
  const spoolman = page.getByRole("region", { name: "Spoolman-compatible API" });
  await expect(spoolman).toBeVisible();
  await expect(spoolman.getByRole("button", { name: "Add from tailnet" })).toHaveCount(0);
});
