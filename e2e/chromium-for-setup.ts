import { chromium } from "@playwright/test";

/** Use the same Chromium as the test workers, including a separately hosted browser. */
export function chromiumForSetup() {
  const endpoint = process.env["PW_TEST_CONNECT_WS_ENDPOINT"];
  return endpoint
    ? chromium.connect(endpoint, { exposeNetwork: process.env["PW_TEST_CONNECT_EXPOSE_NETWORK"] ?? "" })
    : chromium.launch();
}
