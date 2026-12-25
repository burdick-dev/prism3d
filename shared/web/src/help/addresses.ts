/** Addresses for converter-validated targets. Site paths end in a slash, before any fragment. */
export function docsPath(id: string, section?: string | null) {
  return `/docs/${id.replace(".", "/")}/${section ? `#${section}` : ""}`;
}

export function sitePath(path: string) {
  const [page, section] = path.split("#");
  return `/${page}/${section ? `#${section}` : ""}`;
}
