/** URLs shown as external links must be web addresses without embedded credentials. */
export function webUrl(value: string) {
  // Check the original spelling before URL.parse repairs missing hosts,
  // backslashes, control characters or empty credentials.
  if (/[\s\\\p{Cc}]/u.test(value) || !/^https?:\/\/[^@/?#]+(?:[/?#]|$)/i.test(value)) return null;
  return URL.parse(value);
}

/** The search provider's preview is the only external image source in Library. */
export function discoveryPreview(value?: string | null) {
  const url = value && webUrl(value);
  return url && url.origin === "https://imgs.search.brave.com" ? url.href : undefined;
}
