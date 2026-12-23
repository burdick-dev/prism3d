import { afterEach, expect, test } from "bun:test";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import { addPasskey, ask, bytes, joinWithPasskey, type Prompt, signInWithPasskey, text } from "../passkey";

afterEach(resetFakeApi);

const buffer = (...values: number[]) => new Uint8Array(values).buffer;
const requestOptions = { challenge: "AAEC", rpId: "localhost" };
const creationOptions = {
  challenge: "AAEC",
  rp: { id: "localhost", name: "Prism3D" },
  user: { id: "CQ", name: "Ada", displayName: "Ada" },
  pubKeyCredParams: [{ type: "public-key", alg: -7 }],
};

/** The browser object is only read by the serializer; Chromium exercises the real prompt in `passkeys.spec.ts`. */
function credential(response: object) {
  return {
    id: "AQI",
    rawId: buffer(1, 2),
    type: "public-key",
    response,
    getClientExtensionResults: () => ({}),
  } as unknown as Credential;
}

const assertion = credential({
  authenticatorData: buffer(3),
  clientDataJSON: buffer(4),
  signature: buffer(5),
  userHandle: buffer(6),
});
const attestation = credential({
  attestationObject: buffer(7),
  clientDataJSON: buffer(8),
  getTransports: () => ["internal"],
});

test("binary fields preserve URL-safe encoding and the bounds of a byte view", () => {
  expect([...bytes("-_8")]).toEqual([251, 255]);
  expect(text(buffer(251, 255))).toBe("-_8");
  expect(text(new Uint8Array([9, 0, 1, 2]).subarray(1))).toBe("AAEC");
});

test("sign-in passes the challenge to the browser and submits the serialized assertion to the Host", async () => {
  const path = "/login/passkey";
  const api = fakeApi({
    [`POST ${path}/options`]: { body: { publicKey: requestOptions } },
    [`POST ${path}`]: { status: 204 },
  });
  const prompt: Prompt = {
    async get(options) {
      const key = options?.publicKey;
      expect(key?.challenge).toEqual(new Uint8Array([0, 1, 2]));
      expect(key?.allowCredentials).toEqual([]);
      return assertion;
    },
    async create() {
      throw new Error("Sign-in must not ask the browser to create a passkey");
    },
  };
  expect(await signInWithPasskey(prompt)).toEqual({ kind: "signed-in" });
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([
    {
      id: "AQI",
      rawId: "AQI",
      type: "public-key",
      response: { authenticatorData: "Aw", clientDataJSON: "BA", signature: "BQ", userHandle: "Bg" },
      clientExtensionResults: {},
    },
  ]);
});

test.each(["join", "add"] as const)(
  "%s creates the credential for the Host's user and submits only the attestation",
  async (kind) => {
    const path = `/login/passkey/${kind}`;
    const api = fakeApi({
      [`POST ${path}/options`]: {
        body: {
          publicKey: {
            ...creationOptions,
            excludeCredentials: [{ id: "AQI", type: "public-key" }, { id: "CQ" }, "AQI"],
          },
        },
      },
      [`POST ${path}`]: { status: 204 },
    });
    const prompt: Prompt = {
      async get() {
        throw new Error("Registration must create a key, not ask for an existing key");
      },
      async create(options) {
        const key = options?.publicKey;
        expect(key?.user).toEqual({ id: new Uint8Array([9]), name: "Ada", displayName: "Ada" });
        expect(key?.excludeCredentials).toEqual([{ id: new Uint8Array([1, 2]), type: "public-key" }]);
        return attestation;
      },
    };
    const result = kind === "join" ? await joinWithPasskey("TEST", "Ada", prompt) : await addPasskey("TEST", prompt);
    expect(result).toEqual({ kind: "signed-in" });
    expect(api.sent("POST", `${path}/options`).map(({ body }) => body)).toEqual([
      kind === "join" ? { code: "TEST", name: "Ada" } : { code: "TEST" },
    ]);
    expect(api.sent("POST", path).map(({ body }) => body)).toEqual([
      {
        credential: {
          id: "AQI",
          rawId: "AQI",
          type: "public-key",
          response: { attestationObject: "Bw", clientDataJSON: "CA", transports: ["internal"] },
          clientExtensionResults: {},
        },
      },
    ]);
  },
);

test.each([
  ["NotAllowedError", "cancelled"],
  ["AbortError", "cancelled"],
  ["SecurityError", "address"],
  ["InvalidStateError", "held"],
  ["NotSupportedError", "browser"],
] as const)("a browser %s means %s", async (name, expected) => {
  expect(
    await ask(async () => {
      throw new DOMException("", name);
    }),
  ).toBe(expected);
});

test.each(["/login/passkey", "/login/passkey/join", "/login/passkey/add"])(
  "a closed browser prompt is not sent back to %s",
  async (path) => {
    const api = fakeApi({
      [`POST ${path}/options`]: { body: { publicKey: path.endsWith("/passkey") ? requestOptions : creationOptions } },
    });
    const closed: Prompt = { get: async () => null, create: async () => null };
    const result = path.endsWith("/join")
      ? await joinWithPasskey("TEST", "Ada", closed)
      : path.endsWith("/add")
        ? await addPasskey("TEST", closed)
        : await signInWithPasskey(closed);
    expect(result).toEqual({ kind: "refused", error: "cancelled" });
    expect(api.sent("POST", path)).toEqual([]);
  },
);

test("when the Host refuses the assertion the ceremony returns its error code", async () => {
  fakeApi({
    "POST /login/passkey/options": { body: { publicKey: requestOptions } },
    "POST /login/passkey": { status: 403, body: { error: "unknown" } },
  });
  expect(await signInWithPasskey({ get: async () => assertion, create: async () => null })).toEqual({
    kind: "refused",
    error: "unknown",
  });
});

const invalidCreation = [
  { ...creationOptions, rp: { id: "localhost" } },
  { ...creationOptions, user: { id: "CQ", name: "Ada" } },
  { ...creationOptions, user: undefined },
  { ...creationOptions, pubKeyCredParams: [{ type: "password", alg: -7 }] },
  { ...creationOptions, timeout: "soon" },
];

test.each([
  { path: "/login/passkey", publicKey: { ...requestOptions, rpId: 7 } },
  ...invalidCreation.map((publicKey) => ({ path: "/login/passkey/join", publicKey })),
])("malformed options for $path do not reach the browser or complete the ceremony", async ({ path, publicKey }) => {
  const api = fakeApi({ [`POST ${path}/options`]: { body: { publicKey } } });
  let asked = false;
  const unexpected = async () => {
    asked = true;
    return null;
  };
  const prompt: Prompt = { get: unexpected, create: unexpected };
  const result = path.endsWith("/join")
    ? await joinWithPasskey("TEST", "Ada", prompt)
    : await signInWithPasskey(prompt);
  expect(result).toEqual({ kind: "refused", error: "unavailable" });
  expect(asked).toBe(false);
  expect(api.sent("POST", path)).toEqual([]);
});
