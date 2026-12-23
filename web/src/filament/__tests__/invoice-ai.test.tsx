// Add from invoice with the person's own models (#361, ADR 0026, ADR 0027): a file no parser reads
// goes to the host, which asks the preferred model and, only when it fails, the backup. The import
// never names a model or a provider. The answers are invented.
import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { Sent } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { choose, open, REVIEW, review } from "./invoice-fixtures";

const READ = "POST /api/ai/invoices/read";
const FOUND = "POST /api/filament/invoices/review/found";
const CHOICES = "GET /api/ai/models/invoice";

const noParser = { status: 422, body: { error: "needs AI", code: "no_parser", kind: "image" } };
const found = { purchase: true, seller: "Polymaker", lines: [] };
const aiReview = { ...review, vendor: null };
const photo = () => new File(["photo"], "receipt.jpg", { type: "image/jpeg" });

type Reply = { status?: number; body?: unknown };
type Routes = NonNullable<Parameters<typeof open>[0]>;

/** The models' answers by role. */
function models(preferred: Reply, backup: Reply = { status: 409, body: { code: "no_model" } }) {
  return (sent: Sent) => (sent.query === "?model=backup" ? backup : preferred);
}

const failed = (code: string, error: string, backup = false) => ({ status: 502, body: { code, error, backup } });

async function readPhoto(read: Routes[string], routes: Routes = {}) {
  const opened = await open({ [REVIEW]: noParser, [READ]: read, [FOUND]: { body: aiReview }, ...routes });
  await choose(opened.user, photo());
  return opened;
}

test("the upload says whether a model is chosen, never which, and links to Invoice reading", async () => {
  await open({ [CHOICES]: { body: { preferred: null, backup: null } } });
  const how = screen.getByRole("region", { name: "How it’s read" });
  expect(await within(how).findByText("No model chosen for reading invoices yet.")).toBeTruthy();
  expect(within(how).getByRole("link", { name: "Choose a model" }).getAttribute("href")).toBe(
    "/settings?category=filament",
  );
  expect(screen.getByText(/once you choose a model in Settings → Filament/)).toBeTruthy();
});

test("with a model chosen, the upload says so and the model's id is absent", async () => {
  const chosen = { kind: "anthropic", address: null, shared: false, model: "claude-x", provider: "p" };
  await open({ [CHOICES]: { body: { preferred: chosen, backup: null } } });
  const how = screen.getByRole("region", { name: "How it’s read" });
  expect(await within(how).findByText("A model is chosen for reading invoices.")).toBeTruthy();
  expect(within(how).getByRole("link", { name: "Invoice reading settings" })).toBeTruthy();
  expect(screen.getByText(/using the models you chose in Settings → Filament/)).toBeTruthy();
  expect(document.body.textContent).not.toContain("claude-x"); // allow-text-assert: proves the chosen model's id is absent
});

