import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { lastProfile, type People, unchanged, unconfirmed } from "../people";
import { remove, type Screen } from "../requests";

const list: People = { you: "ada", people: [{ id: "ada", name: "Ada", sign_ins: [] }], invites: [] };

/** A screen that records what it was asked to show. */
function screen() {
  const shown: People[] = [];
  const notices: string[] = [];
  const target: Screen = {
    show: (body) => shown.push(body),
    setError: () => {},
    setNotice: (notice) => notices.push(notice),
    setCreated: () => {},
    forget: () => {},
  };
  return { target, shown, notices };
}

describe("removing a profile or withdrawing an invite", () => {
  test("once it is gone, the list is read again", async () => {
    fakeApi({ "DELETE /api/people/grace": { status: 204 }, "GET /api/people": { body: list } });
    const { target, shown, notices } = screen();
    expect(await remove("/api/people/grace", target)).toBe(true);
    expect(shown).toEqual([list]);
    expect(notices).toEqual([]);
  });

  async function refused(status: number) {
    const api = fakeApi({ "DELETE /api/people/ada": { status }, "GET /api/people": { body: list } });
    const { target, shown, notices } = screen();
    expect(await remove("/api/people/ada", target)).toBe(false);
    expect(shown).toEqual([]);
    expect(api.sent("GET", "/api/people")).toHaveLength(0);
    return notices;
  }

  test("removing the last profile that can sign in says why it stays", async () => {
    expect(await refused(409)).toEqual([lastProfile]);
  });

  test("a failed change says nothing was changed", async () => {
    expect(await refused(500)).toEqual([unchanged]);
  });

  test("without an answer it says so and shows what was saved", async () => {
    fakeApi({
      "DELETE /api/people/ada": () => Promise.reject(new TypeError("dropped")),
      "GET /api/people": { body: list },
    });
    const { target, shown, notices } = screen();
    expect(await remove("/api/people/ada", target)).toBe(false);
    expect(notices).toEqual([unconfirmed]);
    expect(shown).toEqual([list]);
  });

  test("a signed-out caller is sent to sign in", async () => {
    const api = fakeApi({ "DELETE /api/people/ada": { status: 401 } });
    expect(await remove("/api/people/ada", screen().target)).toBe(false);
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
  });
});
