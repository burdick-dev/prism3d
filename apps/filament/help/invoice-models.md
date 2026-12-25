---
id: filament.invoice-models
title: Connect an AI provider for invoices
---

You can [add spools manually](help:filament.add-spool) without AI. Filament tries its built-in readers first for Bambu Lab and Prusa invoices. For a photo or a document those readers don't recognize, a Member or Admin can choose a model for their own profile.

> [!WARNING]
> Choosing a file can send purchase details, including names and addresses, to a provider before you see the review. A backup model can receive the same information automatically, even at another provider. Check both providers' data policies and costs first. If you can't share the document, enter the spools manually.

## Choose a connection

Open **Settings → General → AI providers**. If a **Shared local service** you trust is already listed, go straight to choosing a model. Otherwise choose **Add a provider**.

- **Anthropic, OpenAI, Google Gemini or xAI:** Choose the provider, enter your own API key and choose **Connect**. A ChatGPT subscription isn't an OpenAI API key.
- **ChatGPT:** Choose **Continue with ChatGPT** and approve access in the new tab. The browser may land on a local page that doesn't load. Copy its full return address into the original Prism3D form and choose **Finish sign-in**. That address contains a private code. Never share it or paste it into a support request. Usage counts against your plan.
- **OpenAI-compatible:** Choose a server example or enter its address, including the API base path. For example, use `http://ollama:11434/v1` only if Prism3D can reach your server as `ollama`. Enter a key if required and choose **Connect**. For a private host, verify the address and who will have access before **Confirm host & connect**. HTTP is unencrypted.

Keys and sign-ins are personal. Only an Admin can add or manage a [shared local server](help:settings.ai-providers#who-can-use-a-connection) without a key. Its name must resolve only to private addresses. Confirm only hosts you control.

## Check the model before importing

1. Find the saved connection under **AI providers**. Open **Settings → Filament → Model for reading invoices** (**Invoice reading** in standalone Filament).
2. Open **Choose a model**. Check the provider and select a model that accepts your document type. Verify the selection under **Preferred model**. Listing models doesn't prove one can read an image or a scanned PDF.
3. Optionally choose **Add a backup model** and select a different model. A failed request can trigger the backup, but a successful reading that found no purchase or items doesn't.
4. In **Filament → Add a spool → Add from invoice**, choose one document you're willing to share. Prism3D can send text extracted from a PDF or email, the photo, or a scanned PDF itself to a provider that accepts PDFs. Prism3D doesn't save or log the original file.
5. Look for **Read with AI** or a vendor reader marked **No AI** in the purchase review. Check quantities, materials and prices against the original before accepting anything. If you import the rolls as **On order**, [receive them](help:filament.add-spool#receive-an-order) when they arrive.

## If a connection or reading fails

- **Key refused:** Check the account and its API access. To replace a key, open the provider, choose **Edit connection**, enter the new key and choose **Check and save**. A failed check leaves the saved connection alone. If the server can't keep keys, ask the operator to check the installation's settings key.
- **ChatGPT sign-in expired or incomplete:** Start sign-in again and use the new return address. For a usage limit, check the plan or wait before trying again.
- **No models or a missing model:** Check the address from the Prism3D server, including the port and base path. Use **Try again** after restoring service. If a model is gone, select another under **Preferred model**.
- **File refused:** Use a model that accepts that format, a clearer document or manual entry. If you leave the import for Settings, select the file again when you return.

[Remove backup](help:filament.invoice-reading#change-or-clear-a-choice) stops automatic use of that backup. After [changing or removing a provider](help:settings.ai-providers#change-or-remove-a-provider), check the model list again before importing. A remaining backup can become preferred. Revoke any retired key at the provider as well.
