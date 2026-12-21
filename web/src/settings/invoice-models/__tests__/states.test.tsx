import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { DialogVisibility } from "../../../dialog-visibility";
import { InvoiceModels } from "../section";
import { anthropic, choicesPath, invoiceApi, localModels, modelsPath, ollama, on } from "./fixtures";

test("signed out, the card asks for a profile and has no scope yet", async () => {
  const api = invoiceApi([]);
  api.route(`GET ${choicesPath}`, { status: 401 });
  api.route("GET /api/ai/providers", { status: 401 });
  render(<InvoiceModels />);
  await screen.findByRole("heading", { name: "Sign in to choose a model" });
  expect(screen.getByRole("button", { name: "Sign in" })).toBeTruthy();
  expect(screen.queryByText("Your profile")).toBeNull();
});

test("the card says it is loading, and a failed read can be tried again", async () => {
  const api = invoiceApi([anthropic]);
  api.route(`GET ${choicesPath}`, { status: 500 });
  const user = userEvent.setup();
  render(<InvoiceModels />);
  expect(screen.getByRole("status").textContent).toBe("Loading your model choice…");
  await screen.findByRole("alert");
  api.route(`GET ${choicesPath}`, { body: { preferred: null, backup: null } });
  await user.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("heading", { name: "No model chosen" });
});

test("a chosen model its provider no longer lists is marked, with what to do", async () => {
  invoiceApi([anthropic, ollama], {
    preferred: on(anthropic, "claude-gone"),
    backup: on(ollama, "qwen3-vl"),
  });
  render(<InvoiceModels />);
  const row = await screen.findByText("claude-gone · Anthropic no longer lists this model · Choose another");
  expect(row.closest("button")?.textContent).toContain("Preferred model");
  expect(
    screen.getByText(/so imports use the backup and say why\. Choose another preferred model, or clear it/),
  ).toBeTruthy();
});

test("a backup no longer listed says there is nothing to fall back on", async () => {
  invoiceApi([anthropic, ollama], { preferred: on(anthropic, "claude-sonnet-5-5"), backup: on(ollama, "gone") });
  render(<InvoiceModels />);
  await screen.findByText("gone · OpenAI-compatible no longer lists this model · Choose another");
  expect(
    screen.getByText(/nothing to fall back on if the preferred model fails\. Choose another backup, or remove it\./),
  ).toBeTruthy();
});

test("a preferred model no longer listed, with no backup, asks for another", async () => {
  invoiceApi([anthropic], { preferred: on(anthropic, "claude-gone"), backup: null });
  render(<InvoiceModels />);
  await screen.findByText(
    "Your preferred model can’t be used right now, so invoices that need AI can’t be read. Choose another preferred model.",
  );
  expect(screen.getByRole("button", { name: "Add a backup model" })).toBeTruthy();
});

test("a hidden card reads no provider's list", async () => {
  const api = invoiceApi([anthropic], { preferred: on(anthropic, "claude-sonnet-5-5"), backup: null });
  render(
    <DialogVisibility value={false}>
      <InvoiceModels />
    </DialogVisibility>,
  );
  expect(screen.getByRole("status").textContent).toBe("Loading your model choice…");
  expect(api.sent("GET", choicesPath)).toEqual([]);
  expect(api.sent("GET", modelsPath(anthropic))).toEqual([]);
});

test("a list that can't be read is said so in its group, and the rest stay choosable", async () => {
  const api = invoiceApi([anthropic, ollama], { preferred: on(anthropic, "claude-sonnet-5-5"), backup: null });
  api.route(`GET ${modelsPath(anthropic)}`, { status: 502, body: { code: "key_refused", error: "refused" } });
  const user = userEvent.setup();
  render(<InvoiceModels />);
  let answer = () => {};
  const held = new Promise<void>((resolve) => (answer = resolve));
  api.route(`GET ${modelsPath(ollama)}`, async () => {
    await held;
    return { status: 502, body: { code: "unreachable", error: "unreachable" } };
  });
  await user.click(await screen.findByRole("button", { name: "Add a backup model" }));
  expect(screen.getByRole("status").textContent).toBe(
    "Getting models from your providers and the shared local service…",
  );
  answer();
  await screen.findByText("Your providers and the shared local service · 0 models · 2 providers could not be read");
  const manage = within(screen.getByRole("region", { name: "Anthropic" })).getByRole("link", {
    name: /^Manage provider/,
  });
  expect(manage.textContent).toContain("The provider refused the saved key, so its models are not listed.");
  expect(manage.getAttribute("href")).toBe("/settings#ai-providers");
  const local = screen.getByRole("region", { name: /^OpenAI-compatible/ });
  expect(local.textContent).toContain("Could not reach OpenAI-compatible, so its models are not listed.");
  expect(local.textContent).toContain(ollama.address ?? "");

  api.route(`GET ${modelsPath(ollama)}`, { body: { models: localModels } });
  await user.click(within(local).getByRole("button", { name: /^Try again/ }));
  await screen.findByRole("button", { name: /^qwen3-vl/ });
  expect(
    screen.getByText("Your providers and the shared local service · 1 model · 1 provider could not be read"),
  ).toBeTruthy();
});

test.each([
  [404, "", /no longer available/],
  [409, "", /An Admin can fix this/],
  [502, "sign_in_again", /Sign in again/],
] as const)("a provider refusal (%i %s) points to General instead of retrying discovery", async (status, code, why) => {
  const api = invoiceApi([anthropic], { preferred: on(anthropic, "claude-sonnet-5-5"), backup: null });
  api.route(`GET ${modelsPath(anthropic)}`, { status, body: { code } });
  const user = userEvent.setup();
  render(<InvoiceModels />);
  await user.click(await screen.findByRole("button", { name: /Preferred model.*Connection unavailable/ }));
  const manage = await screen.findByRole("link", { name: /^Manage provider/ });
  expect(manage.textContent).toMatch(why);
  expect(manage.getAttribute("href")).toBe("/settings#ai-providers");
});

test("when neither model is listed any more, the card does not offer the backup", async () => {
  invoiceApi([anthropic, ollama], { preferred: on(anthropic, "claude-gone"), backup: on(ollama, "gone") });
  render(<InvoiceModels />);
  await screen.findByText(
    "Neither model can be used right now, so invoices that need AI can’t be read. Choose another preferred model, or another backup.",
  );
});
