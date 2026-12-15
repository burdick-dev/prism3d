import { execFileSync } from "node:child_process";
import { expect, type Page } from "@playwright/test";

/**
 * The setup code the server printed when it started with no profile (ADR 0004), read from its
 * log the way whoever runs the deployment would.
 */
export function setupCode(): string {
  const project = process.env.COMPOSE_PROJECT_NAME ?? "prism3d-e2e";
  const log = execFileSync("docker", ["logs", `${project}-prism3d-1`], { encoding: "utf8", stdio: "pipe" });
  const codes = [...log.matchAll(/Setup code: ([A-Z0-9-]+)/g)];
  const code = codes.at(-1)?.[1];
  if (!code) throw new Error("The server printed no setup code.");
  return code;
}

/** Turns on Require sign-in if it is off, signs in through the sandbox issuer, and opens the workshop. */
export async function signIn(page: Page) {
  await page.goto("/settings");
  await expect(page.getByText("Sandbox", { exact: true })).toBeVisible();
  const requireSignIn = page.getByRole("switch", { name: "Require sign-in" });
  if (!(await requireSignIn.isChecked())) {
    await requireSignIn.click();
    await expect(requireSignIn).toBeChecked();
  }
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
}
