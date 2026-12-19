// Add from invoice (#361): one document is sent to the filament service, which answers a review of
// what it would add. Nothing is stored. The orders are invented.
import { expect, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { InvoiceLine, InvoiceReview } from "../data/invoice";
import { openImport } from "./import-fixtures";

const REVIEW = "POST /api/filament/invoices/review";

const color = {
  id: "bambu-jade",
  filament_id: "bambu-pla-basic",
  brand: "Bambu Lab",
  filament: "PLA Basic",
  material: "PLA",
  color: "Jade White",
  hex: "#FFFFFF",
};

const line = (changes: Partial<InvoiceLine>): InvoiceLine => ({
  name: "PLA Basic",
  detail: "Jade White (10100) / Refill / 1 kg",
  sku: null,
  quantity: 2,
  pack: 2,
  spools: 4,
  total: 72,
  price_each: 18,
  gift: false,
  bought_as: "refill",
  net_grams: 1000,
  color: "Jade White",
  code: "10100",
  match: { kind: "matched", color },
  ...changes,
});

const review: InvoiceReview = {
  vendor: "bambu_lab",
  order: { seller: "Bambu Lab", order_number: "us000000000000000001", bought_on: "2026-12-13", currency: "USD" },
  lines: [
    line({}),
    line({
      name: "PLA Matte",
      detail: "Ocean Blue / Refill / 1 kg",
      quantity: 1,
      pack: 1,
      spools: 1,
      total: 24,
      price_each: 24,
      color: "Ocean Blue",
      code: null,
      match: { kind: "unmatched", candidates: [] },
    }),
    line({
      name: "Brass nozzle",
      detail: "0.4 mm",
      quantity: 2,
      pack: 1,
      spools: 0,
      total: 24,
      price_each: 12,
      bought_as: null,
      net_grams: null,
      color: null,
      code: null,
      match: { kind: "not_filament" },
    }),
  ],
  spools: 5,
  total: 96,
  repeat: null,
};

const pdf = (name = "invoice.pdf") => new File(["%PDF-1.7 invented"], name, { type: "application/pdf" });

async function open(routes: Parameters<typeof openImport>[1] = {}) {
  const user = userEvent.setup();
  const api = openImport("/filament/invoice", { [REVIEW]: { body: review }, ...routes });
  await screen.findByRole("heading", { level: 1, name: "Add from invoice" });
  return { user, api };
}

const choose = (user: ReturnType<typeof userEvent.setup>, file = pdf()) =>
  user.upload(screen.getByLabelText<HTMLInputElement>("Choose file"), file);

test("My spools offers Add from invoice, whose Cancel goes back", async () => {
  const user = userEvent.setup();
  openImport("/filament/spools");

  await user.click(await screen.findByRole("link", { name: "Add from invoice" }));

  expect(await screen.findByRole("heading", { level: 1, name: "Add from invoice" })).toBeTruthy();
  expect(window.location.pathname).toBe("/filament/invoice");
  expect(screen.getByRole("group", { name: "Invoice file" })).toBeTruthy();
  expect(screen.getByText("Drop your invoice here")).toBeTruthy();
  expect(screen.getByText(/never saved or logged/)).toBeTruthy();
  await user.click(screen.getByRole("link", { name: "Cancel" }));
  expect(window.location.pathname).toBe("/filament/spools");
});

test("the file is sent as it is, and its review shows each line, the order and the total", async () => {
  const { user, api } = await open();

  await choose(user);

  expect(await screen.findByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  const [sent] = api.sent("POST", "/api/filament/invoices/review");
  expect(sent.headers.get("content-type")).toBe("application/octet-stream");
  expect(sent.body).toBeInstanceOf(File);
  expect(screen.getByRole("heading", { name: "Bambu Lab parser · No AI · invoice.pdf" })).toBeTruthy();
  const matched = screen.getByRole("article", { name: "Line 01" });
  expect(within(matched).getByText("01 / Matched")).toBeTruthy();
  expect(within(matched).getByText("PLA Basic · Jade White")).toBeTruthy();
  expect(within(matched).getByText("PLA Basic · 10100 · Refill · 1 kg")).toBeTruthy();
  expect(
    within(matched).getByText("2 per pack × 2 packs = 4 spools · USD 72.00 net · USD 18.00 per spool"),
  ).toBeTruthy();
  const unmatched = screen.getByRole("article", { name: "Line 02" });
  expect(within(unmatched).getByText("02 / Ocean Blue · 1 kg")).toBeTruthy();
  expect(within(unmatched).getByText("To be chosen")).toBeTruthy();
  expect(within(unmatched).getByText("PLA Matte · Unmatched · AMS will skip until chosen")).toBeTruthy();
  const nozzle = screen.getByRole("article", { name: "Line 03" });
  expect(within(nozzle).getByText("2 × USD 12.00 · Excluded from import")).toBeTruthy();
  const order = screen.getByRole("region", { name: "Order details" });
  expect(within(order).getByText("Bambu Lab")).toBeTruthy();
  expect(within(order).getByText("us000000000000000001")).toBeTruthy();
  expect(within(order).getByText("13 Dec 2026")).toBeTruthy();
  const summary = screen.getByRole("region", { name: "Import summary" });
  expect(within(summary).getByText("5 spools")).toBeTruthy();
  expect(within(summary).getByText("USD 96.00")).toBeTruthy();
  expect(screen.queryByRole("note", { name: "Already imported" })).toBeNull();
  expect(screen.queryByRole("button", { name: /import|arrival/i })).toBeNull();
});

test("an order already added is said once at the top, and nothing is left out", async () => {
  const { user } = await open({ [REVIEW]: { body: { ...review, repeat: { added_on: "2026-12-18", spools: 5 } } } });

  await choose(user);

  const repeat = await screen.findByRole("note", { name: "Already imported" });
  expect(within(repeat).getByText("This order was imported on 18 Dec 2026.")).toBeTruthy();
  expect(screen.getAllByRole("article")).toHaveLength(3);
});

test("a gift and an order without a currency read as they are", async () => {
  const gift = line({ quantity: 1, pack: 1, spools: 1, total: 0, price_each: 0, gift: true });
  const answer = {
    ...review,
    vendor: "prusa",
    order: { ...review.order, seller: "Prusa Research", currency: null, bought_on: null },
    lines: [gift],
  };
  const { user } = await open({ [REVIEW]: { body: answer } });

  await choose(user);

  expect(await screen.findByText("1 spool · 0.00 net · Gift")).toBeTruthy();
  expect(screen.getByRole("heading", { name: /^Prusa parser · No AI/ })).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Order details" })).getAllByText("—")).toHaveLength(2);
});

const asa = (id: string, name: string, hex: string) => ({
  ...color,
  id,
  filament_id: "prusament-asa",
  brand: "Prusament",
  filament: "ASA",
  material: "ASA",
  color: name,
  hex,
});

const bundle = (changes: Partial<InvoiceLine>) =>
  line({
    name: "Prusament ASA Color Bundle 5+1 FREE",
    detail: null,
    quantity: 1,
    pack: 6,
    spools: 6,
    total: 154.99,
    price_each: 25.83,
    color: null,
    code: null,
    net_grams: null,
    bought_as: "spool",
    match: {
      kind: "bundle",
      candidates: [asa("asa-orange", "Prusa Orange", "#FF7A1A"), asa("asa-black", "Galaxy Black", "#333333")],
    },
    ...changes,
  });

async function openBundle(lines: InvoiceLine[], spools: number) {
  const answer = { ...review, vendor: "prusa", lines, spools, total: 214.98 };
  const opened = await open({ [REVIEW]: { body: answer } });
  await choose(opened.user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });
  return opened;
}

const spoolsToAdd = () =>
  within(screen.getByRole("region", { name: "Import summary" })).getByText(/^\d+ spools?$/).textContent;

test("a bundle the name counts has a row per spool, each chosen from its brand and material", async () => {
  const { user } = await openBundle([bundle({})], 6);

  const card = screen.getByRole("article", { name: "Line 01" });
  expect(within(card).getByText("01 / Bundle · Qty 1")).toBeTruthy();
  expect(within(card).getByText("6 spools")).toBeTruthy();
  expect(within(card).getByText("USD 154.99 total")).toBeTruthy();
  expect(
    within(card).getByText("The name suggests 6 spools. The total is shared evenly, free spools included."),
  ).toBeTruthy();
  expect(within(card).getByText("USD 25.83")).toBeTruthy();
  const rows = within(card).getAllByRole("combobox");
  expect(rows.map((row) => row.getAttribute("aria-label"))).toEqual([1, 2, 3, 4, 5, 6].map((n) => `Spool ${n} color`));
  const options = within(rows[0])
    .getAllByRole("option")
    .map((option) => option.textContent);
  expect(options).toEqual(["To be chosen", "Prusa Orange", "Galaxy Black"]);

  await user.selectOptions(within(card).getByLabelText("Spool 2 color"), "Galaxy Black");

  const chosen = within(card)
    .getAllByRole<HTMLSelectElement>("combobox")
    .map((row) => row.selectedOptions[0].textContent);
  expect(chosen).toEqual([
    "To be chosen",
    "Galaxy Black",
    "To be chosen",
    "To be chosen",
    "To be chosen",
    "To be chosen",
  ]);
  expect(spoolsToAdd()).toBe("6 spools");
});

test("changing a bundle's count changes its rows, its price per spool and the spools to add", async () => {
  const { user } = await openBundle([bundle({}), line({ quantity: 1, pack: 1, spools: 1, total: 60 })], 7);
  const card = screen.getByRole("article", { name: "Line 01" });

  await user.click(within(card).getByRole("button", { name: "Change count" }));
  const field = within(card).getByLabelText("Spools per bundle");
  expect(document.activeElement).toBe(field);
  await user.clear(field);
  await user.type(field, "4");
  await user.click(within(card).getByRole("button", { name: "Save count" }));

  expect(within(card).getAllByRole("combobox")).toHaveLength(4);
  expect(within(card).getByText("4 spools")).toBeTruthy();
  expect(within(card).getByText("USD 38.75")).toBeTruthy();
  expect(within(card).getByText("The total is shared evenly, free spools included.")).toBeTruthy();
  expect(spoolsToAdd()).toBe("5 spools");

  await user.click(within(card).getByRole("button", { name: "Change count" }));
  await user.clear(within(card).getByLabelText("Spools per bundle"));
  await user.type(within(card).getByLabelText("Spools per bundle"), "0");
  await user.click(within(card).getByRole("button", { name: "Save count" }));
  await user.click(within(card).getByRole("button", { name: "Cancel" }));
  expect(within(card).getAllByRole("combobox")).toHaveLength(4);
});

test("a bundle whose name gives no count asks for it, and isn't counted until then", async () => {
  const starter = bundle({
    name: "Prusament PLA Starter Bundle",
    pack: null,
    spools: null,
    price_each: null,
    total: 59.99,
  });
  const { user } = await openBundle([starter, line({ quantity: 1, pack: 1, spools: 1, total: 60 })], 1);
  const card = screen.getByRole("article", { name: "Line 01" });
  const summary = screen.getByRole("region", { name: "Import summary" });

  expect(within(card).getByText("How many spools?")).toBeTruthy();
  expect(within(card).getByText(/No count was printed on the receipt/)).toBeTruthy();
  expect(within(card).queryByRole("combobox")).toBeNull();
  expect(
    within(summary).getByText("Prusament PLA Starter Bundle isn’t counted until you enter the quantity."),
  ).toBeTruthy();
  expect(spoolsToAdd()).toBe("1 spool");

  await user.click(within(card).getByRole("button", { name: "Enter count" }));
  await user.type(within(card).getByLabelText("Spools per bundle"), "3");
  await user.click(within(card).getByRole("button", { name: "Save count" }));

  expect(within(card).getAllByRole("combobox")).toHaveLength(3);
  expect(within(card).getByText("USD 20.00")).toBeTruthy();
  expect(spoolsToAdd()).toBe("4 spools");
  expect(within(summary).queryByText(/isn’t counted/)).toBeNull();
});

test("each refusal says what to do, and Choose another file starts again", async () => {
  const refusals: [string, string][] = [
    ["unreadable", "We couldn’t read this file"],
    ["too_large", "File exceeds the upload limit"],
    ["not_supported", "Choose one supported file"],
  ];
  const { user, api } = await open();
  for (const [code, title] of refusals) {
    api.route(REVIEW, { status: 422, body: { error: "refused", code } });
    await choose(user);
    expect(await screen.findByRole("heading", { name: title })).toBeTruthy();
    expect(screen.getByText("Prism3D does not keep or log the invoice.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Choose another file" }));
    expect(screen.getByRole("group", { name: "Invoice file" })).toBeTruthy();
  }
  api.route(REVIEW, { status: 500 });
  await choose(user);
  expect(await screen.findByRole("heading", { name: "The file wasn’t read" })).toBeTruthy();
});

