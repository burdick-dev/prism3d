import { expect, type Page, test as playwright } from "@playwright/test";
import { type AppOwner, isAppOwner, type PublicationKind } from "./publications";
import { browserOrigin, ownerApiOrigin } from "./settings";

export type ContractHost = {
  readonly page: Page;
  readonly prefix: string;
  open(): Promise<void>;
  openSettings(category?: "general" | "projects", anchor?: "connected-accounts"): Promise<void>;
  write(path: string, data: object): ReturnType<Page["request"]["post"]>;
};

async function signIn(page: Page, origin: string) {
  const login = await page.context().newPage();
  try {
    await login.goto(`${origin}/login`);
    await login.getByRole("link", { name: "Continue with Sandbox" }).click();
    // Verify the session rather than depending on what the release's shell renders.
    await expect(login).toHaveURL(`${origin}/`);
    const response = await login.request.get(`${origin}/api/session/permissions`);
    expect(response.status()).toBe(200);
    expect(await response.json()).toMatchObject({ role: "admin" });
  } finally {
    await login.close();
  }
}

function projectPublication(project: string): { owner: AppOwner; kind: PublicationKind } {
  const [owner, ...publication] = project.split("-");
  const kind = (publication[0] === "settings" ? publication.slice(1) : publication).join("-");
  if (!isAppOwner(owner) || (kind !== "owner" && kind !== "stand-in")) {
    throw new Error(`Unknown conformance project: ${project}`);
  }
  return { owner, kind };
}

const regressions = {
  filament: {
    asset: "filament-spool",
    override: `connectedCallback() {
      this.setAttribute("spool-code", "ZZZZZZZZZZZZ");
      super.connectedCallback();
    }`,
  },
  printers: {
    asset: "printers-card",
    override: `dispatchEvent(event) {
      if (event.type === "printers-card-disclosure") return true;
      return super.dispatchEvent(event);
    }`,
  },
};

async function breakPublication(page: Page, owner: AppOwner, kind: PublicationKind, settings = false) {
  const target = settings ? `${owner}-settings` : owner;
  if (process.env["PRISM3D_CONTRACT_DRIFT"] !== target) return;
  const regression = settings
    ? { asset: target, override: "connectedCallback() { this.style.display = 'none'; super.connectedCallback(); }" }
    : owner === "projects"
      ? undefined
      : regressions[owner];
  if (!regression) return;
  const { asset, override } = regression;
  const path = `/published/${kind}/${owner}/elements/${asset}.js`;
  // Load the same publication with one contract regression, without modifying built or source files.
  await page.route(
    (url) => url.pathname === path && !url.search,
    (route) =>
      route.fulfill({
        contentType: "text/javascript",
        body: `import { element as Base } from ${JSON.stringify(`${path}?original`)};
          export class element extends Base { ${override} }`,
      }),
  );
}

export const test = playwright.extend<{ host: ContractHost }>({
  async host({ page }, use, info) {
    const { owner, kind } = projectPublication(info.project.name);
    const prefix = `/${owner}/${kind}/${info.testId}-${info.retry}-${info.repeatEachIndex}`;
    const ownerOrigin = kind === "owner" && owner !== "projects" ? ownerApiOrigin() : undefined;
    let signedIn: Promise<void> | undefined;
    function authenticate() {
      if (ownerOrigin) signedIn ??= signIn(page, ownerOrigin);
      return signedIn;
    }
    function describe(source: string) {
      info.annotations.push({ type: "publication", description: `${kind} element; ${source}` });
    }
    await use({
      page,
      prefix,
      async open() {
        describe(ownerOrigin ? "actual owner HTTP" : "HTTP-shaped fixture");
        await authenticate();
        await breakPublication(page, owner, kind);
        await page.goto(prefix);
        await page.waitForFunction(() => "contractHost" in window);
      },
      async openSettings(category, anchor) {
        describe("real Settings consumer; HTTP fixtures");
        await breakPublication(page, owner, kind, true);
        const search = category ? `?category=${category}` : "";
        const hash = anchor ? `#${anchor}` : "";
        await page.goto(`${prefix}/contributions/settings${search}${hash}`);
        await page.waitForFunction(() => "contractHost" in window);
      },
      async write(path, data) {
        await authenticate();
        return page.request.post(`${ownerOrigin ?? `${browserOrigin}${prefix}`}${path}`, { data });
      },
    });
  },
});

export const spoolPath = (code: string) => `/api/filament/spools/${encodeURIComponent(code)}`;

export async function createSpool(host: ContractHost) {
  const result = await host.write("/api/filament/spools", {
    custom: {
      from: null,
      values: {
        brand: "Fixture",
        "filament.name": "Matte",
        "filament.material": "PLA",
        "color.name": "Moss sample",
        "color.hex": "#568056",
      },
    },
    bought_as: "spool",
    size: { weight: 1000, diameter: 1.75, refill: false },
    starting_weight_grams: 1000,
    remaining_weight_grams: 799.6,
  });
  expect(result.status()).toBe(201);
  const body: unknown = await result.json();
  if (!body || typeof body !== "object" || !("spools" in body) || !Array.isArray(body.spools)) {
    throw new Error("Spool creation did not return spools");
  }
  const spool: unknown = body.spools[0];
  if (!spool || typeof spool !== "object" || !("code" in spool) || typeof spool.code !== "string") {
    throw new Error("Spool creation did not return a code");
  }
  return spool.code;
}
