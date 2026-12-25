import { readFileSync } from "node:fs";
import { join } from "node:path";
import { articles } from "../../../../catalog.ts";

export function getStaticPaths() {
  return articles.flatMap(({ id, images, folder }) => {
    const [app, slug] = id.split(".");
    return [...new Set(images)].map((image) => ({
      params: { app, slug, image },
      props: { path: join(folder, image) },
    }));
  });
}

export function GET({ props }: { readonly props: { readonly path: string } }) {
  return new Response(readFileSync(props.path));
}
