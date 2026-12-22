import type { DataOwner, Resource, ResourceKey } from "@prism3d/shared/runtime";

function changed(event: MessageEvent): readonly ResourceKey[] {
  try {
    const value: unknown = JSON.parse(String(event.data));
    if (value && typeof value === "object" && "id" in value && typeof value.id === "string") {
      return [["record", value.id]];
    }
  } catch {
    // The sample's invented event grammar does not interpret a malformed notice.
  }
  return [];
}

const sample: DataOwner = { id: "sample", changes: { path: "events", events: { record: changed } } };

export class SampleReadError extends Error {
  constructor(readonly status: number) {
    super("Sample API could not read a record");
  }
}

export interface SampleRecordData {
  readonly name: string;
}

export type SampleRecordId = string;

function recordFrom(value: unknown): SampleRecordData {
  if (value && typeof value === "object" && "name" in value && typeof value.name === "string") {
    return { name: value.name };
  }
  throw new TypeError("Invalid sample record");
}

export function sampleRecord(id: SampleRecordId): Resource<SampleRecordData | null> {
  return {
    owner: sample,
    key: ["record", id],
    async read({ request }) {
      const response = await request(`records/${encodeURIComponent(id)}`);
      if (response.status === 404) return null;
      if (!response.ok) throw new SampleReadError(response.status);
      return recordFrom(await response.json());
    },
  };
}
