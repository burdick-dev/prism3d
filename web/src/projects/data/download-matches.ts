import { useEffect, useMemo, useState } from "react";
import { type ProjectHistory, revisionChoices } from "./file-api";

function candidates(history: ProjectHistory) {
  const labels = new Map(revisionChoices(history).map(({ id, label }) => [id, label]));
  return history.files.flatMap(({ revisions }) =>
    revisions.map(({ id, file_name, size, sha256, attribution }) => ({
      id,
      label: labels.get(id),
      profile: attribution?.embedded.profile_title,
      name: file_name.toLowerCase(),
      listing: attribution?.user.source_url,
      size,
      sha256,
    })),
  );
}

type Candidate = ReturnType<typeof candidates>[number];

// Web Crypto needs a contiguous buffer (and can make a second copy).
// Bound this optional hint, not the file sent to Library.
const comparisonBufferBytes = 64 * 1024 * 1024;

async function digest(file: File) {
  // Web Crypto may be unavailable on a workshop served over HTTP. Never
  // upload a candidate or download a saved original to compare them.
  if (!crypto.subtle || file.size > comparisonBufferBytes) return null;
  const hash = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
  return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function useDigest(file?: File) {
  const [result, setResult] = useState<{ file: File; hash: string | null }>();
  useEffect(() => {
    if (!file) return;
    let active = true;
    void digest(file)
      .catch(() => null)
      .then((hash) => {
        if (active) setResult({ file, hash });
      });
    return () => {
      active = false;
    };
  }, [file]);
  return result?.file === file ? result?.hash : undefined;
}

function sameKnownValue(value: string | null | undefined, saved?: string | null) {
  return !!value && value === saved;
}

function reasons(saved: Candidate, name: string, listing: string, hash?: string | null) {
  const matches = [];
  if (sameKnownValue(hash, saved.sha256)) matches.push("Same bytes");
  if (sameKnownValue(listing, saved.listing)) matches.push("Same listing");
  if (saved.name === name) matches.push("Same name");
  return matches;
}

function comparableFile(saved: Candidate[], file?: File) {
  if (!file) return;
  if (saved.some(({ size, sha256 }) => size === file.size && sha256)) return file;
  return undefined;
}

/** Hints only: compare the original bytes and each save's own listing, including profile fragments. */
export function useDownloadMatches(history: ProjectHistory | undefined, file: File | undefined, listing: string) {
  const saved = useMemo(() => (history ? candidates(history) : []), [history]);
  const hash = useDigest(comparableFile(saved, file));
  if (!file) return { matches: [], unavailable: false };
  const name = file.name.toLowerCase();
  const matches = saved.flatMap((item) => {
    const why = reasons(item, name, listing, hash);
    return why.length ? [{ ...item, why }] : [];
  });
  return { matches, unavailable: hash === null };
}
