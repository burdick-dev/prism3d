import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { signInError } from "../flow";
import { ask, assertionJson, attestationJson, bytes, text } from "../passkey";
import { SignIn } from "../sign-in";

// The browser's own passkey prompt is not faked here: the Playwright suite drives it with a virtual
// authenticator (e2e/passkeys.spec.ts). These tests cover what happens before the prompt, and the
// conversions either side of it.

const buffer = (...values: number[]) => new Uint8Array(values).buffer;

/** A credential as the browser hands it over: plain data, read by the conversions under test. */
function credential(response: object) {
  return {
    id: "AQI",
    rawId: buffer(1, 2),
    type: "public-key",
    response,
    getClientExtensionResults: () => ({}),
  } as unknown as PublicKeyCredential;
}

function setUp(join: { status: number; body?: unknown }) {
  window.history.replaceState(null, "", "/login");
  const api = fakeApi({
    "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: true } },
    "POST /login/passkey/join/options": join,
  });
  render(<SignIn />);
  return api;
}

async function submitSetup(code: string) {
  fireEvent.change(await screen.findByRole("textbox", { name: "Setup code" }), { target: { value: code } });
  fireEvent.change(screen.getByRole("textbox", { name: "Your name" }), { target: { value: "Ada" } });
  fireEvent.click(screen.getByRole("button", { name: "Set up with a passkey" }));
}

describe("passkeys on the sign-in page", () => {
  test("a code that no longer works is explained before any passkey is made", async () => {
    const api = setUp({ status: 409, body: { error: "code" } });
    await submitSetup("OLD");

    expect((await screen.findByRole("alert")).textContent).toBe(signInError("code") ?? "");
    expect(nth(api.sent("POST", "/login/passkey/join/options"), 0).body).toEqual({ code: "OLD", name: "Ada" });
    expect(api.sent("POST", "/login/passkey/join")).toHaveLength(0);
    expect(api.navigations()).toEqual([]);
  });

  test("an answer with no passkey options says so, and the button works again", async () => {
    const api = setUp({ status: 200, body: {} });
    await submitSetup("7KQM-2RX9");

    expect((await screen.findByRole("alert")).textContent).toBe(signInError("unavailable") ?? "");
    expect((screen.getByRole("button", { name: "Set up with a passkey" }) as HTMLButtonElement).disabled).toBe(false);
    expect(api.navigations()).toEqual([]);
  });
});

describe("adding a device on the sign-in page", () => {
  test("is offered folded away, and a code that no longer works is explained before any passkey is made", async () => {
    window.history.replaceState(null, "", "/login");
    const api = fakeApi({
      "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: false } },
      "POST /login/passkey/add/options": { status: 409, body: { error: "code" } },
    });
    render(<SignIn />);
    const code = await screen.findByRole("textbox", { name: "Device or recovery code" });
    expect(code.closest("details")?.open).toBe(false);
    fireEvent.change(code, { target: { value: "OLD" } });
    fireEvent.click(screen.getByRole("button", { name: "Add a passkey" }));

    expect((await screen.findByRole("alert")).textContent).toBe(signInError("code") ?? "");
    expect(nth(api.sent("POST", "/login/passkey/add/options"), 0).body).toEqual({ code: "OLD" });
    expect(api.sent("POST", "/login/passkey/add")).toHaveLength(0);
    expect(api.navigations()).toEqual([]);
  });

  test("is not offered where passkeys are not", async () => {
    fakeApi({
      "GET /api/sign-in": {
        body: {
          passkeys: false,
          providers: [
            { id: "p1", name: "A" },
            { id: "p2", name: "B" },
          ],
          setup: false,
        },
      },
    });
    render(<SignIn />);
    await screen.findByRole("link", { name: "Continue with A" });
    expect(screen.queryByText("Adding a device?")).toBeNull();
  });
});

describe("passkey conversions", () => {
  test("base64url text and bytes turn into each other", () => {
    expect([...bytes("AAEC")]).toEqual([0, 1, 2]);
    expect([...bytes("-_8")]).toEqual([251, 255]);
    expect(text(buffer(251, 255))).toBe("-_8");
    expect(text(new Uint8Array([9, 0, 1, 2]).subarray(1))).toBe("AAEC");
  });

  test("a signed challenge goes back as the server reads it", () => {
    const signed = credential({
      authenticatorData: buffer(3),
      clientDataJSON: buffer(4),
      signature: buffer(5),
      userHandle: buffer(6),
    });
    expect(assertionJson(signed)).toEqual({
      id: "AQI",
      rawId: "AQI",
      type: "public-key",
      response: { authenticatorData: "Aw", clientDataJSON: "BA", signature: "BQ", userHandle: "Bg" },
      clientExtensionResults: {},
    });
  });

  test("a new passkey goes back with its attestation and transports", () => {
    const made = credential({
      attestationObject: buffer(7),
      clientDataJSON: buffer(8),
      getTransports: () => ["internal"],
    });
    expect(attestationJson(made)).toEqual({
      id: "AQI",
      rawId: "AQI",
      type: "public-key",
      response: { attestationObject: "Bw", clientDataJSON: "CA", transports: ["internal"] },
      clientExtensionResults: {},
    });
  });

  test("a closed prompt is no credential rather than an error", async () => {
    expect(await ask(() => Promise.reject(new DOMException("closed", "NotAllowedError")))).toBe("cancelled");
    expect(await ask(() => Promise.resolve(null))).toBe("cancelled");
    expect(await ask(() => Promise.reject(new DOMException("timed out", "AbortError")))).toBe("cancelled");
  });

  test("a prompt refused for this address, or for another reason, says so rather than that it was closed", async () => {
    expect(await ask(() => Promise.reject(new DOMException("not localhost", "SecurityError")))).toBe("address");
    expect(await ask(() => Promise.reject(new TypeError("bad options")))).toBe("browser");
    expect(await ask(() => Promise.reject(new DOMException("no", "NotSupportedError")))).toBe("browser");
  });
});
