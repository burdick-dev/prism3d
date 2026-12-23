import { readFile } from "node:fs/promises";

export async function bambuOrderEmail() {
  const buffer = await readFile(
    new URL("../crates/filament/tests/fixtures/invoices/bambu-us-order.eml", import.meta.url),
  );
  return { name: "order.eml", mimeType: "message/rfc822", buffer };
}

export const receiptPhoto = {
  name: "receipt.png",
  mimeType: "image/png",
  buffer: Buffer.from("\x89PNG\r\n\x1a\n an invented receipt", "binary"),
};
