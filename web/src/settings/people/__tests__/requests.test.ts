import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { lastProfile, type People, type ShownCode, unchanged, unconfirmed, unreadDeviceCode } from "../people";
import { makeCode, remove, rename, type Screen } from "../requests";

const list: People = {
  you: "ada",
  people: [
    {
      id: "ada",
      name: "Ada",
      sign_ins: [],
      passkeys: [],
      access_version: 0,
      printer_ids: null,
      suspended: false,
      workshop_role: "admin",
    },
  ],
  invites: [],
};

/** A screen that records what it was asked to show. */
function screen() {
  const shown: People[] = [];
  const notices: string[] = [];
  const codes: ShownCode[] = [];
  const target: Screen = {
    show: (body) => shown.push(body),
    setError: () => {},
    setNotice: (notice) => notices.push(notice),
    setCreated: () => {},
    setCode: (code) => {
      if (code) codes.push(code);
    },
    forget: () => {},
  };
  return { target, shown, notices, codes };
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

describe("device and recovery codes", () => {
  test("a code that was made but could not be read says to make another", async () => {
    fakeApi({ "POST /api/people/device-code": { status: 201 } });
    const { target, notices, codes } = screen();
    await makeCode("you", target);
    expect(notices).toEqual([unreadDeviceCode]);
    expect(codes).toEqual([]);
  });

  test("without an answer it says so and reads the list again", async () => {
    fakeApi({
      "POST /api/people/grace/recovery-code": () => Promise.reject(new TypeError("dropped")),
      "GET /api/people": { body: list },
    });
    const { target, shown, notices } = screen();
    await makeCode("grace", target);
    expect(notices).toEqual([unconfirmed]);
    expect(shown).toEqual([list]);
  });

  test("for someone already removed, it reads the list again and shows no code", async () => {
    fakeApi({ "POST /api/people/grace/recovery-code": { status: 404 }, "GET /api/people": { body: list } });
    const { target, shown, notices, codes } = screen();
    await makeCode("grace", target);
    expect([shown, notices, codes]).toEqual([[list], [], []]);
  });

  test("a signed-out caller is sent to sign in", async () => {
    const api = fakeApi({ "POST /api/people/device-code": { status: 401 } });
    await makeCode("you", screen().target);
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
  });
});

describe("renaming a passkey", () => {
  test("a passkey already removed is not renamed, and the list is read again", async () => {
    fakeApi({ "PATCH /api/people/passkeys/k1": { status: 404 }, "GET /api/people": { body: list } });
    const { target, shown, notices } = screen();
    expect(await rename("k1", "Laptop", target)).toBe(false);
    expect([shown, notices]).toEqual([[list], []]);
  });

  test("a failed rename says nothing changed; a lost answer says it could not be confirmed", async () => {
    fakeApi({ "PATCH /api/people/passkeys/k1": { status: 500 }, "GET /api/people": { body: list } });
    const failed = screen();
    expect(await rename("k1", "Laptop", failed.target)).toBe(false);
    expect(failed.notices).toEqual([unchanged]);
    fakeApi({
      "PATCH /api/people/passkeys/k1": () => Promise.reject(new TypeError("dropped")),
      "GET /api/people": { body: list },
    });
    const lost = screen();
    expect(await rename("k1", "Laptop", lost.target)).toBe(false);
    expect(lost.notices).toEqual([unconfirmed]);
  });

  test("a signed-out caller is sent to sign in", async () => {
    const api = fakeApi({ "PATCH /api/people/passkeys/k1": { status: 401 } });
    expect(await rename("k1", "Laptop", screen().target)).toBe(false);
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
  });
});
