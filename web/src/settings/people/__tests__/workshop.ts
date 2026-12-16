import { fakeApi } from "../../../__tests__/fake-api";

/** The people list as the server sends it. */
export type List = { you: string | null; people: unknown[]; invites: unknown[] };

type Api = ReturnType<typeof fakeApi>;

/** A workshop whose people list reads as `list`. */
export function workshop(list: List) {
  return fakeApi({ "GET /api/people": { body: list } });
}

/**
 * Answers `request` with `answer`, after which the list reads as `list`, or fails to be read when
 * `list` is null.
 */
export function changes(api: Api, request: string, answer: { status: number; body?: unknown }, list: List | null) {
  api.route(request, () => {
    api.route("GET /api/people", list ? { body: list } : { status: 500 });
    return answer;
  });
}
