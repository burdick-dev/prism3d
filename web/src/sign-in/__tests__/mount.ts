import { mountSignIn } from "../../../../host/web/src/sign-in/mount";

const mounted = new Set<HTMLElement>();

export function unmount() {
  for (const element of mounted) element.remove();
  mounted.clear();
}

export function mount(product?: "filament") {
  const root = document.createElement("div");
  document.body.append(root);
  mounted.add(root);
  const element = mountSignIn(root, product);
  mounted.add(element);
  return element;
}

export function asInput(node: HTMLElement) {
  if (!(node instanceof HTMLInputElement)) throw new Error("Expected an input");
  return node;
}

export function asButton(node: HTMLElement) {
  if (!(node instanceof HTMLButtonElement)) throw new Error("Expected a button");
  return node;
}
