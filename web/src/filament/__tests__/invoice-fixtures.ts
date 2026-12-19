// Invented invoice reviews for the Add from invoice tests (#361).
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { InvoiceLine, InvoiceReview } from "../data/invoice";
import { openImport } from "./import-fixtures";

export const REVIEW = "POST /api/filament/invoices/review";

export const color = {
  id: "bambu-jade",
  filament_id: "bambu-pla-basic",
  brand: "Bambu Lab",
  filament: "PLA Basic",
  material: "PLA",
  color: "Jade White",
  hex: "#FFFFFF",
};

export const line = (changes: Partial<InvoiceLine>): InvoiceLine => ({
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

export const review: InvoiceReview = {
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

export const pdf = (name = "invoice.pdf") => new File(["%PDF-1.7 invented"], name, { type: "application/pdf" });

export async function open(routes: Parameters<typeof openImport>[1] = {}) {
  const user = userEvent.setup();
  const api = openImport("/filament/invoice", { [REVIEW]: { body: review }, ...routes });
  await screen.findByRole("heading", { level: 1, name: "Add from invoice" });
  return { user, api };
}

export const choose = (user: ReturnType<typeof userEvent.setup>, file = pdf()) =>
  user.upload(screen.getByLabelText<HTMLInputElement>("Choose file"), file);
