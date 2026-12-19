import { useEffect, useMemo, useState } from "react";
import { type FileRevision, type ProjectHistory, revisionChoices } from "./file-api";
import { revisionProblem } from "./import-file";

function candidates(history?: ProjectHistory) {
  if (!history) return [];
  const labels = new Map(revisionChoices(history).map(({ id, label }) => [id, label]));
  return history.files.flatMap(({ revisions }) =>
    revisions.map((revision) => ({ revision, label: labels.get(revision.id) })),
  );
}

async function digest(file: File) {
  // Web Crypto may be unavailable on a workshop served over HTTP. Never
  // upload a candidate or download a saved original to compare them.
  if (!crypto.subtle) return null;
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

function reasons(revision: FileRevision, name: string, listing: string, hash?: string | null) {
  const matches = [];
  if (hash && revision.sha256 === hash) matches.push("Same bytes");
  if (listing && revision.attribution?.user.source_url === listing) matches.push("Same listing");
  if (revision.file_name.toLowerCase() === name.toLowerCase()) matches.push("Same name");
  return matches;
}

/** Hints only: compare the original bytes and each save's own listing, including profile fragments. */
export function useDownloadMatches(history: ProjectHistory | undefined, file: File | undefined, listing: string) {
  const saved = useMemo(() => candidates(history), [history]);
  const comparable =
    file && !revisionProblem(file) && saved.some(({ revision }) => revision.size === file.size && revision.sha256);
  const hash = useDigest(comparable ? file : undefined);
  const matches = [];
  if (file) {
    for (const { revision, label } of saved) {
      const why = reasons(revision, file.name, listing, hash);
      if (why.length) matches.push({ revision, label, why });
    }
  }
  return { matches, unavailable: hash === null };
}
