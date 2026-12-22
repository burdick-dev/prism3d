import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { InvoiceModels } from "../section";
import { anthropic, choicesPath, invoiceApi, modelsPath, ollama, on } from "./fixtures";

function show() {
  const user = userEvent.setup();
  render(<InvoiceModels />);
  return user;
}

test("with no provider to use, the card says where to connect one and offers no picker", async () => {
  const api = invoiceApi([]);
  const user = show();
  await screen.findByRole("heading", { name: "No provider you can use" });
  expect(screen.queryByRole("button", { name: "Choose a model" })).toBeNull();
  const connect = screen.getByRole("link", { name: "Connect a provider" });
  expect(connect.getAttribute("href")).toBe("/settings#ai-providers");
  let moved = "";
  window.addEventListener("popstate", () => (moved = window.location.pathname + window.location.search), {
    once: true,
  });
  await user.click(connect);
  expect(moved).toBe("/settings");
  expect(api.sent("GET", modelsPath(anthropic))).toEqual([]);
});

test("a first model is chosen from every list the person's providers give, grouped by provider", async () => {
  const api = invoiceApi([anthropic, ollama]);
  api.route(`PUT ${choicesPath}`, { body: { preferred: on(ollama, "qwen3-vl"), backup: null } });
  const user = show();
  await screen.findByRole("heading", { name: "No model chosen" });
  expect(screen.getByRole("button", { name: /^Backup model/ }).hasAttribute("disabled")).toBe(true);
  await user.click(screen.getByRole("button", { name: "Choose a model" }));

  await screen.findByRole("heading", { name: "Models from your providers" });
  expect(screen.getByText("Your providers and the shared local service · 3 models")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^No preferred model/ })).toBeNull();
  const shared = screen.getByRole("region", { name: /^OpenAI-compatible/ });
  expect(within(shared).getByText("OpenAI-compatible · Shared local service")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Anthropic" })).getByText("Anthropic · Your provider")).toBeTruthy();
  await user.click(within(shared).getByRole("button", { name: /^qwen3-vl/ }));

  await screen.findByRole("button", { name: /^Preferred model/ });
  expect(api.sent("PUT", choicesPath).map(({ body }) => body)).toEqual([
    { preferred: { provider: ollama.id, model: "qwen3-vl" } },
  ]);
  expect(screen.getByRole("button", { name: /^Backup model/ }).getAttribute("data-chosen")).toBe("none");
  expect(screen.getByRole("button", { name: "Add a backup model" })).toBeTruthy();
});

test("the backup is any other model, and the preferred one is greyed out", async () => {
  const preferred = on(anthropic, "claude-sonnet-5-5");
  const api = invoiceApi([anthropic, ollama], { preferred, backup: null });
  const user = show();
  const row = await screen.findByRole("button", { name: /^Preferred model/ });
  await screen.findByText("Claude Sonnet 5.5");
  expect(row.textContent).toBe("Preferred model ›Claude Sonnet 5.5");
  expect(row.getAttribute("data-chosen")).toBe("claude-sonnet-5-5");
  await user.click(screen.getByRole("button", { name: "Add a backup model" }));

  await screen.findByRole("heading", { name: "Models from your providers" });
  const taken = screen.getByRole("button", { name: /^Claude Sonnet 5.5/ });
  expect(taken.hasAttribute("disabled")).toBe(true);
  expect(taken.getAttribute("data-taken")).toBe("preferred");
  expect(screen.getByRole("button", { name: /^No backup/ }).getAttribute("data-promotes")).toBeNull();
  let answer = () => {};
  const held = new Promise<void>((resolve) => (answer = resolve));
  api.route(`PUT ${choicesPath}`, async () => {
    await held;
    return { status: 422, body: { error: "Choose a different backup model." } };
  });
  await user.click(screen.getByRole("button", { name: /^Claude Haiku 5.5/ }));
  expect(screen.getByRole("button", { name: "Cancel" }).hasAttribute("disabled")).toBe(true);
  answer();
  expect((await screen.findByRole("alert")).textContent).toBe("Choose a different backup model.");
  expect(api.sent("PUT", choicesPath).map(({ body }) => body)).toEqual([
    { backup: { provider: anthropic.id, model: "claude-haiku-5-5" } },
  ]);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("button", { name: "Add a backup model" })).toBeTruthy();
});

test("clearing the preferred model says the backup takes its place, and removing the backup sends only that", async () => {
  const choices = { preferred: on(anthropic, "claude-sonnet-5-5"), backup: on(ollama, "qwen3-vl") };
  const api = invoiceApi([anthropic, ollama], choices);
  api.route(`PUT ${choicesPath}`, ({ body }) => ({
    body:
      (body as { backup?: null }).backup === null
        ? { ...choices, backup: null }
        : { preferred: choices.backup, backup: null },
  }));
  const user = show();
  await user.click(await screen.findByRole("button", { name: /^Preferred model/ }));
  await screen.findByRole("heading", { name: "Models from your providers" });
  const backup = screen.getByRole("button", { name: /^qwen3-vl/ });
  expect(backup.getAttribute("data-taken")).toBe("backup");
  expect(screen.getByRole("button", { name: /^Claude Sonnet 5.5/ }).textContent).toContain(
    "claude-sonnet-5-5 · Current",
  );
  const clear = screen.getByRole("button", { name: /^No preferred model/ });
  expect(clear.getAttribute("data-promotes")).toBe("qwen3-vl");
  await user.click(clear);
  await screen.findByRole("button", { name: "Add a backup model" });

  await user.click(screen.getByRole("button", { name: /^Preferred model/ }));
  await screen.findByRole("heading", { name: "Models from your providers" });
  expect(screen.getByRole("button", { name: /^No preferred model/ }).textContent).toContain(
    "Invoices are not read with AI until you choose one",
  );
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(api.sent("PUT", choicesPath).map(({ body }) => body)).toEqual([{ preferred: null }]);
});

test("removing the backup sends only that change", async () => {
  const choices = { preferred: on(anthropic, "claude-sonnet-5-5"), backup: on(ollama, "qwen3-vl") };
  const api = invoiceApi([anthropic, ollama], choices);
  api.route(`PUT ${choicesPath}`, { body: { ...choices, backup: null } });
  const user = show();
  await screen.findByText(/If you clear the preferred model, the backup becomes the preferred one\./);
  await user.click(screen.getByRole("button", { name: "Remove backup" }));
  await screen.findByRole("button", { name: "Add a backup model" });
  expect(api.sent("PUT", choicesPath).map(({ body }) => body)).toEqual([{ backup: null }]);
});
