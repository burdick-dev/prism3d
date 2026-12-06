export type SignInChoice = {
  id: string;
  name: string;
};

const failed = "Sign-in did not finish. Nothing was saved. Try again.";

export function signInError(error: string | null): string | null {
  if (error === "denied" || error === "unavailable") return failed;
  return null;
}

export function signInStart(id: string, next: string): string {
  const params = new URLSearchParams({ provider: id, next });
  return `/login/start?${params.toString()}`;
}

export function loginPath(next: string): string {
  return `/login?next=${encodeURIComponent(next)}`;
}

export function shouldSkipSignIn(count: number, error: string | null, stay: boolean): boolean {
  return count === 1 && error === null && !stay;
}