test("a photo no parser reads is read by the preferred model and reviewed as read with AI", async () => {
  const { api } = await readPhoto(models({ body: { found } }));

  expect(await screen.findByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Read with AI · receipt.jpg" })).toBeTruthy();
  const [sent] = firstItems(api.sent("POST", "/api/ai/invoices/read"), 1);
  expect(sent.query).toBe("?model=preferred");
  expect(sent.headers.get("content-type")).toBe("application/octet-stream");
  expect(sent.body).toBeInstanceOf(File);
  expect(nth(api.sent("POST", "/api/filament/invoices/review/found"), 0).body).toEqual(found);
  expect(screen.queryByText(/backup model/)).toBeNull();
});

test("while the preferred model reads, the page says AI is reading and Stop reading lets the file go", async () => {
  let answer: (reply: Reply) => void = () => {};
  const { user } = await readPhoto(() => new Promise((resolve) => (answer = resolve)));

  expect(await screen.findByRole("heading", { level: 1, name: "Reading your invoice" })).toBeTruthy();
  expect(screen.getByText("Receipt photo · receipt.jpg")).toBeTruthy();
  expect(screen.getByRole("progressbar", { name: "Reading with AI" }).getAttribute("aria-valuenow")).toBeNull();
  expect(screen.getByRole("status").textContent).toBe(
    "Reading your invoice with AI. This can take a minute or two. No spools are saved while it reads.",
  );
  await user.click(screen.getByRole("button", { name: "Stop reading" }));
  answer({ body: { found } });

  expect(await screen.findByRole("group", { name: "Invoice file" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Review purchase" })).toBeNull();
});

test("when the preferred model fails, the backup reads it and the review says why", async () => {
  let answer: (reply: Reply) => void = () => {};
  let fail: (reply: Reply) => void = () => {};
  const backup = new Promise<Reply>((resolve) => (answer = resolve));
  const preferred = new Promise<Reply>((resolve) => (fail = resolve));
  const { api } = await readPhoto((sent: Sent) => (sent.query === "?model=backup" ? backup : preferred));
  const mark = await screen.findByRole("progressbar", { name: "Reading with AI" });
  fail(failed("timeout", "The provider did not answer in time.", true));

  expect(
    await screen.findByText(
      "Your preferred model did not answer in time, so your backup model is reading this file. This can take a minute or two. No spools are saved while it reads.",
    ),
  ).toBeTruthy();
  // The same mark runs on: the backup taking over does not start it again.
  expect(screen.getByRole("progressbar", { name: "Reading with AI" })).toBe(mark);
  answer({ body: { found } });

  expect(await screen.findByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  expect(
    screen.getByText("Read with your backup model. Your preferred model failed: The provider did not answer in time."),
  ).toBeTruthy();
  expect(api.sent("POST", "/api/ai/invoices/read").map((sent) => sent.query)).toEqual([
    "?model=preferred",
    "?model=backup",
  ]);
});

test("when both models fail, each reason is shown and another model is chosen in Settings", async () => {
  await readPhoto(
    models(
      failed("timeout", "The provider did not answer in time.", true),
      failed("file_refused", "The model could not read this file."),
    ),
  );

  expect(await screen.findByRole("heading", { level: 1, name: "Neither model could read this invoice" })).toBeTruthy();
  expect(screen.getByText("Preferred and backup models")).toBeTruthy();
  const alert = screen.getByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("timeout file_refused");
  expect(within(alert).getByText("The provider did not answer in time.")).toBeTruthy();
  expect(within(alert).getByText("The model could not read this file.")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Choose another model" }).getAttribute("href")).toBe(
    "/settings?category=filament",
  );
  expect(screen.getByRole("link", { name: "Cancel import" })).toBeTruthy();
});

test("a backup removed while the preferred model read still shows why the preferred model failed", async () => {
  await readPhoto(models(failed("timeout", "The provider did not answer in time.", true)));

  expect(await screen.findByRole("heading", { level: 1, name: "This invoice could not be read" })).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("timeout");
  expect(screen.queryByText("No model chosen")).toBeNull();
});

test("a model that takes no images says to choose another", async () => {
  await readPhoto(models(failed("file_refused", "The model could not read this file.")));

  expect(await screen.findByRole("heading", { level: 1, name: "This model could not read the photo" })).toBeTruthy();
  expect(screen.getByText("Preferred model · No backup")).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("file_refused");
  expect(screen.getByRole("region", { name: "Why this happened" })).toBeTruthy();
});

test("a refused key is fixed in Settings → General, and another file can be chosen", async () => {
  const { user } = await readPhoto(models(failed("key_refused", "The provider refused this key.")));

  expect(await screen.findByRole("heading", { level: 1, name: "This invoice could not be read" })).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toBe(
    "Your provider refused the saved key, so this file could not be read. Nothing was imported, and the file was not sent anywhere else.",
  );
  expect(screen.getByRole("link", { name: "Manage provider" }).getAttribute("href")).toBe("/settings#ai-providers");
  await user.click(screen.getByRole("button", { name: "Choose another file" }));
  expect(await screen.findByRole("group", { name: "Invoice file" })).toBeTruthy();
});

test("a sign-in ChatGPT no longer accepts says so in its own words", async () => {
  await readPhoto(models(failed("sign_in_again", "ChatGPT no longer accepts this sign-in. Sign in again.")));

  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("sign_in_again");
  expect(
    within(screen.getByRole("alert")).getByText("ChatGPT no longer accepts this sign-in. Sign in again."),
  ).toBeTruthy();
  expect(screen.getByRole("link", { name: "Manage provider" })).toBeTruthy();
});

test("an unreachable provider can be tried again with the same file", async () => {
  let tries = 0;
  const { user, api } = await readPhoto(() =>
    ++tries === 1 ? failed("unreachable", "Prism3D could not reach this address.") : { body: { found } },
  );

  expect(await screen.findByRole("heading", { level: 1, name: "This invoice could not be read" })).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unreachable");
  expect(screen.getByRole("link", { name: "Choose another model" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Try again" }));

  expect(await screen.findByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  expect(api.sent("POST", "/api/ai/invoices/read")).toHaveLength(2);
  expect(api.sent("POST", "/api/filament/invoices/review")).toHaveLength(1);
});

test("leaving for Settings discards the file even if Back restores the invoice page", async () => {
  const { api } = await readPhoto(models(failed("unreachable", "Could not connect.")));
  await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByRole("link", { name: "Choose another model" }).getAttribute("href")).toBe(
    "/settings?category=filament",
  );
  fireEvent(window, new Event("pagehide"));
  fireEvent(window, new Event("pageshow"));
  await screen.findByRole("group", { name: "Invoice file" });
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(api.sent("POST", "/api/ai/invoices/read")).toHaveLength(1);
});

test("another failure is said in the provider's words, with Try again", async () => {
  await readPhoto(models(failed("usage_limit", "Your ChatGPT plan's usage limit for Prism3D is reached.")));

  expect(await screen.findByRole("button", { name: "Try again" })).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("usage_limit");
  expect(
    within(screen.getByRole("alert")).getByText("Your ChatGPT plan's usage limit for Prism3D is reached."),
  ).toBeTruthy();
});

test("with no model chosen, nothing is sent and a model is chosen in Settings", async () => {
  await readPhoto(models({ status: 409, body: { code: "no_model", error: "Choose a model." } }), {
    "GET /api/ai/providers": { body: { providers: [{ id: "p" }], keeps_keys: true } },
  });

  expect(await screen.findByRole("heading", { level: 1, name: "Choose a model to read this invoice" })).toBeTruthy();
  expect(screen.getByText("No model chosen")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Choose a model" }).getAttribute("href")).toBe("/settings?category=filament");
  expect(screen.getByRole("link", { name: "Add a spool" })).toBeTruthy();
});

test("a file with no purchase or no items is not read again by the backup", async () => {
  const { api } = await readPhoto(models({ status: 422, body: { code: "no_purchase" } }, { body: { found } }));

  expect(await screen.findByRole("heading", { level: 1, name: "Nothing to import" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "No purchase found" })).toBeTruthy();
  expect(screen.getByText("Read with AI")).toBeTruthy();
  expect(api.sent("POST", "/api/ai/invoices/read")).toHaveLength(1);
});

test("an order with no item lines offers to add the spools by hand", async () => {
  await readPhoto(models({ status: 422, body: { code: "no_items" } }));

  expect(await screen.findByRole("heading", { name: "No items found" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Add a spool" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Cancel import" })).toBeTruthy();
});

test("a file the reader refuses is a problem with the file", async () => {
  await readPhoto(models({ status: 422, body: { code: "too_large", error: "Too large." } }));

  expect(await screen.findByRole("heading", { name: "File exceeds the upload limit" })).toBeTruthy();
});

test("a reader that gives no answer leaves the file unread", async () => {
  await readPhoto(models({ status: 500 }));

  expect(await screen.findByRole("heading", { name: "The file wasn’t read" })).toBeTruthy();
});

test("a review the filament service does not give is a problem too", async () => {
  await readPhoto(models({ body: { found } }), { [FOUND]: { status: 500 } });

  expect(await screen.findByRole("heading", { name: "The file wasn’t read" })).toBeTruthy();
});

test("a PDF a model does not take is named as a file, not a photo", async () => {
  const opened = await open({
    [REVIEW]: { status: 422, body: { error: "needs AI", code: "no_parser", kind: "pdf" } },
    [READ]: models(failed("file_refused", "The model could not read this file.")),
  });
  await choose(opened.user);

  expect(await screen.findByRole("heading", { level: 1, name: "This model could not read the file" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Invoice PDF" })).toBeTruthy();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("file_refused");
});

test("when Prism3D does not answer at all, the file wasn't read", async () => {
  await readPhoto(() => Promise.reject(new TypeError("offline")));

  expect(await screen.findByRole("heading", { name: "The file wasn’t read" })).toBeTruthy();
});

test("a signed-out reader is sent to sign in and back", async () => {
  const { api } = await readPhoto(models({ status: 401 }));

  await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Ffilament%2Finvoice"]));
});
