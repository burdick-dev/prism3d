---
id: filament.invoice-reading
title: Choose how Filament reads invoices
---

Where invoice reading is available, open **Settings → Filament → Model for reading invoices**. In Filament by Prism3D the card is called **Invoice reading**. Members and Admins choose models for their own profiles.

Filament first tries to recognize the document without AI. You don’t need a model for supported Bambu Lab or Prusa invoices. Photos and unrecognized documents can go to a model, so choose providers you trust with purchase details.

## Preferred and backup models

Use **Choose a model** to set your preferred reader. The list comes from your own connections and any shared local service, not from other people’s accounts. If no provider is available, [connect one and check the model before importing](help:filament.invoice-models). A listed model may not support images.

**Add a backup model** lets you choose a different reader. If the preferred model fails, Filament can send the same document to the backup automatically. A successful reading that finds no purchase or no items does not trigger the backup.

## Change or clear a choice

Select **Preferred model** or **Backup model** to change it. If a provider stops listing a model, select a replacement. If the list could not be read, choose **Try again** or **Manage provider** as offered. [Changing a provider’s address or removing it](help:settings.ai-providers#change-or-remove-a-provider) also clears choices on it.

Choosing **No preferred model** promotes a remaining backup. To stop using AI for invoices, choose **Remove backup** first, then **No preferred model**. You can still [add a spool by hand](help:filament.add-spool).
