import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { MAX_INVOICE_BYTES } from "../../../data/invoice";
import { rememberSearch } from "../../../data/remembered-search";
import { review } from "../../../invoice/__tests__/samples";
import { article, button, choose, chooser, open, openReview, pageTitle, panel, pdf, REVIEW } from "./fixture";

test("dropping an invoice sends its original bytes to the parser and opens a review without saving", async () => {
  const { api } = await open();
  const file = pdf();
  fireEvent.drop(screen.getByRole("group", { name: "Invoice file" }), { dataTransfer: { files: [file], items: [] } });
  await pageTitle("Review purchase");

  expect(article("01").getAttribute("data-kind")).toBe("matched");
  expect(article("02").getAttribute("data-kind")).toBe("unmatched");
  expect(article("03").getAttribute("data-kind")).toBe("not_filament");
  expect(
    within(panel("Order details"))
      .getAllByRole("definition")
      .map((field) => field.textContent),
  ).toEqual(["Bambu Lab", "us000000000000000001", "13 Dec 2026", "USD"]);
  const sent = api.sent("POST", "/api/filament/invoices/review")[0];
  expect(sent?.body).toBe(file);
  expect(sent?.headers.get("content-type")).toBe("application/octet-stream");
  expect(api.sent("POST", "/api/filament/invoices/import")).toEqual([]);
  expect(api.sent("POST", "/api/ai/invoices/read")).toEqual([]);
});

test("a repeated order is called out once without silently dropping a line", async () => {
  await openReview({ [REVIEW]: { body: { ...review, repeat: { added_on: "2026-12-18", spools: 5 } } } });
  expect(screen.getAllByRole("note", { name: "Already imported" })).toHaveLength(1);
  expect(screen.getAllByRole("article")).toHaveLength(3);
  expect(button("Choose arrival").disabled).toBe(false);
});

test.each(["unreadable", "not_supported", "failed"] as const)(
  "a %s reading can be started over with another file",
  async (code) => {
    const { user } = await open({ [REVIEW]: { status: 422, body: { code, error: "invented refusal" } } });
    await choose(user);
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(code);
    await user.click(button("Choose another file"));
    expect(chooser().value).toBe("");
  },
);

test("two files or an empty file are refused without starting a read", async () => {
  const { api } = await open();
  const zone = screen.getByRole("group", { name: "Invoice file" });
  fireEvent.drop(zone, { dataTransfer: { files: [pdf(), pdf()], items: [] } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("single_file");
  fireEvent.drop(zone, { dataTransfer: { files: [new File([], "empty.pdf")], items: [] } });
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("empty"));
  expect(api.sent("POST", "/api/filament/invoices/review")).toEqual([]);
});

test("a file above 16 MiB is rejected before upload", async () => {
  const { api, user } = await open();
  await choose(user, new File([new Uint8Array(MAX_INVOICE_BYTES + 1)], "large.pdf", { type: "application/pdf" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("too_large");
  expect(api.sent("POST", "/api/filament/invoices/review")).toEqual([]);
});

test("cancelling the parser ignores its late review and returns to an empty picker", async () => {
  const delayed = Promise.withResolvers<{ body: typeof review }>();
  const started = Promise.withResolvers<void>();
  const { user } = await open({
    [REVIEW]: () => {
      started.resolve();
      return delayed.promise;
    },
  });
  await choose(user);
  await started.promise;
  await user.click(button("Cancel"));
  delayed.resolve({ body: review });

  await pageTitle("Add from invoice");
  expect(chooser().value).toBe("");
  expect(screen.queryByRole("heading", { name: "Review purchase" })).toBeNull();
});

test("a parser-only installation offers just PDF and email, and Cancel preserves the remembered filter", async () => {
  await open(
    {},
    {
      host: false,
      narrow: true,
      beforeMount() {
        rememberSearch("/filament/spools", "?q=jade");
      },
    },
  );
  expect(chooser().accept.split(",")).toEqual([".pdf", ".eml", "application/pdf", "message/rfc822"]);
  expect(screen.queryByRole("link", { name: "Choose a model" })).toBeNull();
  expect(screen.getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe("/filament/spools?q=jade");
});

test("disconnect releases an outstanding file read", async () => {
  const pending = Promise.withResolvers<{ body: typeof review }>();
  const started = Promise.withResolvers<AbortSignal | null | undefined>();
  const { user, element } = await open({
    [REVIEW]: (_, init) => {
      started.resolve(init?.signal);
      return pending.promise;
    },
  });
  await choose(user);
  const signal = await started.promise;
  element.remove();
  expect(signal?.aborted).toBe(true);
  pending.resolve({ body: review });
  expect(screen.queryByRole("heading", { name: "Review purchase" })).toBeNull();
});

test("clicking the drop area opens the same file input as the chooser button", async () => {
  const { user } = await open({}, { narrow: true });
  const clicked = Promise.withResolvers<HTMLElement | null>();
  chooser().addEventListener(
    "click",
    (event) => {
      clicked.resolve(event.target instanceof HTMLElement ? event.target : null);
    },
    { once: true },
  );
  await user.click(screen.getByRole("group", { name: "Invoice file" }));
  expect(await clicked.promise).toBe(chooser());
  expect(chooser().accept.split(",").at(-1)).toBe("image/*");
});

test("ingress sends invoice reads below its prefix with the verified profile and keeps Cancel there", async () => {
  const prefix = "/api/hassio_ingress/fictional";
  const { api, user } = await open(
    { [`POST ${prefix}/api/filament/invoices/review`]: { body: review } },
    { ingress: prefix },
  );
  expect(screen.getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe(`${prefix}/filament/spools`);
  await choose(user);
  await pageTitle("Review purchase");
  const sent = api.sent("POST", `${prefix}/api/filament/invoices/review`)[0];
  expect(sent?.headers.get("X-Filament-If-Profile")).toBe("ada");
});
