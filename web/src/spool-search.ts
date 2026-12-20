/** The printer and Places pickers accept every word in any order, across the spool's fields. */
export function searched(query: string, ...fields: (string | null | undefined)[]): boolean {
  const text = fields.join(" ").toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((word) => text.includes(word));
}
