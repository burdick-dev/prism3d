import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { addPasskey, joinWithPasskey, type Prompt, signInWithPasskey } from "../passkey";

// The ceremonies take the browser's prompt as an argument; here it is a stand-in that records what
// it was asked and answers like a browser. Whether a real browser accepts those options is the
// Playwright suite's to show (e2e/passkeys.spec.ts).

const buffer = (...values: number[]) => new Uint8Array(values).buffer;

function credential(response: object) {
  return {
    id: "AQI",
    rawId: buffer(1, 2),
    type: "public-key",
    response,
    getClientExtensionResults: () => ({}),
  } as unknown as Credential;
}

function prompt(answer: "yes" | "closed") {
  const asked: { get: CredentialRequestOptions[]; create: CredentialCreationOptions[] } = { get: [], create: [] };
  const stand: Prompt = {
    get: async (options) => {
      asked.get.push(options ?? {});
      if (answer === "closed") throw new DOMException("closed", "NotAllowedError");
      return credential({
        authenticatorData: buffer(3),
        clientDataJSON: buffer(4),
        signature: buffer(5),
        userHandle: buffer(6),
      });
    },
    create: async (options) => {
      asked.create.push(options ?? {});
      if (answer === "closed") throw new DOMException("closed", "NotAllowedError");
      return credential({
        attestationObject: buffer(7),
        clientDataJSON: buffer(8),
        getTransports: () => ["internal"],
      });
    },
  };
  return { asked, stand };
}

describe("passkey ceremonies", () => {
  test("signing in turns the challenge into bytes and sends the signed answer back", async () => {
    const api = fakeApi({
      "POST /login/passkey/options": { body: { publicKey: { challenge: "AAEC", rpId: "localhost" } } },
      "POST /login/passkey": { status: 204 },
    });
    const { asked, stand } = prompt("yes");
    expect(await signInWithPasskey(stand)).toEqual({ kind: "signed-in" });
    const request = nth(asked.get, 0).publicKey;
    expect(request ? [...(request.challenge as Uint8Array)] : null).toEqual([0, 1, 2]);
    expect(request?.allowCredentials).toEqual([]);
    expect(nth(api.sent("POST", "/login/passkey"), 0).body).toEqual({
      id: "AQI",
      rawId: "AQI",
      type: "public-key",
      response: { authenticatorData: "Aw", clientDataJSON: "BA", signature: "BQ", userHandle: "Bg" },
      clientExtensionResults: {},
    });
  });

  test("a closed prompt sends nothing and says so", async () => {
    const api = fakeApi({
      "POST /login/passkey/options": { body: { publicKey: { challenge: "AAEC", rpId: "localhost" } } },
    });
    expect(await signInWithPasskey(prompt("closed").stand)).toEqual({ kind: "refused", error: "cancelled" });
    expect(api.sent("POST", "/login/passkey")).toHaveLength(0);
  });

  test("a refused answer is explained in the server's word", async () => {
    fakeApi({
      "POST /login/passkey/options": { body: { publicKey: { challenge: "AAEC", rpId: "localhost" } } },
      "POST /login/passkey": { status: 403, body: { error: "unknown" } },
    });
    expect(await signInWithPasskey(prompt("yes").stand)).toEqual({ kind: "refused", error: "unknown" });
  });

  test("joining makes a passkey for the user the server names and sends it with the code's ceremony", async () => {
    const api = fakeApi({
      "POST /login/passkey/join/options": {
        body: { publicKey: { challenge: "AAEC", rp: { id: "localhost" }, user: { id: "CQ", name: "Ada" } } },
      },
      "POST /login/passkey/join": { status: 204 },
    });
    const { asked, stand } = prompt("yes");
    expect(await joinWithPasskey("7KQM-2RX9", "Ada", stand)).toEqual({ kind: "signed-in" });
    expect(nth(api.sent("POST", "/login/passkey/join/options"), 0).body).toEqual({ code: "7KQM-2RX9", name: "Ada" });
    const creation = nth(asked.create, 0).publicKey;
    expect(creation ? [...(creation.user.id as Uint8Array)] : null).toEqual([9]);
    expect(nth(api.sent("POST", "/login/passkey/join"), 0).body).toEqual({
      credential: {
        id: "AQI",
        rawId: "AQI",
        type: "public-key",
        response: { attestationObject: "Bw", clientDataJSON: "CA", transports: ["internal"] },
        clientExtensionResults: {},
      },
    });
  });

  test("a closed prompt while joining makes no profile", async () => {
    const api = fakeApi({
      "POST /login/passkey/join/options": {
        body: { publicKey: { challenge: "AAEC", rp: { id: "localhost" }, user: { id: "CQ", name: "Ada" } } },
      },
    });
    expect(await joinWithPasskey("7KQM-2RX9", "Ada", prompt("closed").stand)).toEqual({
      kind: "refused",
      error: "cancelled",
    });
    expect(api.sent("POST", "/login/passkey/join")).toHaveLength(0);
  });

  test("adding a device sends only the code, then the new passkey to the add ceremony", async () => {
    const held = [{ type: "public-key", id: "AQI" }];
    const api = fakeApi({
      "POST /login/passkey/add/options": {
        body: {
          publicKey: {
            challenge: "AAEC",
            rp: { id: "localhost" },
            user: { id: "CQ", name: "Ada" },
            excludeCredentials: held,
          },
        },
      },
      "POST /login/passkey/add": { status: 204 },
    });
    const { asked, stand } = prompt("yes");
    expect(await addPasskey("7KQM-2RX9", stand)).toEqual({ kind: "signed-in" });
    expect(nth(api.sent("POST", "/login/passkey/add/options"), 0).body).toEqual({ code: "7KQM-2RX9" });
    // The profile's passkeys go to the browser as bytes, so a device holding one makes no other over it.
    const excluded = nth(asked.create, 0).publicKey?.excludeCredentials ?? [];
    expect(excluded.map((one) => [one.type, [...(one.id as Uint8Array)]])).toEqual([["public-key", [1, 2]]]);
    expect(api.sent("POST", "/login/passkey/join")).toHaveLength(0);
    expect((nth(api.sent("POST", "/login/passkey/add"), 0).body as { credential: { id: string } }).credential.id).toBe(
      "AQI",
    );
  });

  test("a device that already holds one of the profile's passkeys is told so, and nothing is sent", async () => {
    const api = fakeApi({
      "POST /login/passkey/add/options": {
        body: { publicKey: { challenge: "AAEC", rp: { id: "localhost" }, user: { id: "CQ", name: "Ada" } } },
      },
    });
    const held: Prompt = {
      get: async () => null,
      create: async () => {
        throw new DOMException("already registered", "InvalidStateError");
      },
    };
    expect(await addPasskey("7KQM-2RX9", held)).toEqual({ kind: "refused", error: "held" });
    expect(api.sent("POST", "/login/passkey/add")).toHaveLength(0);
  });
});
