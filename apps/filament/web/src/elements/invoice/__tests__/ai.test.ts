import { expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import { review } from "../../../invoice/__tests__/samples";
import {
  button,
  CHOICES,
  choose,
  FOUND,
  open,
  PROVIDERS,
  pageTitle,
  panel,
  photo,
  READ_AI,
  REVIEW,
  type Routes,
} from "./fixture";

const noParser = { status: 422, body: { error: "needs AI", code: "no_parser", kind: "image" } };
const found = { purchase: true, seller: "Polymaker", lines: [] };
const aiReview = { ...review, vendor: null };
const noModel = { status: 409, body: { code: "no_model" } };
const foundReply = { body: { found } };
const failure = (code: string, backup = false) => ({
  status: 502,
  body: { code, error: "invented provider error", backup },
});
type Reply = { status?: number; body?: unknown };

async function readPhoto(read: Routes[string], routes: Routes = {}) {
  const opened = await open({ [REVIEW]: noParser, [READ_AI]: read, [FOUND]: { body: aiReview }, ...routes });
  await choose(opened.user, photo());
  return opened;
}

test("before upload the reader tells whether an invoice model is chosen without naming it", async () => {
  const chosen = { kind: "anthropic", address: null, shared: false, model: "not-shown", provider: "invented" };
  await open({ [CHOICES]: { body: { preferred: chosen, backup: null } } });
  const how = panel("How it’s read");
  const settings = await within(how).findByRole("link", { name: "Invoice reading settings" });
  expect(settings.getAttribute("href")).toBe("/settings?category=filament");
  // This assertion is specifically that the model ID is absent from the output.
  expect(screen.queryByText(chosen.model, { exact: false })).toBeNull();
});

test("a photo the parser cannot read goes to the preferred model and its extracted data is then reviewed", async () => {
  const { api } = await readPhoto(foundReply);
  await pageTitle("Review purchase");
  expect(screen.getByRole("heading", { name: "Read with AI · receipt.jpg" }).tagName).toBe("H2");
  const sent = api.sent("POST", "/api/ai/invoices/read")[0];
  expect(sent?.query).toBe("?model=preferred");
  expect(sent?.headers.get("content-type")).toBe("application/octet-stream");
  expect(sent?.body).toBeInstanceOf(File);
  expect(api.sent("POST", "/api/filament/invoices/review/found")[0]?.body).toEqual(found);
  expect(screen.queryByRole("note", { name: "Backup model reading" })).toBeNull();
});

test("stopping the AI reader discards the file and does not review a late finding", async () => {
  const pending = Promise.withResolvers<Reply>();
  const started = Promise.withResolvers<void>();
  const { user, api } = await readPhoto(() => {
    started.resolve();
    return pending.promise;
  });
  await started.promise;
  expect(screen.getByRole("progressbar", { name: "Reading with AI" }).getAttribute("aria-valuenow")).toBeNull();
  await user.click(button("Stop reading"));
  pending.resolve(foundReply);
  await pageTitle("Add from invoice");
  expect(api.sent("POST", "/api/filament/invoices/review/found")).toEqual([]);
});

test("a failed preferred model starts the backup, then reviews the backup result", async () => {
  const { api } = await readPhoto(({ query }) => (query === "?model=backup" ? foundReply : failure("timeout", true)));
  await pageTitle("Review purchase");
  expect(api.sent("POST", "/api/ai/invoices/read").map(({ query }) => query)).toEqual([
    "?model=preferred",
    "?model=backup",
  ]);
  expect(api.sent("POST", "/api/filament/invoices/review/found")[0]?.body).toEqual(found);
  expect(screen.getByRole("note", { name: "Backup model reading" }).tagName).toBe("P");
});

test("if both models fail, the notice identifies both failure codes", async () => {
  await readPhoto(({ query }) => (query === "?model=backup" ? failure("file_refused") : failure("unreachable", true)));
  await pageTitle("Neither model could read this invoice");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unreachable file_refused");
  expect(screen.getByRole("link", { name: "Choose another model" }).getAttribute("href")).toBe(
    "/settings?category=filament",
  );
});

test("a removed backup does not replace the preferred model's failure", async () => {
  await readPhoto(({ query }) => (query === "?model=backup" ? noModel : failure("unreachable", true)));
  await pageTitle("This invoice could not be read");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unreachable");
  expect(button("Try again").disabled).toBe(false);
});

test.each(["key_refused", "sign_in_again", "plan_not_shared", "no_settings_key"])(
  "%s sends the person to the provider instead of retrying the invoice",
  async (code) => {
    await readPhoto(failure(code));
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(code);
    expect(screen.getByRole("link", { name: "Manage provider" }).getAttribute("href")).toBe("/settings#ai-providers");
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  },
);

test("an unreachable provider can retry the same photo, without uploading it to the parser again", async () => {
  let ready = false;
  const { api, user } = await readPhoto(() => (ready ? foundReply : failure("unreachable")));
  await pageTitle("This invoice could not be read");
  ready = true;
  await user.click(button("Try again"));
  await pageTitle("Review purchase");
  const requests = api.sent("POST", "/api/ai/invoices/read");
  expect(requests[0]?.body).toBe(requests[1]?.body);
  expect(api.sent("POST", "/api/filament/invoices/review")).toHaveLength(1);
});

test("leaving for Settings discards the retry file even when Back restores the document", async () => {
  await readPhoto(failure("usage_limit"));
  await pageTitle("This invoice could not be read");
  window.dispatchEvent(new Event("pagehide"));
  window.dispatchEvent(new Event("pageshow"));
  await pageTitle("Add from invoice");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

test("a missing model with no available providers offers to connect one", async () => {
  await readPhoto(noModel);
  await pageTitle("A provider is needed");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("no_provider");
  expect(screen.getByRole("link", { name: "Connect a provider" }).getAttribute("href")).toBe("/settings#ai-providers");
});

test("a missing choice with a provider already available offers invoice model settings", async () => {
  const own = { id: "p", kind: "anthropic", address: null, shared: false, updated_at: "2026-01-01T00:00:00Z" };
  await readPhoto(noModel, { [PROVIDERS]: { body: { providers: [own], keeps_keys: true } } });
  await pageTitle("Choose a model to read this invoice");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("no_model");
  expect(screen.getByRole("link", { name: "Choose a model" }).getAttribute("href")).toBe("/settings?category=filament");
});

test.each(["no_purchase", "no_items"])("an AI reading with %s does not ask the backup", async (code) => {
  const { api } = await readPhoto(({ query }) =>
    query === "?model=backup" ? foundReply : { status: 422, body: { code } },
  );
  await pageTitle("Nothing to import");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe(code);
  expect(api.sent("POST", "/api/ai/invoices/read").map(({ query }) => query)).toEqual(["?model=preferred"]);
  expect(screen.queryByRole("link", { name: "Add a spool" })?.getAttribute("href") ?? null).toBe(
    code === "no_items" ? "/filament/catalog" : null,
  );
});

test("an invoice refused because of its format offers another file, not another provider", async () => {
  await readPhoto({ status: 422, body: { code: "not_supported", error: "invented refusal" } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("not_supported");
  expect(button("Choose another file").disabled).toBe(false);
});

test("failure of the found-data review shows file recovery without offering to save", async () => {
  await readPhoto(foundReply, { [FOUND]: { status: 500 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("failed");
  expect(screen.queryByRole("button", { name: "Choose arrival" })).toBeNull();
});

test("a signed-out AI reader sends the person to sign-in with an invoice return path", async () => {
  const { api } = await readPhoto({ status: 401 });
  await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Ffilament%2Finvoice"]));
});

test("a model that cannot read PDFs offers to change models rather than retry the same file", async () => {
  const { user } = await open({
    [REVIEW]: { ...noParser, body: { ...noParser.body, kind: "pdf" } },
    [READ_AI]: failure("file_refused"),
  });
  await choose(user);
  await pageTitle("This model could not read the file");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("file_refused");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(screen.getByRole("link", { name: "Choose another model" }).getAttribute("href")).toBe(
    "/settings?category=filament",
  );
});

test("an unreadable provider list does not claim there are no providers", async () => {
  await readPhoto(noModel, { [PROVIDERS]: { status: 503 } });
  await pageTitle("Choose a model to read this invoice");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("no_model");
  expect(screen.queryByRole("link", { name: "Connect a provider" })).toBeNull();
});
