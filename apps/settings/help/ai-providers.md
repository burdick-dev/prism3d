---
id: settings.ai-providers
title: Manage AI providers
---

When invoice reading is available, open **Settings → General → AI providers**. Members and Admins can connect a provider for their own profile. Connecting a provider does not choose a model or send an invoice.

## Who can use a connection?

- **Your profile** means only you can use the connection. Your API key or ChatGPT sign-in is not shared with other profiles.
- A **Shared local service** is a compatible server on your network that needs no key. Only an Admin can add, change or remove it. Each signed-in person can choose their own models from it.

Choose **Add a provider** and select the provider. Check the address and who can use the connection before confirming a local server. If Prism3D cannot save a key, ask the person running the workshop to check the installation’s settings key.

## Choose a model

After connecting, open **Settings → Filament → Model for reading invoices** (**Invoice reading** in Filament by Prism3D). [Check your preferred and backup models](help:filament.invoice-models#check-the-model-before-importing) before sharing purchase documents. A shared service does not make your choice the default for other people.

## Change or remove a provider

Select a saved provider to edit its connection, sign in again or remove it. A failed check does not replace a working connection.

Removing a provider or changing its address clears model choices on that connection. If the preferred model disappears, a remaining backup becomes the preferred model. For a shared service this affects everyone who chose a model on it.
