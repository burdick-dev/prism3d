import type { SampleApi, SampleRecordId, SampleResult } from "../src/sample-api";

export function fakeSampleApi(records: ReadonlyMap<SampleRecordId, SampleResult | Promise<SampleResult>>): SampleApi {
  return {
    async read(id, signal) {
      signal.throwIfAborted();
      return records.get(id) ?? { status: "empty" };
    },
  };
}
