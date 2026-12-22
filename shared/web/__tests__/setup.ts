import { GlobalRegistrator } from "@happy-dom/global-registrator";
import { stylesheetReplies } from "./asset-api";

GlobalRegistrator.register({
  url: "http://localhost/",
  settings: {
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
