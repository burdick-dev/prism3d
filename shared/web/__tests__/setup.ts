import { afterEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import { stylesheetReplies } from "./asset-api";

GlobalRegistrator.register({
  url: "http://localhost/",
  settings: {
    navigation: { disableChildPageNavigation: true },
    enableCSSFileLoading: true,
    fetch: {
      interceptor: {
        async beforeAsyncRequest({ request, window }) {
          const status = await (stylesheetReplies.get(new URL(request.url).pathname) ?? 404);
          return new window.Response("p { color: inherit; }", { status, headers: { "content-type": "text/css" } });
        },
      },
    },
  },
});

afterEach(() => {
  document.body.replaceChildren();
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
  sessionStorage.clear();
  window.history.replaceState(null, "", "/");
});
