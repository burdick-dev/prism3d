/** Existing bookmarks and provenance can use any credential-free HTTP(S) address. */
export function storedWebUrl(value: string) {
  const url = URL.parse(value);
  if (!url || !["http:", "https:"].includes(url.protocol)) return null;
  return [url.username, url.password].some(Boolean) ? null : url;
}

/** New inputs and provider results also require an unambiguous original spelling. */
export function webUrl(value: string) {
  // Check the original spelling before URL.parse repairs missing hosts,
  // backslashes, control characters or empty credentials.
  if (/[\s\\\p{Cc}]/u.test(value) || !/^https?:\/\/[^@/?#]+(?:[/?#]|$)/i.test(value)) return null;
  return storedWebUrl(value);
}

/** The search provider's preview is the only external image source in Library. */
export function discoveryPreview(value?: string | null) {
  const url = value && webUrl(value);
  return url && url.origin === "https://imgs.search.brave.com" ? url.href : undefined;
}
