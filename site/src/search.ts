// Pagefind writes this module alongside its index *after* Astro has built the pages.
const INDEX = "/pagefind/pagefind.js";

interface Result {
  readonly meta: { readonly title: string; readonly area: string };
  readonly url: string;
  readonly excerpt: string;
  readonly sub_results: readonly { readonly url: string; readonly excerpt: string }[];
}

interface Index {
  search(query: string): Promise<{ readonly results: readonly { data(): Promise<Result> }[] }>;
}

function text(tag: string, value: string) {
  const element = document.createElement(tag);
  element.textContent = value;
  return element;
}

function link(page: Result) {
  // Pagefind ranks the matching sections within a page by relevance.
  const match = page.sub_results[0] ?? page;
  const result = document.createElement("a");
  result.href = match.url;
  result.append(
    text("small", page.meta.area),
    text("h2", page.meta.title),
    text("p", match.excerpt.replace(/<\/?mark>/g, "")),
  );
  return result;
}

export async function showResults(query: string, container: HTMLElement) {
  container.setAttribute("aria-busy", "true");
  try {
    const index: Index = await import(/* @vite-ignore */ INDEX);
    const { results } = await index.search(query);
    const pages = await Promise.all(results.map((item) => item.data()));
    const count = pages.length;
    const heading = text("h1", `${count || "No"} ${count === 1 ? "result" : "results"} for “${query}”`);
    container.replaceChildren(heading, ...pages.map(link));
    if (!count) container.append(text("p", "Check the spelling or try a different word."));
  } catch {
    container.replaceChildren(text("h1", "Search unavailable"), text("p", "Try searching again."));
    container.setAttribute("role", "alert");
  } finally {
    container.setAttribute("aria-busy", "false");
  }
}
