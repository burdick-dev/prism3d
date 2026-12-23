/** The document is already handling lost access. */
export class SignedOut extends Error {}

export class SpoolReadError extends Error {
  constructor(readonly status: number) {
    super(`Filament spool read failed (${status})`);
  }
}
