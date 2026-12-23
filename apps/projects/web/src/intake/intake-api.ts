import type { Resource } from "@prism3d/shared/runtime";
import { LibraryReadError } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import { object } from "./receipt";

export interface InboxFile {
  readonly name: string;
  readonly size: number;
  readonly version: string;
  readonly modified_at: number;
}

export interface InboxSource {
  readonly kind: "inbox";
  readonly inbox: string;
  readonly file: InboxFile;
}

interface Inbox {
  readonly files: InboxFile[];
  readonly truncated: boolean;
}

function inboxFile(value: unknown): value is InboxFile {
  if (!object(value)) return false;
  const { name, version, size, modified_at } = value;
  return (
    typeof name === "string" &&
    typeof version === "string" &&
    typeof size === "number" &&
    Number.isSafeInteger(size) &&
    size >= 0 &&
    timestamp(modified_at)
  );
}

function timestamp(value: unknown) {
  return typeof value === "number" && Number.isFinite(new Date(value * 1000).getTime());
}

function inbox(value: unknown): Inbox | undefined {
  if (!value || typeof value !== "object" || !("files" in value) || !("truncated" in value)) return;
  const { files, truncated } = value;
  if (Array.isArray(files) && files.every(inboxFile) && typeof truncated === "boolean") return { files, truncated };
  return undefined;
}

export function inboxResource(name: string): Resource<Inbox> {
  return {
    owner: projectsOwner,
    key: ["inbox", name],
    staleTime: 0,
    async read(context) {
      const response = await context.request(`inbox?name=${encodeURIComponent(name)}`);
      if (!response.ok) throw new LibraryReadError(response.status);
      const answer = inbox(await response.json());
      if (!answer) throw new Error("The Inbox did not return a usable list.");
      return answer;
    },
  };
}
