// Pagefind writes this module alongside its index *after* Astro has built the pages.
const INDEX = "/pagefind/pagefind.js";

interface Result {
  readonly meta: { readonly title: string; readonly area: string };
  readonly url: string;
  readonly excerpt: string;
  readonly sub_results: readonly { readonly url: string; readonly excerpt: string }[];
}

interface Index {
  search(
    query: string,
    options?: { filters: { scope: string } },
  ): Promise<{
    readonly results: readonly { data(): Promise<Result> }[];
  }>;
}

function text(tag: string, value: string) {
  const element = document.createElement(tag);
  element.textContent = value;
  return element;
}

function link(page: Result) {
  // An operation's introduction can mention the same field as its collapsed
  // parameter table. Prefer the matching definition over a link to the top.
  const first = page.sub_results[0] ?? page;
  const match =
    first.url === page.url && page.url.startsWith("/developers/api/")
      ? (page.sub_results.find((section) => section.url.endsWith("#parameters")) ?? first)
      : first;
  const result = document.createElement("a");
  result.href = match.url;
  result.append(
    text("small", page.meta.area),
    text("h2", page.meta.title),
    text("p", match.excerpt.replace(/<\/?mark>/g, "")),
  );
  return result;
}

export async function showResults(
  query: string,
  scope: "all" | "docs" | "developers",
  heading: HTMLElement,
  container: HTMLElement,
) {
  container.setAttribute("aria-busy", "true");
  try {
    const index: Index = await import(/* @vite-ignore */ INDEX);
    const { results } = await index.search(query, scope === "all" ? undefined : { filters: { scope } });
    const pages = await Promise.all(results.map((item) => item.data()));
    const count = pages.length;
    heading.textContent = `${count || "No"} ${count === 1 ? "result" : "results"} for “${query}”`;
    container.replaceChildren(...pages.map(link));
    if (!count) {
      const hint =
        scope === "all"
          ? "Check the spelling or try a different word."
          : "Try All to search both user and developer guides.";
      container.append(text("p", hint));
    }
  } catch {
    heading.textContent = "Search unavailable";
    container.replaceChildren(text("p", "Try searching again."));
    container.setAttribute("role", "alert");
  } finally {
    container.setAttribute("aria-busy", "false");
  }
}
