import type { Session } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { projectsFixture } from "../../../screen/__tests__/fixture";
import type { DiscoverSettings, SearchProvider } from "../../../settings/discover/api";
import { element } from "../discover";

function provider(id: string, name: string, has_api_key: boolean): SearchProvider {
  return {
    id,
    name,
    has_api_key,
    key_url: null,
    terms_url: null,
    key_needs_replacement: false,
    connection_revision: "1",
    checked_at: null,
    connection_error: null,
  };
}

export const searxng = provider("searxng", "SearXNG", false);
export const brave = provider("brave", "Brave Search", true);
export const settings: DiscoverSettings = {
  providers: [searxng, brave],
  default_provider: "brave",
  credentials_available: true,
  communities: [
    { domain: "makerworld.com", name: "MakerWorld", custom: false },
    { domain: "models.example", name: "Model Club", custom: true },
  ],
};

export const settingsPath = "/api/projects/discover/settings";
export const enginesPath = "/api/projects/discover/searxng";
export const searchPath = "/api/projects/discover/search";
export const libraryPath = "/api/projects/library";
export const preview = "https://imgs.search.brave.com/fixture-1";
export const secondPreview = "https://imgs.search.brave.com/fixture-2";
export const first = {
  title: "Spool guide",
  url: "https://makerworld.com/en/models/1#profileId-22",
  domain: "makerworld.com",
};
export const second = { title: "Tool clip", url: "https://models.example/tool-clip", domain: "models.example" };

export function page(results: unknown[], next_page: number | null = null) {
  return { body: { results, partial: false, next_page } };
}

export function mount(
  routes: Parameters<typeof projectsFixture>[0] = {},
  session?: Session | null,
  ingressPath?: string,
) {
  const fixture = projectsFixture(
    {
      [`GET ${settingsPath}`]: { body: settings },
      [`GET ${enginesPath}`]: { body: { available: ["Engine One", "Engine Two"], selected: ["Engine One"] } },
      [`GET ${libraryPath}`]: { body: { storage_configured: true, projects: [] } },
      [`POST ${searchPath}`]: page([first]),
      ...routes,
    },
    {
      path: "/library/discover",
      ...(session !== undefined ? { session } : {}),
      ...(ingressPath ? { ingressPath } : {}),
    },
  );
  return {
    ...fixture,
    tagged: fixture.mount("projects-discover", element),
    searches: () => fixture.sent("POST", searchPath).map(({ body }) => body),
  };
}

export const providerPicker = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Search with" });
export const searchButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "Search" });
export const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

export async function typeQuery(value: string) {
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  fireEvent.input(input, { target: { value } });
  return input;
}

export async function submit(value: string) {
  await typeQuery(value);
  await waitFor(() => expectEnabled(searchButton()));
  fireEvent.submit(screen.getByRole("form", { name: "Discover search" }));
}

function expectEnabled(button: HTMLButtonElement) {
  if (button.disabled) throw new Error("Search is disabled");
}
