export class PreviewProblem extends Error {}

export function checkSize(size: number, limit: number) {
  if (size > limit) throw new PreviewProblem("This file is too large to preview.");
  if (!Number.isSafeInteger(size) || size < 0) throw new PreviewProblem("Invalid file size.");
}

export function plainText(bytes: Uint8Array) {
  const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  if (/(?![\r\n\t])\p{Cc}/u.test(text)) throw new PreviewProblem("Cannot preview binary data as text.");
  return text;
}
