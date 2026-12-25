---
id: filament.api-clients
title: Manage Filament API clients
---

Open **Settings → Filament → Filament API clients** for programs that use the Filament API. If a program asks for a Spoolman server instead, use [Spoolman-compatible API](help:filament.spoolman-access).

Only Admins can register, list or revoke clients. The workshop must [require sign-in](help:settings.sign-in). Turning that requirement off stops API access but keeps registrations. Clients can work again when you turn it back on.

## Register a client

Choose **Register a client** and enter a **Name** you’ll recognize. Give each program its own client so you can stop one without interrupting the others.

Under **What it may do**, choose only the permissions the program needs. **Read** lets it see data. **Write** lets it change data. For example, a scale that records weighings needs **Condition: write**.

| Area | What it covers |
| --- | --- |
| Spools | Stock, purchase details and tags |
| Places | Places, spots and moving spools |
| Condition | Filament use, weighings and drying runs |
| Catalog | Filaments and colors, read only |
| Labels | Spool, color and place labels, read only |

Choose **Register**. Copy the **Client id**, **Secret** and **Token address** into the program before choosing **Done**. If the card directs you to a separate integration address, use the address your operator provides. Use [HTTPS](help:help.https-address) to protect the credentials.

> [!WARNING]
> The secret is shown only once. Keep it out of screenshots and messages. If you lose it or the registration result is uncertain, check the list first. Revoke the client if it appears, then register a replacement.

## Review or stop access

Check the permissions beside the client’s name. A last token date means the program obtained a token. A last request date and address help identify recent use.

A client belongs to the workshop, not the Admin who registered it. Removing that person’s profile won’t stop the client. Choose **Revoke** and confirm to invalidate its access immediately. To reconnect or change permissions, register a new client and update the program.
