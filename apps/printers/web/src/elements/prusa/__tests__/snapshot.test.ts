import { expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { mock } from "node:test";
import { fireEvent } from "@testing-library/dom";
import { api, fixture, member, printer, settle, status, target } from "./fixture";

const IMAGE = { name: "Prusa Connect snapshot" };
const CAPTURED = "2026-11-25T17:58:00Z";

function picture(age = 120, headers: Record<string, string> = {}, image = new Uint8Array([0xff, 0xd8, 0xff, 0xd9])) {
  return new Response(image, {
    headers: {
      "Content-Type": "image/jpeg",
      "X-Prusa-Captured-At": CAPTURED,
      "X-Prusa-Age-Seconds": String(age),
      ...headers,
    },
  });
}

test("a member manually loads, refreshes and closes a private snapshot and focus returns to View snapshot", async () => {
  let age = 120;
  const host = fixture(({ path, body, init }) => {
    expect(path).toBe(`${api}/snapshot`);
    expect(body).toEqual(target);
    expect(init).toMatchObject({ method: "POST", cache: "no-store", credentials: "same-origin", redirect: "error" });
    return picture(age);
  }, member);
  const mounted = host.mount("snapshot");
  const trigger = await mounted.screen.findByRole("button", { name: "View snapshot" });
  expect(host.calls).toEqual([]);
  fireEvent.click(trigger);
  const first = (await mounted.screen.findByRole<HTMLImageElement>("img", IMAGE)).src;
  expect(resolveObjectURL(first)?.type).toBe("image/jpeg");
  expect(mounted.screen.getByText("Captured 2m ago").getAttribute("datetime")).toBe(CAPTURED);
  age = 15;
  await mounted.click("Refresh snapshot");
  const second = (await mounted.screen.findByRole<HTMLImageElement>("img", IMAGE)).src;
  expect(resolveObjectURL(first)).toBeUndefined();
  expect(mounted.screen.getByText("Captured 15s ago").getAttribute("datetime")).toBe(CAPTURED);
  await mounted.click("Close snapshot");
  await settle();
  expect(resolveObjectURL(second)).toBeUndefined();
  expect(mounted.screen.queryByRole("img", IMAGE)).toBeNull();
  expect(host.doc.activeElement).toBe(trigger);
});

test("the displayed age becomes stale after five minutes without another photo request", async () => {
  mock.timers.enable({ apis: ["Date", "setInterval"], now: new Date("2026-11-25T18:00:00Z") });
  const host = fixture(() => picture(299));
  const mounted = host.mount("snapshot");
  try {
    await mounted.click("View snapshot");
    const image = await mounted.screen.findByRole("img", IMAGE);
    expect(mounted.screen.queryByText("Stale")).toBeNull();
    mock.timers.tick(1_000);
    expect((await mounted.screen.findByText("Stale")).textContent).toBe("Stale");
    expect(mounted.screen.getByRole("img", IMAGE)).toBe(image);
    expect(host.calls).toHaveLength(1);
  } finally {
    mounted.view.remove();
    mock.timers.reset();
  }
});

test.each([
  [401, "access"],
  [403, "access"],
  [409, "busy"],
  [429, "throttled"],
  [502, "unavailable"],
] as const)("a snapshot refused with %d revokes the prior URL and can only retry on a click", async (code, failure) => {
  let answer = () => picture();
  const host = fixture(() => answer());
  const mounted = host.mount("snapshot");
  await mounted.click("View snapshot");
  const url = (await mounted.screen.findByRole<HTMLImageElement>("img", IMAGE)).src;
  answer = () => Response.json({ message: "provider detail" }, { status: code });
  await mounted.click("Refresh snapshot");
  expect((await mounted.screen.findByRole("alert")).getAttribute("data-error")).toBe(failure);
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(mounted.screen.queryByText("provider detail")).toBeNull();
  expect(mounted.screen.queryByRole("img", IMAGE)).toBeNull();
  answer = () => picture(0);
  await mounted.click("Retry snapshot");
  await mounted.screen.findByRole("img", IMAGE);
  expect(mounted.screen.queryByRole("alert")).toBeNull();
});

test.each([
  () => Promise.reject(new Error("fixture transport error")),
  () => picture(0, { "Content-Type": "text/html" }),
  () => picture(0, { "X-Prusa-Captured-At": "unknown" }),
  () => picture(0, { "X-Prusa-Age-Seconds": "-3" }),
  () => picture(0, { "X-Prusa-Age-Seconds": "" }),
  () => picture(0, {}, new Uint8Array()),
])("a failed or malformed photo never creates a broken image", async (answer) => {
  const mounted = fixture(answer).mount("snapshot");
  await mounted.click("View snapshot");
  expect((await mounted.screen.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(mounted.screen.queryByRole("img", IMAGE)).toBeNull();
});

test("a browser image error revokes the URL and leaves a retry", async () => {
  const mounted = fixture(() => picture()).mount("snapshot");
  await mounted.click("View snapshot");
  const image = await mounted.screen.findByRole<HTMLImageElement>("img", IMAGE);
  const url = image.src;
  fireEvent.error(image);
  expect((await mounted.screen.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(mounted.screen.getByRole("button", { name: "Retry snapshot" })).not.toBeNull();
});

test.each(["close", "disconnect", "pagehide", "session"] as const)(
  "%s aborts a pending snapshot and ignores a late reply",
  async (stop) => {
    const pending = Promise.withResolvers<Response>();
    const started = Promise.withResolvers<RequestInit>();
    const host = fixture(({ init }) => {
      started.resolve(init);
      return pending.promise;
    });
    const mounted = host.mount("snapshot");
    await mounted.click("View snapshot");
    const { signal } = await started.promise;
    expect(mounted.screen.getByRole<HTMLButtonElement>("button", { name: "Loading snapshot…" }).disabled).toBe(true);
    expect(signal?.aborted).toBe(false);
    if (stop === "close") await mounted.click("Close snapshot");
    if (stop === "disconnect") mounted.view.remove();
    if (stop === "pagehide") host.window.dispatchEvent(new Event("pagehide"));
    if (stop === "session") host.runtime.setSession({ ...member, epoch: 2 });
    await settle();
    expect(signal?.aborted).toBe(true);
    pending.resolve(picture(1));
    await settle();
    expect(mounted.screen.queryByRole("img", IMAGE)).toBeNull();
    expect(mounted.screen.queryByRole("alert")).toBeNull();
  },
);

test.each([
  { id: "another-printer" },
  { account_id: "another-account" },
  { revision: "another-revision" },
  { cloud_snapshots: false },
])("replacing private photo inputs discards the old image and object URL", async (change) => {
  const mounted = fixture(() => picture()).mount("snapshot");
  await mounted.click("View snapshot");
  const url = (await mounted.screen.findByRole<HTMLImageElement>("img", IMAGE)).src;
  mounted.view.snapshot = { ...printer, ...change };
  await mounted.view.updateComplete;
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(mounted.screen.queryByRole("img", IMAGE)).toBeNull();
  expect(!!mounted.screen.queryByRole("button", { name: "View snapshot" })).toBe(change.cloud_snapshots !== false);
});

test("unspecified consent and guest access offer no private picture action", async () => {
  const { cloud_snapshots: _, ...withoutConsent } = printer;
  const noConsent = fixture().mount("snapshot", withoutConsent);
  const guest = fixture(() => status(500), { epoch: 1, access: { role: "guest" } }).mount("snapshot");
  await Promise.all([noConsent.view.updateComplete, guest.view.updateComplete]);
  expect(noConsent.screen.queryByRole("button")).toBeNull();
  expect(guest.screen.queryByRole("button")).toBeNull();
});
