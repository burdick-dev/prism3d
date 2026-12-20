# Workshop permissions

**Proposal for [#365](https://github.com/burdick-dev/prism3d/issues/365), not current enforcement.** [ADR 0004](../adr/0004-oidc-sign-in.md#separate-admission-identity-and-workshop-permissions) covers identity and [ADR 0023](../adr/0023-project-app.md#workshop-permissions-and-project-access) covers files. Agree on this contract before migrating profiles or restricting an existing workshop.

Today, `admitted` lets guests through the workshop session gate when **Require sign-in** is off. That includes printer controls. Conversely, `signed_in_session` treats even a valid session as absent in that mode for People changes. Neither answers “may this person do this?” Projects already requires a valid profile in either mode. Do not use the proposed policy as evidence that an open installation is safe to expose.

## Capability matrix

Use one preset per active workshop profile. Operator includes Member; Administrator includes Operator. **Guest** is the signed-out view when **Require sign-in** is off, not a stored role. All signed-in presets can also view Printers and Filament. Check the capability **and** the resource constraint. A missing grant denies the action. Deny unclassified operations by default.

| Minimum | Capability | Operations and limits |
| --- | --- | --- |
| Guest | View Printers | Browse the fleet, printer details, progress, readings, history and workshop cameras. No printer commands, plate clearance, equipment changes or saved preferences. |
| Guest | View Filament | Browse the catalog and actual workshop inventory, including counts, spools, remaining weights, locations, drying records and stock history. No inventory changes or imports. |
| Member | Personal settings | Own appearance, fleet and camera preferences, passkeys, device enrollment, linked identities, AI model choices and personal connections. No access to another profile's settings. |
| Member | View production | View shared Production Queue status in Workspace. No access to other people's private designs, notes or files. |
| Member | Prepare | My Designs, Discover, Library, CAD, slicing, snapshots, pins and project policies. Projects still enforces ownership, membership, location and Inbox access. |
| Member | Submit | Submit an exact authorized input. Edit quantities or cancel one's own pending work before it is claimed. Manage one's own upload-only credentials. Cannot change priority, assignment or other people's work. |
| Member | Maintain inventory | Update shared stock, tags, locations, drying records, weights, labels, purchases and imports. No equipment configuration or physical actuation. |
| Operator | Schedule | Prioritize, assign, reassign, hold, release or cancel shared pending work; review outcomes and request replacements. Check printer scope on both sides of a move. Scheduling never starts a job. |
| Operator | Operate | For authorized printers only: clear a plate, confirm dispatch, pause, resume, stop, light, heaters, fans, air duct, jog, home and switch bound outlet power. Existing device checks, interlocks and confirmations still apply. |
| Administrator | Manage people | List workshop profiles and grants, invite, revoke invitations, assign presets and printers, suspend or remove profiles, revoke sessions and change sign-in policy. Not a right to sign in as someone else. |
| Administrator | Manage equipment | Enroll, probe, edit or delete printers, change camera sources, device credentials, manual control consent and printer-slot configuration. |
| Administrator | Manage services | Workshop storage, location and workshop revision defaults, shared AI endpoints, Home Assistant connections and bindings, network trust, API clients, shared slicer defaults, notifications and automation. |

Operators receive an explicit set of local printers, or an explicit all-local-printers grant that includes future additions. An empty set is not a wildcard. Administrators cover all local printers so the first person needs no further grants. A personal cloud printer also requires the caller's own verified provider access. A workshop role cannot supply it.

Example: a Member with project write access submits four copies of one plate. An Operator can assign them to an authorized printer and confirm one execution, but cannot download the project. The Member cannot press **Start**, even for their own submission. An Administrator with no project membership cannot open the source either.

## Open workshops

| Require sign-in | Signed out | Signed in |
| --- | --- | --- |
| Off | Printers and Filament, read-only. Offer **Sign in**. | Normal navigation and actions for the person's grants. |
| On | Require sign-in before showing either page or its data. | The same grants as with the switch off. |

Use the normal Printers and Filament pages. Guests can search, sort, filter, switch layouts, expand details and follow a spool or location link. These interactions stay local. Omit controls that change data or equipment, including automatic actions such as turning on a light when a camera opens. Viewing a spool must never move it.

On desktop and mobile, hide Library, Workspace and Settings from guest navigation. A bookmark to `/library`, `/workspace`, a legacy `/projects` page or `/settings` must offer sign-in, not show protected data. After sign-in return to the requested page if authorized; never replay a mutation. Keep health probes, static assets, sign-in choices, setup, login, logout and code redemption reachable in either mode.

Make the visibility of workshop cameras and stock clear before an Administrator opens the workshop. Read-only access does not include connection details, credentials, personal cloud services, private file links or queue records. Apply the same boundary to APIs, images and event streams. Stop guest streams and clear protected data when sign-in becomes required.

Preserve [sign-in address requirements](../guides/https-address.md). Before upgrading a workshop accessed only by LAN IP, verify a usable sign-in path at its intended public address. If none exists, explain how to establish one; never restore anonymous controls as a fallback.

## Where to enforce

| Surface | Required decision |
| --- | --- |
| `/api/sign-in`, `/login/*`, `/logout`, `/api/session/*` | `prism3d` validates the session, profile, exact login method and current grants. A successful admission check alone conveys no capability. |
| `/api/people*`, `/api/sign-in-policy`, `/api/identity-providers` | Self-service only for one's own credentials. Restrict the roster, invitation list, policy changes and provider configuration details to Administrators. Expose only necessary provider choices for login. Providers remain deployment configuration. |
| `/api/printers*`, `/api/printer-models` | In open mode allow guest monitoring, including workshop camera feeds, snapshots, finish photos and plate images. Keep personal preferences profile-only. Require operation for `/controls` and `/plate-cleared`, including automatic camera lighting. Connection tests and Bambu setup checks require equipment management. |
| `/api/settings/home-assistant*`, `/api/home-assistant/*` | Administration for setup, tests, discovery, bindings and arbitrary entity lookup. Viewers, including guests in open mode, may read only telemetry bound to visible printers or filament locations. `/power/{printer_id}/switch` requires operation on that printer. |
| `/api/projects/*` | A profile is always required. Keep file decisions in Projects. Give writers a safe destination picker, not access to storage configuration or probes. Require administration for `/storage/settings` configuration and workshop/location policy changes, not for per-project edits. |
| `/api/ai/*`, Discover and manufacturer connections | Only the owner can list, test, use or change personal connections, including retries and fallbacks. Members may use shared credential-free local AI; only Administrators configure it. Never disclose stored credentials. See [ADR 0027](../adr/0027-one-ai-provider.md). |
| `/api/filament/*` | Allow guest inventory and catalog reads in open mode, not writes, imports or configuration. Require a current Member or higher for stock changes, and administration for climate bindings, trusted proxies, Tailscale and Spoolman allowlists. Client registration, listing and revocation additionally require workshop-wide sign-in. |
| `/api/filament/v1/*`, `/spoolman/*` | Preserve [scoped workshop clients](../adr/0021-public-filament-api.md) and [address-based compatibility](../adr/0014-spoolman-compatible-api.md). Neither is a human session. The public filament API remains unavailable in open mode; Spoolman never grants production or printer rights. |
| Production Queue, dispatch and service calls | Check submission, scheduling and operation separately. A service identity can perform only its named operation on the bound job and exact input. Never accept an arbitrary object key, printer command or user-supplied acting profile. |

In the bundle, strip caller-supplied identity and permission headers **before** proxy authorization. Only trusted services receive the verified identity and decision needed for that request. Keep cookies at `prism3d`. [Today's proxy checks](../adr/0015-filament-service-process.md#distinguish-workshop-admission-from-a-signed-in-profile) do not carry sufficient authority for privileged writes. The receiving service must verify authorization for the actual operation, not trust a browser role, path prefix or client-side route guard. Do not publish internal listeners.

In particular, `/api/session/check` currently admits ordinary Filament requests without forwarding a profile in open mode. Filament must distinguish a guest read from a signed-in stock change even when the switch is off. Do not use the HTTP verb alone to make that distinction: a readings request can use `POST`, and a settings `GET` can disclose private data.

Mirror current capabilities in navigation, Settings and controls. Refresh them on sign-in, sign-out and account or grant changes. Clear private views and cached data when the profile changes. An open tab, a bookmarked settings URL and a forged request must all get the same decision.

Standalone Projects uses its host's trusted identity and administrative boundary, not a printer-service dependency. Without trusted administrative authorization, refuse configuration writes. Standalone Filament uses its own profiles and grants. Do not turn an absent workshop service into implicit Administrator access.

## Revocation and dispatch

- Derive the actor from a valid session. Recheck the stored profile and login method, including the specific provider link, not just the presence of its issuer. Invalidate old sessions on privilege changes, suspension or recovery. Reauthorize long-lived streams and stop sending protected data when access ends.
- Check current authority at each write and again before an external effect. Serialize local checks with revocation. For delayed work, verify the submitter's continuing rights to the exact input, the assignment and the confirming Operator's current grant just before dispatch. A stale confirmation cannot start work. A lost reply is not permission to retry.
- Losing access holds pending work for review. Do not stop an already running machine, erase history or release an uncertain job's [storage reference](README.md#production-reference-protection) as a side effect. Reconciliation remains possible without granting file access.
- A desktop upload credential belongs to one profile, expires, is individually revocable and can only submit prepared files through the dedicated intake. Check its current scope and the profile's submission capability on every use. Reject immediate-start requests. No interactive session, browsing, downloads, scheduling or operation. Suspension, removal or loss of submission rights revokes the credentials; restoring access does not resurrect them. Existing workshop-owned Filament clients are a separate credential class.
- Reject unauthenticated protected API calls with `401`, insufficient authority with `403`, hidden resources with `404`, and stale edits or last-admin conflicts with `409`. Keep protocol-specific API errors. Fail closed on authorization outages. Log actor, action, target and outcome without secrets or file contents.

## Bootstrap and upgrade

These are requirements for the migration, **not commands available today**. Preserve local profile IDs, project memberships, history, personal connections and the sign-in switch. Never infer a grant from a name, email, provider claim, project membership, IP address or browser cookie.

| Existing profiles | Proposed first assignment |
| --- | --- |
| None | Consume the existing single-use setup code and create the first Administrator with their sign-in method in one transaction. Competing setup attempts cannot create a second Administrator. |
| One | Make the sole profile Administrator after verifying a usable login. No manual role assignment. If it cannot sign in, use recovery first. |
| Several | Require the deployment maintainer to nominate an existing profile by stable ID and that person to confirm with a fresh sign-in. Show the proposed assignments first. Everyone else starts as Member. Never promote everyone, the oldest account or the next visitor. |

1. Before cutover, inventory profiles and usable sign-in methods at the intended address. Review the nominated Administrator's credentials, particularly keys added through legacy recovery. Resolve unrecognized credentials first. Back up Postgres and keep deployment keys separately. Do not start enforcement with an ambiguous selection or no usable Administrator.
2. Drain writes and stop old writers. Upgrade services and proxy together. Under one serialized bootstrap decision, recheck the profile set and nomination, persist the assignments once and invalidate legacy sessions, outstanding invite/device/recovery codes and in-flight enrollment ceremonies. Reject a changed roster and repeat review. Restart must not elect again or overwrite later grants.
3. Before reopening access, verify fresh Administrator sign-in, a second recovery path, a Member denial and the intended guest view. If verification fails, keep writes paused. Prefer a forward fix or restore the coordinated pre-upgrade backup and matching services. Do not mix permissive old writers with enforcing ones.

## Recovery

Invites create Members only. Recheck the issuer's authority at redemption, including after passkey options or a provider redirect. Revoke outstanding invitations on issuer demotion, suspension or removal. Project invitations are separate and confer no workshop role.

**Add a device** remains self-only. Require fresh proof of identity to add or unlink a login method or create a personal recovery code. Keep codes single-use, purpose-bound and stored only as hashes. Keep the ten-minute device and seven-day invite limits. Show a personal recovery code once for offline storage; replacing it invalidates the previous code. Replace the existing ability to create another person's recovery code: a code that signs in as the target also gives access to that person's private Library and accounts.

If all devices are lost, use a previously saved personal recovery code to enroll a replacement passkey, revoke old sessions and outstanding codes, and review lost credentials before resuming privileged work. Recovery never restores an old preset or lifts a suspension. An Administrator can suspend a profile, not take it over.

If no Administrator can sign in, require an explicit deployment-local recovery action to bootstrap a **new** Administrator with a short-lived, single-use code. Never reopen ordinary setup, transfer private data or grant access to an existing profile. This restores workshop administration, not an unrecoverable personal identity. If the workshop address cannot enroll passkeys, fix the address or restore a configured provider first.

Serialize changes to grants, profiles and login methods under one consistent lock order. Recheck the actor and the resulting set of usable Administrators before commit. A disabled account, an unconfigured provider or a pending invite cannot count. Reject removal, suspension, demotion or credential changes that leave none. A deployment change that disables the last provider requires the recovery path, not anonymous access.

## Verification before enforcement

Use disposable Postgres, simulated providers and printer fixtures. Test the real proxy as well as direct requests to the owning services.

- Exercise each matrix row with a guest, Member, Operator inside and outside their printer scope, and Administrator. Repeat with sign-in on and off. Verify response data, streams and absence of denied side effects, not just hidden buttons.
- On desktop and phone, open a camera and a spool link as a guest. Verify live monitoring and inventory details without light commands or stock changes. Check that Library and Workspace are absent, direct links require sign-in and direct control and inventory writes fail. Sign in without changing the switch, then sign out and verify read-only access returns.
- Race setup, two last-admin changes, revocation during credential enrollment, and a role change during dispatch. Check stale sessions, forged headers, conflicting profile IDs, revoked tokens and replayed codes.
- Upgrade empty, single-profile and multi-profile installations, including missing provider access, a changed nomination and interrupted startup. Verify recovery, rollback and restart without changing grants or exposing private data.
- Check both directions of the file boundary: a writer cannot operate a printer, and an Operator cannot download a private submission. Exercise bundled and standalone deployments and verify that integration credentials cannot become a human session.
