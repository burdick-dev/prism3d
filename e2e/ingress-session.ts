import { type APIRequestContext, expect, type Page } from "@playwright/test";
import { absentSensorRoute } from "./place-sensors";

export const permissions = "/api/session/permissions";
const origin = "http://localhost:18081";

export async function session(request: APIRequestContext, role: "member" | "admin") {
  const opened = await request.post(`${origin}/fixture/${role}`, { maxRedirects: 0 });
  expect(opened.status()).toBe(200);
  const { key, id } = await opened.json();
  const prefix = "/api/hassio_ingress/fixture-491";

  async function api(path: string, status: number, options?: Parameters<APIRequestContext["fetch"]>[1]) {
    const response = await request.fetch(origin + prefix + path, { ...options, maxRedirects: 0 });
    expect(response.status(), path).toBe(status);
    expect(response.headers()["set-cookie"], path).toBeUndefined();
    return response;
  }

  async function change(action: "demote" | "refresh" | "disable" | "expire") {
    const changed = await request.post(`${origin}/fixture/${action}/${key}`, { maxRedirects: 0 });
    expect(changed.status()).toBe(204);
  }

  const access = await (await api(permissions, 200)).json();
  expect(access).toMatchObject({ role, profile: expect.any(String) });
  return { prefix, id, profile: access.profile, api, change };
}

export type Session = Awaited<ReturnType<typeof session>>;

// Include assets, redirects and the change stream, not just navigation links.
export async function guardIngress(page: Page, { prefix }: Session) {
  const unexpected: string[] = [];
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.slice(prefix.length);
    const absent =
      /^\/(login|logout|api\/(people|sign-in|printers|printer-models|projects|connected-accounts|prusa|filament\/(ai|trusted-proxies|tailscale|printer-slot|rfid-tags)))\b/;
    if (
      url.origin !== origin ||
      !url.pathname.startsWith(`${prefix}/`) ||
      absent.test(path) ||
      absentSensorRoute(path, true)
    ) {
      unexpected.push(url.pathname);
      return route.abort();
    }
    return route.continue();
  });
  return async () => {
    expect(unexpected).toEqual([]);
    expect((await page.context().cookies()).map(({ name }) => name)).toEqual(["ingress_session"]);
  };
}
