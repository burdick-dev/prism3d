// Fixture-only port for #550. The shared workshop runtime belongs to #551.
export type SampleRecordId = string;

export type SampleResult =
  | { readonly status: "ready"; readonly name: string }
  | { readonly status: "empty" }
  | { readonly status: "signed-out" }
  | { readonly status: "failed" };

export interface SampleApi {
  read(id: SampleRecordId, signal: AbortSignal): Promise<SampleResult>;
}

export interface SampleInput {
  readonly api: SampleApi;
}
