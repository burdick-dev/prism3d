# Workshop permissions

**Implementation boundary for [#365](https://github.com/burdick-dev/prism3d/issues/365).** [ADR 0004](../adr/0004-oidc-sign-in.md#separate-admission-identity-and-workshop-permissions) covers identity and [ADR 0023](../adr/0023-project-app.md#workshop-permissions-and-project-access) covers files. The matrix below is the target across services, not a claim that every route enforces it yet.

An authenticated person manages only their own credentials in either mode. `GET /api/session/permissions` returns the current role, signed-in profile ID and grant version, and a Member's `printer_ids` (`null` for all, `[]` for none). Guests get just `{"role":"guest"}` in open mode and `401` otherwise. The response is private and must not be cached or accepted back as authorization.

In **Settings → People**, Admins can invite Members and change access. `PUT /api/people/{id}/access` takes the displayed `version`, `role` (`admin`, `member` or `suspended`) and, for a Member, an explicit `printer_ids`. Saving invalidates the target's sessions and codes. A stale version or loss of the last usable Admin returns `409`. Members see **My devices** instead of the roster.

**Current printing boundary:** The [queue model](README.md#production-queue) records a submitter but does not correlate a physical print to a confirmed dispatch. An active print is still observed, not owned. Members can operate authorized idle printers. Pause, resume and stop require an Admin. Queue intake, dispatch and upload credentials in the matrix describe later work.

## Capability matrix

**Guest** is the signed-out view when **Require sign-in** is off. An active profile is a **Member** or an **Admin**. Both can do everything a guest can do, and Admin includes Member. Members can print from start to finish without a second person's approval. Check the action and the resource on each request. Deny unclassified operations by default.

| Minimum | Capability | Operations and limits |
| --- | --- | --- |
| Guest | View Printers | Browse the fleet, printer details, progress, readings, history and workshop cameras. No printer commands, plate clearance, equipment changes or saved preferences. |
| Guest | View Filament | Browse the catalog and actual workshop inventory, including counts, spools, remaining weights, locations, drying records and stock history. No inventory changes or imports. |
| Member | Personal settings | Own appearance, fleet and camera preferences, passkeys, device enrollment, linked identities, AI model choices and personal connections. No access to another profile's settings. |
| Member | View production | View shared Production Queue status in Workspace. No access to other people's private designs, notes or files. |
| Member | Prepare | My Designs, Discover, Library, CAD, slicing, snapshots, pins and project policies. Projects still enforces ownership, membership, location and Inbox access. |
| Member | Queue own work | Submit an exact authorized input, choose or change a compatible printer, edit quantities, hold, release or cancel one's own pending work before it is claimed. Manage one's own upload-only credentials. |
| Member | Print | Confirm bed clearance and start one's own eligible plate. Use printer controls including pause, resume, stop, light, heaters, fans, air duct, jog and home on authorized printers. Respect other people's active jobs and existing device safety checks. |
| Member | Maintain inventory | Update shared stock, tags, locations, drying records, weights, labels, purchases and imports. No equipment configuration or physical actuation. |
| Admin | Manage shared work | Override queue order or priority, reassign, hold, release or cancel other people's pending work, and operate on their behalf. The same eligibility and safety checks apply. |
| Admin | Manage people | List workshop profiles and grants, invite, revoke invitations, assign roles and printer access, suspend or remove profiles, revoke sessions and change sign-in policy. Not a right to sign in as someone else. |
| Admin | Manage equipment | Enroll, probe, edit or delete printers, change camera sources, device credentials, manual control consent and printer-slot configuration. |
| Admin | Manage services | Workshop storage, location and workshop revision defaults, shared AI endpoints, Home Assistant connections and bindings, network trust, API clients, shared slicer defaults, notifications and automation. |

Only local Admins may read or change [release check consent](../../apps/settings/help/release-updates.md),
request a check or see its saved result. The Host checks the session and grant before the
request and again before recording the answer. Turning off clears the result and invalidates
outstanding checks, even if another Admin turns checks back on. Supervisor ingress does not
mount these routes. No role can install software through this feature.

Only Admins can issue, list or revoke [streaming overlay links](README.md#streaming-overlays). A link is not a workshop role. Even with sign-in required, it allows read-only access to the explicitly shared fields and optional camera of one shared printer. It grants no fleet access, personal camera access or commands.

Only Admins can open [plate checks](README.md#advisory-plate-checks), capture or inspect reference photos, edit a detection area, request a manual comparison, opt a printer into automatic checks or see its preparation advisory on the fleet. An authorized submitter's internal Production bed review can return a camera advisory when enabled, never the photos or calibration. No result confers clearance or start permission.

Only Admins can configure [timelapses](README.md#timelapses), inspect recordings, review a Bambu file, play or download video, edit, cancel, retry and delete. These are saved workshop camera records, not live monitoring. An open workshop, a printer assignment or an overlay token grants no access to them.

## Printing without an approval step

Members can use the workshop's local printers by default. An Admin can restrict a Member to specific printers without creating another role. An explicit empty set grants none. A personal cloud printer still requires the caller's own verified provider access.

For example, a Member selects a plate from a project they can write to, chooses a compatible idle printer and presses **Print**. If the plate is eligible, that same Member checks the bed and confirms the start. No Admin needs to be online. If the printer is busy, the request waits its turn, not for approval. When it becomes eligible the Member can start it themselves.

**Queueing is not starting.** An upload, assignment, release or a printer becoming idle never starts a machine. [Assisted dispatch](https://github.com/burdick-dev/prism3d/issues/31) requires confirmation for the exact plate and printer, not a second person's sign-off. The submitter and confirmer may be the same profile.

Members cannot move ahead of other people's work by changing printers, modify someone else's request or interrupt someone else's print. Check printer access on both sides of a reassignment. Do not infer ownership of an externally started job from a filename. Admin overrides are for managing shared work, never a required stage of normal printing.

## Open workshops

| Require sign-in | Signed out | Signed in |
| --- | --- | --- |
| Off | Printers and Filament, read-only. Offer **Sign in**. | Normal navigation and actions for the person's grants. |
| On | Require sign-in before showing either page or its data. | The same grants as with the switch off. |

Use the normal Printers and Filament pages. Guests can search, sort, filter, switch layouts, expand details and follow a spool or location link. These interactions stay local. Omit controls that change data or equipment, including automatic actions such as turning on a light when a camera opens. Viewing a spool must never move it.

On desktop and mobile, hide Library, Workspace and Settings from guest navigation. A bookmark to `/library`, `/workspace`, a legacy `/projects` page or `/settings` must offer sign-in, not show protected data. After sign-in return to the requested page if authorized; never replay a mutation. Keep health probes, static assets, sign-in choices, setup, login, logout and code redemption reachable in either mode.

Make the visibility of workshop cameras and stock clear before an Admin opens the workshop. Read-only access does not include connection details, credentials, personal cloud services, private file links or queue records. Apply the same boundary to APIs, images and event streams. Stop guest streams and clear protected data when sign-in becomes required.

Preserve [sign-in address requirements](https://prism3d.app/docs/help/https-address/). Before upgrading a workshop accessed only by LAN IP, verify a usable sign-in path at its intended public address. If none exists, explain how to establish one; never restore anonymous controls as a fallback.

## Where to enforce

| Surface | Required decision |
| --- | --- |
| `/api/sign-in`, `/login/*`, `/logout`, `/api/session/*` | The local sign-in host validates the session, profile, exact login method and current grants. A successful admission check alone conveys no capability. |
| `/api/people*`, `/api/sign-in-policy`, `/api/identity-providers` | Self-service only for one's own credentials. Restrict the roster, invitation list, policy changes and provider configuration details to Admins. Expose only necessary provider choices for login. Providers remain deployment configuration. |
| `/api/printers*`, `/api/printer-models` | In open mode allow guest monitoring, including workshop camera feeds, snapshots, finish photos and plate images. Keep personal preferences profile-only. Require operation for `/controls` and `/plate-cleared`, including automatic camera lighting. Connection tests and Bambu setup checks require equipment management. |
| `/api/settings/home-assistant*`, `/api/home-assistant/*` | Administration for setup, tests, discovery, bindings and arbitrary entity lookup. Viewers, including guests in open mode, may read only telemetry bound to visible printers or filament locations. Only Admins can switch outlet power: Home Assistant cannot make a power cut conditional on the printer still being idle. |
| `/api/projects/*` | A profile is always required. Keep file decisions in Projects. Give writers a safe destination picker, not access to storage configuration or probes. Require administration for `/storage/settings` configuration and workshop/location policy changes, not for per-project edits. |
| `/api/ai/*`, Discover and manufacturer connections | Only the owner can list, test, use or change personal connections, including retries and fallbacks. Members may use shared credential-free local AI; only Admins configure it. Never disclose stored credentials. See [ADR 0027](../adr/0027-one-ai-provider.md). |
| `/api/filament/*` | Allow guest inventory and catalog reads in open mode, not writes, imports or configuration. Require a current Member or higher for stock changes, and administration for climate bindings, trusted proxies, Tailscale and Spoolman allowlists. Client registration, listing and revocation additionally require workshop-wide sign-in. |
| `/api/filament/v1/*`, `/spoolman/*` | Preserve [scoped workshop clients](../adr/0021-public-filament-api.md) and [address-based compatibility](../adr/0014-spoolman-compatible-api.md). Neither is a human session. The public filament API remains unavailable in open mode; Spoolman never grants production or printer rights. |
| `GET /api/production/queue` | Require a Member or Admin, never a Guest. Share operational status without granting file access. |
| Production Queue, dispatch and service calls | Check submission, ownership, printer access and shared overrides separately. A Member can confirm their own job. A service identity can perform only its named operation on the bound job and exact input. Never accept an arbitrary object key, printer command or user-supplied acting profile. |

In the bundle, deploy `deploy/charts/prism3d/Caddyfile`, `prism3d`, Filament and Projects together. The proxy strips `X-Prism3D-Profile` and `X-Prism3D-Role` **before** authorization and copies only the session service's response headers. Keep cookies at `prism3d`. Internal listeners trust the proxy and must **never** be published. A standalone host must enforce the same boundary, including rejecting duplicate identity headers.

The `prism3d-identity` library shares the cookie formats and lifetimes, not keys or sessions. Each local sign-in host validates its own deployment key at startup. The first 32 decoded bytes remain the session key, including for existing longer keys. Opening a cookie does not authorize a request: the host still checks the active profile, the exact credential and the current grant version. Bundled Filament never receives a session key.

`/api/session/check` forwards a signed-in profile and role even when the workshop is open. The host and Filament use `prism3d-identity` for this private contract: exactly one `X-Prism3D-Role`, with no profile for `guest` or exactly one `X-Prism3D-Profile` UUID for `member` and `admin`. Missing, duplicate or inconsistent identity is denied, not treated as Guest. These headers are not credentials and must never be trusted from a browser.

Filament allows only designated monitoring reads for guests, omits purchase details and private notes, and leaves reconciliation to background workers. `/api/session/profile` always requires a profile for Projects. Writers use `/api/projects/storage/destinations` to pick storage without reading configuration or probing credentials.

Mirror current capabilities in navigation, Settings and controls. Refresh them on sign-in, sign-out and account or grant changes. Clear private views and cached data when the profile changes. An open tab, a bookmarked settings URL and a forged request must all get the same decision.

**Standalone Projects** uses its host's trusted identity and administrative boundary, not a printer-service dependency. The host must protect page and API requests and forward one verified profile. Shared storage settings and workshop/location policies also require exactly one `admin` role. This does not grant access to another profile's designs, projects or staged files. The standalone web build does not implement sign-in.

**[Standalone Filament](../../deploy/alpha/filament-standalone.md)** mounts the same sign-in host on its own [Host database](../../host/service/migrations/README.md). A fresh install starts with no profiles, credentials or Admin nomination. Only the setup code and a verified credential create the first Admin. Bundled Filament uses the Workshop Host.

Standalone Caddy strips identity headers, supplies the client address and removes cookies from integration requests. Keep the service listener private. The local host checks each page or API request before handing inventory handlers only the verified identity. Login and its static assets stay available when sign-in is required. Client settings additionally require an Admin and required sign-in. The token endpoint and all v1 operations are unavailable in open mode. Spoolman uses only its address policy. This is not the [Home Assistant App ingress](https://github.com/burdick-dev/prism3d/issues/491).

## Home Assistant App

`FILAMENT_MODE=home-assistant` is a distinct host, not an option on a local profile. Connecting a self-hosted workshop to Home Assistant for sensors never changes its sign-in policy. App packaging, including durable QR and NFC destinations, is [#497](https://github.com/burdick-dev/prism3d/issues/497). Do not print an ingress path or embed one in a tag. `PRISM3D_PUBLIC_URL` is a stable public origin for labels, not a source of identity.

- The [disposable ingress package check](ci.md#browser-sandboxes) runs the same Filament image with separate persistent SQLite files for Supervisor-backed Host and inventory. A deployment of this mode must keep both files on private local persistent disk; configure `PRISM3D_HOST_SQLITE_PATH` and `PRISM3D_FILAMENT_SQLITE_PATH` to files in its writable data directory, or explicitly supply a dedicated `DATABASE_URL` and/or `PRISM3D_FILAMENT_DATABASE_URL` for the owner using PostgreSQL. This does not publish a Home Assistant App or enable local sign-in.
- Enable `ingress: true`, `panel_admin: false` and `homeassistant_api: true`. Use the [Supervisor Core proxy](https://developers.home-assistant.io/docs/apps/communication/), not a personal token or a caller-specified endpoint. Keep `SUPERVISOR_TOKEN` on the server: it has administrative power but is not the user. No `hassio_role: admin` or password authentication is needed.
- Never publish `FILAMENT_BIND` (default `0.0.0.0:8099`) or put another reverse proxy in front of it. Only the [Supervisor TCP peer](https://developers.home-assistant.io/docs/apps/presentation/#ingress) `172.30.32.2` may supply ingress requests. The health check is loopback-only. The path prefix is validated for routing; it grants no access.
- The outbound Supervisor API and Core proxy carry `SUPERVISOR_TOKEN` over plaintext HTTP and WebSocket on the [private Home Assistant app network](https://contributors.home-assistant.io/os/supervisor). Browser HTTPS and Core's own TLS do not encrypt this hop. Do not expose the Supervisor API to the LAN or put untrusted workloads on the app network. The documented Supervisor proxy does not offer a TLS endpoint Prism3D can switch to.
- Require [Supervisor 2026.10.4](https://github.com/home-assistant/supervisor/blob/2026.10.4/supervisor/api/ingress.py) or newer. This is the first stable release with [sanitized group forwarding](https://github.com/home-assistant/supervisor/pull/7398). Supervisor validates the session. Its user cache can outlast a role change. For each protected request `prism3d_identity::ingress` checks `/info`, then matches the single `X-Remote-User-Id` and `X-Remote-User-Groups` to an active human from Core's `config/auth/list` over `ws://supervisor/core/websocket`. No local grant cache. Reject unknown, read-only, ambiguous or stale membership and unavailable verification. `system-admin` (including owners) maps to Admin; `system-users` maps to Member.
- Only the stable ID identifies the Supervisor user in the [Host profile table](../../host/service/migrations/README.md). Names, browser cookies and forwarded Prism3D headers do not decide ownership. Both roles can maintain stock and use their own AI connections, pending sign-ins and model choices. Only Admins configure shared keyless services, API clients and Spoolman addresses. Inventory notices carry no record contents and the stream reconnects through ingress every 30 seconds.
- Recheck Core after model lookups before sending an invoice, and again before releasing the provider response. For AI settings, credential refresh, API clients and Spoolman addresses, check again after database waits and immediately before commit. A failed check rolls back the transaction. Core cannot participate in a Postgres transaction: a change after the last check cannot stop an in-flight commit or recall a file already sent.
- Browser requests carry `X-Filament-If-Profile` for the profile displayed in the tab. It is a precondition, not a credential. A mismatch refuses the request before a draft or an automatic invoice retry can be submitted under a different account. The App discards open editors when it loses access; switching identity requires a fresh page.
- Machine access is off unless `FILAMENT_INTEGRATION_BIND` names a **separate private socket**. Keep client credentials behind TLS. Only v1 token and scoped operations and the Spoolman-compatible API are mounted there. Spoolman checks the actual peer address; do not put address-translating proxies in front of the allowlist. The Supervisor peer is refused and neither cookies nor forwarded client addresses grant machine access.

**Recovery:** Reopen Filament from the Home Assistant sidebar after a session expires. Ask a Home Assistant administrator to restore an active account and supported group, then open a new session to refresh Supervisor's role. If verification is unavailable, check the Supervisor version, Core connectivity and App permissions, then retry. There is no local setup code, passkey, People page, sign-out, Guest mode or `permissions recover-admin` path. Back up and restore the database and optional settings key together with the same Home Assistant installation; recreating an account with the same name does not transfer personal data.

## Revocation and dispatch

- Do not cache session decisions or private responses across visitors. The workshop and Filament apply `private, no-store` by default to browser APIs; keep explicit stream and media policies. The proxy authenticates each new request. Printer and camera streams recheck access while open. Filament's [change stream](../adr/0020-server-data-and-change-stream.md) carries invalidation IDs, not inventory records; the proxy checks every reconnect and each request for data.
- Recheck the Admin's session after equipment probes, Home Assistant authentication and discovery. Use the same transaction to lock the profile and login method and save the configuration. Start the printer session or update the monitor only after a successful commit.
- A queued printer control carries the original session, not a grant or a database connection. The worker rechecks the grant version, exact credential and current printer state at dispatch. It holds the authorization locks through the device operation and uses the same transaction for Bambu consent. Cancelled requests still waiting in the queue are dropped.
- Derive the actor from a valid session. Recheck the stored profile and login method, including the specific provider link, not just the presence of its issuer. Invalidate old sessions on privilege changes, suspension or recovery. Reauthorize long-lived streams and stop sending protected data when access ends.
- Check current authority at each write and again before an external effect. Serialize local checks with revocation. For delayed work, verify the submitter's continuing rights to the exact input, the assignment and the confirming person's current rights to that job and printer just before dispatch. A stale confirmation cannot start work. A lost reply is not permission to retry.
- Losing access holds pending work for review. Do not stop an already running machine, erase history or release an uncertain job's [storage reference](README.md#production-reference-protection) as a side effect. Reconciliation remains possible without granting file access.
- A desktop upload credential belongs to one profile, expires, is individually revocable and can only submit prepared files through the dedicated intake. Check its current scope and the profile's submission capability on every use. Reject immediate-start requests. No interactive session, browsing, downloads, scheduling or operation. Suspension, removal or loss of submission rights revokes the credentials; restoring access does not resurrect them. Existing workshop-owned Filament clients are a separate credential class.
- Reject unauthenticated protected API calls with `401`, insufficient authority with `403`, hidden resources with `404`, and stale edits or last-admin conflicts with `409`. Keep protocol-specific API errors. Fail closed on authorization outages. Log actor, action, target and outcome without secrets or file contents.

## Bootstrap and upgrade

`prism3d-identity` owns setup, provider enrollment, invitation redemption, device and personal recovery codes, and deployment recovery. The sign-in host verifies the provider or passkey, authorizes management requests and stores the first credential in the same transaction as profile creation. `cargo test -p filament-service --test application enrollment::` exercises the shared store against standalone Postgres without starting a sign-in service.

Migration `0045` keeps local profile IDs, project memberships, history, personal connections and the sign-in switch. It ends pre-upgrade sessions and withdraws pending invites, device and recovery codes. Never infer a grant from a name, email, provider claim, project membership, IP address or browser cookie.

| Existing profiles | First assignment |
| --- | --- |
| None | Consume the existing single-use setup code and create the first Admin with their sign-in method in one transaction. Competing setup attempts cannot create a second Admin. |
| One | Make the sole profile Admin after verifying a usable login. No manual role assignment. If it cannot sign in, use recovery first. |
| Several | Require the deployment maintainer to nominate an existing profile by stable ID and that person to confirm with a fresh sign-in. Show the proposed roles and printer access first. Everyone else starts as Member. Never promote everyone, the oldest account or the next visitor. |

1. Inventory usable sign-in methods at the intended address. Review legacy credentials, particularly keys added through cross-profile recovery. Resolve unrecognized credentials first. Back up Postgres and keep deployment keys separately.
2. Drain writes and stop old writers. Rotate the session key if persistent to discard in-flight provider and passkey ceremonies. Upgrade in a private maintenance window. Let the server apply its migrations before issuing commands. Do not run old writers against the new schema.
3. In a private deployment shell run `prism3d permissions list` (Compose: `docker compose exec prism3d prism3d permissions list`). Review the IDs, names, roles and nomination. With multiple profiles run `prism3d permissions nominate PROFILE_UUID`. This records a choice, not a grant. Until confirmation, existing profiles are Members and no one can change workshop membership or sign-in policy.
4. Have the nominee sign in again using an existing passkey or linked provider. A session, enrollment code or sign-in by another person cannot confirm the choice. Check `permissions list` again. If the roster changed, review and nominate again. Restarting does not repeat the election.
5. Before reopening access verify fresh Admin sign-in, a second recovery path and denial of Member access to administration. If verification fails keep writes paused. Prefer a forward fix or restore the coordinated pre-upgrade backup and matching services.

## Recovery

Invites create Members only. Recheck the issuer's authority at redemption, including after passkey options or a provider redirect. Revoke outstanding invitations on issuer demotion, suspension or removal. Project invitations are separate and confer no workshop role.

**Add a device** is self-only. Within five minutes of signing in, a person can remove a spare passkey, request a ten-minute device code or `POST /api/people/{own_profile_id}/recovery-code`. The last returns a personal backup code once, with `expires_at: null`. Keep it offline. Replacing it invalidates the previous code. Invites last seven days. All codes are single-use, purpose-bound and stored only as hashes.

Enter a saved personal code in **Device or recovery code** to enroll a replacement passkey. This replaces all old passkeys, invalidates sessions and withdraws outstanding codes in one transaction. Linked provider identities are not transferred. Recovery never restores a former role or lifts a suspension. An Admin can suspend a profile, not take it over.

If no Admin can sign in, run `prism3d permissions recover-admin` privately on the deployment. The command writes a single-use code to standard output. Do not capture or share it. A new command replaces the old code. Within ten minutes use **Have an invite code?** to join with a new passkey or an unlinked provider identity. This creates a **new** Admin. It never reopens setup or transfers private data. Existing profiles and grants remain; review them after recovery. If the address cannot enroll passkeys, fix the address or restore a provider first.

Serialize changes to grants, profiles and login methods under one consistent lock order. Recheck the actor and the resulting set of usable Admins before commit. A disabled account, an unconfigured provider or a pending invite cannot count. Reject removal, suspension, demotion or credential changes that leave none. A deployment change that disables the last provider requires the recovery path, not anonymous access.

## Verification before enforcement

Use disposable Postgres, simulated providers and printer fixtures. Test the real proxy as well as direct requests to the owning services.

- Exercise each matrix row with a Guest, Member and Admin. Repeat with sign-in on and off. Verify response data, streams and absence of denied side effects, not just hidden buttons.
- With no Admin online, a Member can submit, select an eligible printer, confirm clearance and start their own plate. Verify a busy printer waits for availability and confirmation, not approval. Deny a restricted printer, a queue jump and control of another Member's job. Verify an Admin override cannot bypass preflight.
- On desktop and phone, open a camera and a spool link as a guest. Verify live monitoring and inventory details without light commands or stock changes. Check that Library and Workspace are absent, direct links require sign-in and direct control and inventory writes fail. Sign in without changing the switch, then sign out and verify read-only access returns.
- Race setup, two last-admin changes, revocation during credential enrollment, and a role change during dispatch. Check stale sessions, forged headers, conflicting profile IDs, revoked tokens and replayed codes.
- Upgrade empty, single-profile and multi-profile installations, including missing provider access, a changed nomination and interrupted startup. Verify recovery, rollback and restart without changing grants or exposing private data.
- Check both directions of the file boundary: project write access cannot bypass printer restrictions, and an Admin cannot download a private submission by virtue of their role. Exercise bundled and standalone deployments and verify that integration credentials cannot become a human session.
