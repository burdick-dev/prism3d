import { execFileSync } from "node:child_process";
import { expect, type Page } from "@playwright/test";

/**
 * The setup code the server printed when it started with no profile (ADR 0004), read from its
 * log the way whoever runs the deployment would.
 */
export function setupCode(): string {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "prism3d-e2e";
  const log = execFileSync("docker", ["logs", `${project}-prism3d-1`], { encoding: "utf8", stdio: "pipe" });
  const codes = [...log.matchAll(/Setup code: ([A-Z0-9-]+)/g)];
  const code = codes.at(-1)?.[1];
  if (!code) throw new Error("The server printed no setup code.");
  return code;
}

/** Sets up the first Admin against the sandbox issuer, without assuming any apps are installed. */
export async function setUpWorkshop(page: Page, code: string) {
  await page.goto("/login");
  await expect(page.getByRole("heading", { name: "Set up this workshop" })).toBeVisible();
  await page.getByRole("textbox", { name: "Setup code" }).fill(code);
  await page.getByRole("textbox", { name: "Your name" }).fill("Ada");
  await page.getByRole("button", { name: "Set up with Sandbox" }).click();
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
}

/** Close a newly provisioned sandbox to anonymous visitors. */
export async function requireWorkshopSignIn(page: Page) {
  await page.goto("/settings");
  const policy = page.getByRole("switch", { name: "Require sign-in" });
  await policy.click();
  await expect(policy).toBeChecked();
}

/** Signs in as Ada through the sandbox issuer, which global setup linked to her, and opens the workshop. */
export async function signIn(page: Page) {
  await page.goto("/login");
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
}
