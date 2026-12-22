import { Banner } from "../../ui";

type Props = { message?: string | undefined; code?: string | undefined; status?: string | undefined };

/** What a file dialog says about its attempt: the problem, with a code naming it, or that it is being sent. */
export function FormFeedback({ message, code, status }: Props) {
  return (
    <>
      {message && <Banner code={code}>{message}</Banner>}
      {status && (
        <p role="status" data-state="pending">
          {status}
        </p>
      )}
    </>
  );
}
