import type { Page } from "@playwright/test";
import { ownerSandbox } from "./owner-session";

/** Reach only the fixture port that the official runner publishes on loopback. */
export function printerProtocol() {
  const port = Number(process.env["PRISM3D_E2E_MOCKS_PORT"]);
  if (ownerSandbox().owner !== "printers" || !Number.isInteger(port) || port < 1024 || port > 65535) {
    throw new Error("Missing Printers sandbox fixture port");
  }
  return `http://127.0.0.1:${port}`;
}

export async function connectPrinter(page: Page) {
  const connected = page.waitForResponse(
    (response) => response.request().method() === "POST" && new URL(response.url()).pathname === "/api/printers",
  );
  await page.getByRole("button", { name: "Connect" }).click();
  return connected;
}
