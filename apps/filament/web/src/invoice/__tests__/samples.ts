import type { InvoiceColor, InvoiceLine, InvoiceReview } from "../../data/invoice";

export const jade: InvoiceColor = {
  id: "bambu-jade",
  filament_id: "bambu-pla-basic",
  brand: "Bambu Lab",
  filament: "PLA Basic",
  material: "PLA",
  color: "Jade White",
  hex: "#FFFFFF",
};

export const orange: InvoiceColor = {
  id: "asa-orange",
  filament_id: "prusament-asa",
  brand: "Prusament",
  filament: "ASA",
  material: "ASA",
  color: "Prusa Orange",
  hex: "#FF7A1A",
};
export const black: InvoiceColor = { ...orange, id: "asa-black", color: "Galaxy Black", hex: "#333333" };
export const ocean: InvoiceColor = {
  ...jade,
  id: "bambu-ocean",
  filament: "PLA Matte",
  color: "Ocean Blue",
  hex: "#0078BF",
};

export const line = (changes: Partial<InvoiceLine> = {}): InvoiceLine => ({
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
  match: { kind: "matched", color: jade },
  ...changes,
});

export const unmatched = line({
  name: "PLA Matte",
  detail: "Ocean Blue / Refill / 1 kg",
  quantity: 1,
  pack: 1,
  spools: 1,
  total: 24,
  price_each: 24,
  color: "Ocean Blue",
  code: null,
  match: { kind: "unmatched", candidates: [ocean] },
});

export const nozzle = line({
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
});

export const bundle = line({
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
  match: { kind: "bundle", candidates: [orange, black] },
});
export const starter = {
  ...bundle,
  name: "PLA Starter Bundle",
  pack: null,
  spools: null,
  price_each: null,
  total: 59.99,
};

export const review: InvoiceReview = {
  vendor: "bambu_lab",
  order: { seller: "Bambu Lab", order_number: "us000000000000000001", bought_on: "2026-12-13", currency: "USD" },
  lines: [line(), unmatched, nozzle],
  spools: 5,
  total: 96,
  repeat: null,
};
