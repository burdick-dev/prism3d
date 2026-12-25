import { createServer } from "@msw/serve";
import { exportJWK, generateKeyPair, SignJWT } from "jose";
import { HttpResponse, http } from "msw/http";

// Printers are added at 9090, inside the sandbox. The browser reaches the issuer from outside, where
// each sandbox needs a port of its own.
const printerPort = 9090;
const issuerPort = Number(process.env["ISSUER_PORT"] ?? printerPort);
const issuer = `http://127.0.0.1:${issuerPort}`;
const clientSecret = "sandbox-secret";
const printerToken = "sandbox-token";
const { publicKey, privateKey } = await generateKeyPair("RS256");
const jwk = await exportJWK(publicKey);
jwk.kid = "sandbox";
jwk.alg = "RS256";
jwk.use = "sig";

const nonces = new Map<string, string>();

/**
 * The fake printers, by API key: one printing with its chamber light off, one idle, whose
 * heaters can be set, and one printing a file whose name is too long for a phone-width card.
 * That one also has fans with names wider than a card: one that can be set, and one whose
 * name ("+") can't go into G-code, so it is only read.
 */
const printers: Record<string, { job: string; light: boolean; file?: string; fans?: Record<string, number> }> = {
  [printerToken]: { job: "printing", light: false },
  "controls-fixture": { job: "printing", light: false },
  "idle-token": { job: "standby", light: false },
  "layer-fixture": { job: "standby", light: false, file: "Vase.gcode" },
  "long-job-token": {
    job: "printing",
    light: false,
    file: "enclosure-lid-with-hinges-and-cable-pass-through-v12-final.gcode",
    fans: {
      fan: 0.5,
      "fan_generic rear_electronics_enclosure_circulation_and_cable_chain_exhaust_fan": 1,
      "fan_generic mainboard+power_supply_enclosure_cooling_and_cable_chain_exhaust_fan": 0.3,
    },
  },
};

let layer = 0;

function printerFor(request: Request) {
  return printers[request.headers.get("x-api-key") ?? ""];
}

const handlers = [
  http.get("/health", () => HttpResponse.text("ok")),
  http.post("/fixtures/layer/:number", ({ params }) => {
    layer = Number(params.number);
    printers["layer-fixture"].job = layer === 0 ? "standby" : layer > 4 ? "complete" : "printing";
    return HttpResponse.json({ layer });
  }),
  http.get("/.well-known/openid-configuration", () =>
    HttpResponse.json({
      issuer,
      authorization_endpoint: `${issuer}/authorize`,
      token_endpoint: `${issuer}/token`,
      jwks_uri: `${issuer}/jwks`,
      token_endpoint_auth_methods_supported: ["client_secret_post"],
    }),
  ),
  http.get("/jwks", () => HttpResponse.json({ keys: [jwk] })),
  http.get("/authorize", ({ request }) => {
    const url = new URL(request.url);
    const redirect = url.searchParams.get("redirect_uri");
    const state = url.searchParams.get("state");
    const nonce = url.searchParams.get("nonce");
    if (!redirect || !state || !nonce) return new HttpResponse(null, { status: 400 });
    const code = crypto.randomUUID();
    nonces.set(code, nonce);
    const back = new URL(redirect);
    back.searchParams.set("code", code);
    back.searchParams.set("state", state);
    return HttpResponse.redirect(back, 302);
  }),
  http.post("/token", async ({ request }) => {
    const body = await request.formData();
    if (body.get("client_secret") !== clientSecret) return new HttpResponse(null, { status: 401 });
    const code = body.get("code");
    const nonce = typeof code === "string" ? nonces.get(code) : undefined;
    if (!nonce) return new HttpResponse(null, { status: 400 });
    const idToken = await new SignJWT({ nonce, name: "Ada" })
      .setProtectedHeader({ alg: "RS256", kid: "sandbox" })
      .setIssuer(issuer)
      .setAudience("sandbox")
      .setSubject("user-1")
      .setExpirationTime("10m")
      .sign(privateKey);
    return HttpResponse.json({ id_token: idToken, access_token: "access" });
  }),
  http.post("/printer/print/:action", ({ request, params }) => {
    const printer = printerFor(request);
    if (!printer) return new HttpResponse(null, { status: 401 });
    const next: Record<string, string> = { pause: "paused", resume: "printing", cancel: "cancelled" };
    const job = next[String(params.action)];
    if (!job) return new HttpResponse(null, { status: 404 });
    printer.job = job;
    return HttpResponse.json({ result: "ok" });
  }),
  http.post("/printer/gcode/script", ({ request }) => {
    const printer = printerFor(request);
    if (!printer) return new HttpResponse(null, { status: 401 });
    const script = new URL(request.url).searchParams.get("script") ?? "";
    printer.light = script.includes("WHITE=1");
    return HttpResponse.json({ result: "ok" });
  }),
  http.get("/server/info", () =>
    HttpResponse.json({
      result: { klippy_state: "ready", components: ["database", "authorization"] },
    }),
  ),
  http.get("/printer/objects/list", ({ request }) => {
    const printer = printerFor(request);
    if (!printer) return new HttpResponse(null, { status: 401 });
    return HttpResponse.json({
      result: {
        objects: [
          "print_stats",
          "virtual_sdcard",
          "heater_bed",
          "toolhead",
          "extruder",
          "extruder1",
          "extruder2",
          "extruder3",
          "temperature_sensor cavity",
          "print_task_config",
          "led cavity_led",
          ...Object.keys(printer.fans ?? {}),
        ],
      },
    });
  }),
  http.get("/printer/objects/query", ({ request }) => {
    const printer = printerFor(request);
    if (!printer) return new HttpResponse(null, { status: 401 });
    const url = new URL(request.url);
    if (url.searchParams.has("extruder")) {
      return HttpResponse.json({
        result: {
          status: {
            extruder: { temperature: 25, target: 0 },
            extruder1: { temperature: 26, target: 0 },
            extruder2: { temperature: 27, target: 0 },
            extruder3: { temperature: 28, target: 0 },
            toolhead: { extruder: "extruder2" },
            heater_bed: { temperature: 24 },
            "temperature_sensor cavity": { temperature: 23 },
            "led cavity_led": { color_data: [[0, 0, 0, printer.light ? 1 : 0]] },
            print_task_config: {
              filament_exist: [true, false, false, false],
              filament_type: ["PLA", "NONE", "NONE", "NONE"],
              filament_color_rgba: ["FF8800FF", "FFFFFFFF", "FFFFFFFF", "FFFFFFFF"],
            },
            ...Object.fromEntries(Object.entries(printer.fans ?? {}).map(([name, speed]) => [name, { speed }])),
          },
        },
      });
    }
    return HttpResponse.json({
      result: {
        status: {
          print_stats: {
            state: printer.job,
            filename: printer.file ?? "bracket.gcode",
            print_duration: 600,
            // Layer one has progress and a frame but no physical print yet.
            filament_used: printer === printers["layer-fixture"] && layer >= 2 ? 12 : undefined,
            info: { current_layer: printer === printers["layer-fixture"] ? layer : null },
          },
          virtual_sdcard: { progress: 0.4 },
        },
      },
    });
  }),
];

for (const port of new Set([printerPort, issuerPort])) createServer(...handlers).listen(port, "0.0.0.0");
