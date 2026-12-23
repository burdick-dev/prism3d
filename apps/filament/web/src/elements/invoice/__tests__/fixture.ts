import { screen } from "@testing-library/dom";
import { mount } from "../../../__tests__/fixture";
import { appHref } from "../../../app-path";
import { review } from "../../../invoice/__tests__/samples";

export const REVIEW = "POST /api/filament/invoices/review";
export const IMPORT = "POST /api/filament/invoices/import";
export const READ_AI = "POST /api/ai/invoices/read";
export const FOUND = "POST /api/filament/invoices/review/found";
export const CHOICES = "GET /api/ai/models/invoice";
export const PROVIDERS = "GET /api/ai/providers";
export const PLACES = "GET /api/filament/places";
export const pageTitle = (name: string) => screen.findByRole("heading", { name, level: 1 });
export const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
export const article = (at: string) => screen.getByRole("article", { name: `Line ${at}` });
export const panel = (name: string) => screen.getByRole("region", { name });
export const pdf = () => new File(["%PDF-1.7 invented"], "invoice.pdf", { type: "application/pdf" });
export const photo = () => new File(["invented photo"], "receipt.jpg", { type: "image/jpeg" });
export const chooser = () => screen.getByLabelText<HTMLInputElement>("Choose file");
export type Routes = NonNullable<Parameters<typeof mount>[1]>;
export type Options = NonNullable<Parameters<typeof mount>[2]>;
type User = Awaited<ReturnType<typeof mount>>["user"];

export async function open(routes: Routes = {}, options: Options = {}) {
  const opened = await mount(
    "filament-invoice",
    {
      [REVIEW]: { body: review },
      [CHOICES]: { body: { preferred: null, backup: null } },
      [PROVIDERS]: { body: { providers: [], keeps_keys: true } },
      [PLACES]: { body: { places: [], not_placed: [] } },
      ...routes,
    },
    {
      ...options,
      beforeMount(api) {
        window.history.replaceState(null, "", appHref("/filament/invoice"));
        options.beforeMount?.(api);
      },
    },
  );
  await pageTitle("Add from invoice");
  return opened;
}

export async function choose(user: User, file = pdf()) {
  await user.upload(chooser(), file);
}

export async function openReview(routes: Routes = {}, options?: Options) {
  const opened = await open(routes, options);
  await choose(opened.user);
  await pageTitle("Review purchase");
  return opened;
}