test("a photo no parser reads needs a provider, and no file went to AI", async () => {
  const { user } = await open({
    [REVIEW]: { status: 422, body: { error: "needs AI", code: "no_parser", kind: "image" } },
  });

  await choose(user, new File(["photo"], "receipt.jpg", { type: "image/jpeg" }));

  expect(await screen.findByRole("heading", { name: "A provider is needed" })).toBeTruthy();
  expect(screen.getByText("No file sent to AI")).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toContain("This photo needs an AI provider whose model reads images");
  expect(screen.getByRole("link", { name: "Add a spool" })).toBeTruthy();
});

test("a file over 16 MB, two files or an empty one is turned away without sending", async () => {
  const { user, api } = await open();

  await choose(user, new File([new Uint8Array(16 * 1024 * 1024 + 1)], "huge.pdf"));
  expect(await screen.findByRole("heading", { name: "File exceeds the upload limit" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Choose another file" }));
  fireEvent.drop(screen.getByRole("group", { name: "Invoice file" }), {
    dataTransfer: { files: [pdf(), pdf("second.pdf")], items: [] },
  });
  expect(screen.getByText("Choose one invoice PDF, image or saved .eml.")).toBeTruthy();
  await choose(user, new File([], "empty.pdf"));
  expect(screen.getByText("This file is empty.")).toBeTruthy();
  expect(api.sent("POST", "/api/filament/invoices/review")).toHaveLength(0);
});

test("Cancel while reading goes back, and the late answer is not shown", async () => {
  let answer: (reply: { body: InvoiceReview }) => void = () => {};
  const { user } = await open({ [REVIEW]: () => new Promise((resolve) => (answer = resolve)) });

  await choose(user);
  expect(await screen.findByRole("heading", { name: "Reading invoice.pdf" })).toBeTruthy();
  expect(screen.getByRole("status").textContent).toBe("Reading purchase lines, pack sizes and discounts.");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  answer({ body: review });

  expect(await screen.findByRole("group", { name: "Invoice file" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Review purchase" })).toBeNull();
});

test("on a phone the zone offers a photo, and the whole zone opens the picker", async () => {
  const realMatchMedia = window.matchMedia;
  window.matchMedia = ((query: string) => ({
    matches: true,
    media: query,
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia;
  try {
    await open();
    expect(screen.getByText("Choose a file or take a photo")).toBeTruthy();
    const input = screen.getByLabelText<HTMLInputElement>("Choose file");
    let opened = 0;
    input.addEventListener("click", () => opened++);
    fireEvent.click(screen.getByText("One PDF, image or .eml file"));
    expect(opened).toBe(1);
  } finally {
    window.matchMedia = realMatchMedia;
  }
});

test("Cancel goes back to My spools with the filters last used there", async () => {
  const user = userEvent.setup();
  openImport("/filament/spools?q=jade");

  await user.click(await screen.findByRole("link", { name: "Add from invoice" }));
  await screen.findByRole("heading", { level: 1, name: "Add from invoice" });
  await user.click(screen.getByRole("link", { name: "Cancel" }));

  expect(window.location.pathname + window.location.search).toBe("/filament/spools?q=jade");
});

test("uncounted bundles are each named until counted, even two of the same name", async () => {
  const starter = bundle({ name: "PLA Starter Bundle", pack: null, spools: null, price_each: null, total: 0.029 });
  const { user } = await openBundle([{ ...starter, name: "ASA Bundle", total: 4.27 }, starter, starter], 0);
  const summary = screen.getByRole("region", { name: "Import summary" });
  const named = () => within(summary).queryAllByText(/isn’t counted until you enter the quantity/);
  expect(named()).toHaveLength(3);

  for (const [at, name] of ["Line 01", "Line 02", "Line 03"].entries()) {
    const card = screen.getByRole("article", { name });
    await user.click(within(card).getByRole("button", { name: "Enter count" }));
    await user.type(within(card).getByLabelText("Spools per bundle"), "2");
    await user.click(within(card).getByRole("button", { name: "Save count" }));
    expect(named()).toHaveLength(2 - at);
  }

  // Shared as the service does: divided, then half a cent rounding up.
  expect(within(screen.getByRole("article", { name: "Line 01" })).getByText("USD 2.14")).toBeTruthy();
  expect(within(screen.getByRole("article", { name: "Line 02" })).getByText("USD 0.01")).toBeTruthy();
  expect(spoolsToAdd()).toBe("6 spools");
});
