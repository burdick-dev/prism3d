import { useCallback, useEffect, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { loginPath } from "../../sign-in/flow";
import { Banner, Button } from "../../ui";
import {
  day,
  inviteLine,
  lastProfile,
  type NewInvite,
  type People as PeopleList,
  type Person,
  outcome,
  signsInWith,
  unchanged,
  unconfirmed,
  unread,
  unreadCode,
} from "./people";
import "./people.css";

const signIn = () => window.location.assign(loginPath("/settings"));

export function People() {
  const [list, setList] = useState<PeopleList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [created, setCreated] = useState<NewInvite | null>(null);
  const [removing, setRemoving] = useState<Person | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    const response = await fetch("/api/people", { credentials: "same-origin" });
    if (response.status === 401) return signIn();
    if (!response.ok) return setError(unread);
    const body = (await response.json()) as PeopleList;
    setList(body);
    // A code stays on screen only while its invite is still open.
    setCreated((shown) => (shown && body.invites.some((open) => open.id === shown.id) ? shown : null));
    setError(null);
  }, []);

  useEffect(() => {
    void load().catch(() => setError(unread));
  }, [load]);

  /** One write at a time; the controls that start one are disabled while it runs. */
  async function write(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } finally {
      setBusy(false);
    }
  }

  async function invite() {
    const response = await fetch("/api/people/invites", { method: "POST", credentials: "same-origin" }).catch(
      () => null,
    );
    if (!response) {
      setNotice(unconfirmed);
      return load().catch(() => setError(unread));
    }
    if (response.status === 401) return signIn();
    if (response.status !== 201) return setNotice(unchanged);
    const made = (await response.json().catch(() => null)) as NewInvite | null;
    if (made) setCreated(made);
    else setNotice(unreadCode);
    await load().catch(() => setError(unread));
  }

  async function remove(path: string): Promise<boolean> {
    const status = await fetch(path, { method: "DELETE", credentials: "same-origin" }).then(
      (response) => response.status,
      () => null,
    );
    const result = outcome(status);
    if (result === "unauthorized") signIn();
    if (result === "last") setNotice(lastProfile);
    if (result === "failed") setNotice(unchanged);
    if (result === "unconfirmed") setNotice(unconfirmed);
    if (result === "done" || result === "unconfirmed") await load().catch(() => setError(unread));
    return result === "done";
  }

  return (
    <section className="people">
      <div className="section-head">
        <h2>People</h2>
        <p>Everyone here can run the workshop, invite people and remove anyone. Prism3D keeps only the name each person chose.</p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice && !removing ? <Banner>{notice}</Banner> : null}
      <div className="providers">
        {list?.people.map((person) => (
          <article key={person.id} className="provider">
            <div>
              <p className="provider-name">
                {person.name}
                {person.id === list.you ? <span className="you"> · You</span> : null}
              </p>
              <p>{signsInWith(person)}</p>
            </div>
            <Button type="button" variant="secondary" disabled={busy} onClick={() => setRemoving(person)}>
              Remove
            </Button>
          </article>
        ))}
        {list?.invites.map((open) => (
          <article key={open.id} className="provider">
            <div>
              <p className="provider-name">Invite code</p>
              <p>{inviteLine(open)}</p>
            </div>
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              onClick={() => void write(async () => void (await remove(`/api/people/invites/${open.id}`)))}
            >
              Withdraw
            </Button>
          </article>
        ))}
      </div>
      {created ? (
        <div className="invite-code" role="status">
          <p>
            Give this code to the person you are inviting. It works once, until {day(created.expires_at)}, and is not
            shown again.
          </p>
          <code>{created.code}</code>
        </div>
      ) : null}
      <div className="actions">
        <Button type="button" disabled={busy || !list} onClick={() => void write(invite)}>
          Create invite code
        </Button>
      </div>
      {removing ? (
        <ConfirmDialog
          title={`Remove ${removing.name}?`}
          confirm="Remove"
          busyConfirm="Removing…"
          notice={notice}
          busy={busy}
          onConfirm={() =>
            void write(async () => {
              if (await remove(`/api/people/${removing.id}`)) setRemoving(null);
            })
          }
          onCancel={() => {
            if (busy) return;
            setRemoving(null);
            setNotice(null);
          }}
        >
          {removing.name} is signed out at once, and can come back only with a new invite code.
        </ConfirmDialog>
      ) : null}
    </section>
  );
}
