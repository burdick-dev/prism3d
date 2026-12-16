import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { signInError } from "../flow";
import { SignIn } from "../sign-in";

const buffer = (...values: number[]) => new Uint8Array(values).buffer;

/** A browser's passkey prompt: it records what the page asked for, and answers or is closed. */
function fakePasskeys() {
  const asked: { get: CredentialRequestOptions[]; create: CredentialCreationOptions[] } = { get: [], create: [] };
  let closed = false;
  const credential = (response: object) => ({
    id: "AQI",
    rawId: buffer(1, 2),
    type: "public-key",
    response,
    getClientExtensionResults: () => ({}),
  });
  Object.defineProperty(navigator, "credentials", {
    configurable: true,
    value: {
      get: async (options: CredentialRequestOptions) => {
        asked.get.push(options);
        if (closed) throw new DOMException("closed", "NotAllowedError");
        return credential({
          authenticatorData: buffer(3),
          clientDataJSON: buffer(4),
          signature: buffer(5),
          userHandle: buffer(6),
        });
      },
      create: async (options: CredentialCreationOptions) => {
        asked.create.push(options);
        return credential({
          attestationObject: buffer(7),
          clientDataJSON: buffer(8),
          getTransports: () => ["internal"],
        });
      },
    },
  });
  return {
    asked,
    close: () => {
      closed = true;
    },
  };
}

afterEach(() => {
  Reflect.deleteProperty(navigator, "credentials");
});

function workshop(setup = false) {
  return fakeApi({
    "GET /api/sign-in": { body: { passkeys: true, providers: [{ id: "p1", name: "Workshop" }], setup } },
    "POST /login/passkey/options": { body: { publicKey: { challenge: "AAEC", rpId: "localhost" } } },
    "POST /login/passkey": { status: 204 },
    "POST /login/passkey/join/options": {
      body: { publicKey: { challenge: "AAEC", rp: { id: "localhost" }, user: { id: "CQ", name: "Ada" } } },
    },
    "POST /login/passkey/join": { status: 204 },
  });
}

describe("passkeys on the sign-in page", () => {
  test("stays on the page with one provider, and signs in with a passkey to the return path", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const passkeys = fakePasskeys();
    const api = workshop();
    render(<SignIn />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign in with a passkey" }));

    await waitFor(() => expect(api.navigations()).toEqual(["/settings"]));
    const challenge = passkeys.asked.get[0].publicKey?.challenge as Uint8Array;
    expect([...challenge]).toEqual([0, 1, 2]);
    expect(api.sent("POST", "/login/passkey")[0].body).toEqual({
      id: "AQI",
      rawId: "AQI",
      type: "public-key",
      response: { authenticatorData: "Aw", clientDataJSON: "BA", signature: "BQ", userHandle: "Bg" },
      clientExtensionResults: {},
    });
  });

  test("after a passkey, never follows a return address off this site", async () => {
    window.history.replaceState(null, "", "/login?next=javascript:alert(1)");
    fakePasskeys();
    const api = workshop();
    render(<SignIn />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign in with a passkey" }));

    await waitFor(() => expect(api.navigations()).toEqual(["/"]));
  });

  test("when the prompt is closed, says so and goes nowhere", async () => {
    const passkeys = fakePasskeys();
    passkeys.close();
    const api = workshop();
    render(<SignIn />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign in with a passkey" }));

    expect((await screen.findByRole("alert")).textContent).toBe(signInError("cancelled") ?? "");
    expect(api.sent("POST", "/login/passkey")).toHaveLength(0);
    expect(api.navigations()).toEqual([]);
  });

  test("sets up the workshop with the code, the name and a passkey made here", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const passkeys = fakePasskeys();
    const api = workshop(true);
    render(<SignIn />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Setup code" }), { target: { value: "7KQM-2RX9" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Your name" }), { target: { value: "Ada" } });
    fireEvent.click(screen.getByRole("button", { name: "Set up with a passkey" }));

    await waitFor(() => expect(api.navigations()).toEqual(["/settings"]));
    expect(api.sent("POST", "/login/passkey/join/options")[0].body).toEqual({ code: "7KQM-2RX9", name: "Ada" });
    const user = passkeys.asked.create[0].publicKey?.user.id as Uint8Array;
    expect([...user]).toEqual([9]);
    expect(api.sent("POST", "/login/passkey/join")[0].body).toEqual({
      credential: {
        id: "AQI",
        rawId: "AQI",
        type: "public-key",
        response: { attestationObject: "Bw", clientDataJSON: "CA", transports: ["internal"] },
        clientExtensionResults: {},
      },
    });
  });

  test("a code that no longer works is explained before any passkey is made", async () => {
    const passkeys = fakePasskeys();
    const api = workshop(true);
    api.route("POST /login/passkey/join/options", { status: 409, body: { error: "code" } });
    render(<SignIn />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Setup code" }), { target: { value: "OLD" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Your name" }), { target: { value: "Ada" } });
    fireEvent.click(screen.getByRole("button", { name: "Set up with a passkey" }));

    expect((await screen.findByRole("alert")).textContent).toBe(signInError("code") ?? "");
    expect(passkeys.asked.create).toHaveLength(0);
    expect(api.navigations()).toEqual([]);
  });
});
