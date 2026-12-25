---
id: projects.model-communities
title: Connect search and model communities
---

To find a public model, connect a **search provider**. To verify your MyMiniFactory account, use **Connected accounts**. Neither gives Prism3D access to download your models. Settings and Discover require your own Prism3D profile, even in an open workshop.

## Set up Discover

Open **Settings → Library → Search providers**. Choose one way to search:

- **Built-in search:** Under **SearXNG**, choose **Manage → Choose engines**. Select at least one engine, **Save**, then **Test connection**. Look for **Ready**. No personal key is needed. If an engine has been removed, use **Change engines** and save a new selection.
- **Hosted search:** Choose **Add** beside **Brave Search** or **Tavily**, enter your personal API key for that service and choose **Test and save**. Use **Manage → Test connection** to recheck it. If your workshop offers **Serper**, check that you're eligible for its business service before connecting. Tests, searches and additional pages may use credits.

In **Library → Discover**, select the provider under **Search with**, keep one site selected under **Search in**, and search for a public term such as `spool holder`. Check the provider shown with the results. Changing the provider doesn't send the query. Press **Search** to try another one.

> [!NOTE]
> Built-in search isn't offline. The engines you selected receive the submitted search and site filters. With hosted search, your chosen provider receives them instead. Previews may load from Brave's image proxy. Don't include private project details in a search.

## Use a community site

MakerWorld, Printables, Thingiverse, MyMiniFactory and Snapmaker Space are search filters. The workshop's list may differ. Add a public domain under **Settings → Library → Discover communities** to include it for your profile. A filter doesn't connect an account.

Choose **Open on site** to review the listing and license. To [bring a community download into Library](help:projects.import#bring-in-a-community-download), choose **Import this model** in Discover and download the files yourself on the original site. Never give Prism3D the site's password, verification code, cookies or access token. A [Prusa Connect connection](help:printers.connect#use-prusa-connect) is for printers, not a Printables library sync.

## Verify MyMiniFactory

1. In **Settings → General → Connected accounts**, choose **Connect** beside **MyMiniFactory**. If setup is required, ask your operator to [enable MyMiniFactory](help:projects.model-communities#enable-myminifactory-as-an-operator).
2. Review the permission before choosing **Continue on MyMiniFactory**. The site's `basic` permission can include private information and acting on your behalf. Prism3D only verifies access. It doesn't fetch your library or change anything on the site. You can cancel and still search.
3. Sign in and complete verification on MyMiniFactory. Return in the same browser and Prism3D profile within ten minutes. Only the latest attempt can complete.
4. Look for **Connected**. Use **Test connection** and check the time of the last check. For expired access, choose **Reconnect**. A failed replacement doesn't undo an existing connection.

**Disconnect** removes the local grant and cancels pending sign-in, not imported models. To withdraw authorization on the site too, manage application access at MyMiniFactory or contact its support.

## Restore search

- **Partly available** means some engines didn't answer. Keep useful results, or retry later. For a request limit, wait before testing again. There is no automatic switch to another provider.
- For a refused hosted key, use **Manage → Edit connection → Replace key**, then **Test and save**. A failed check keeps the previous connection. Revoke retired keys at the provider.
- If SearXNG isn't installed, choose hosted search or ask the operator to restore built-in search. If hosted keys can't be saved, the operator needs to check the separate search key below. Manual downloads and imports don't depend on search.

## Enable search as an operator

The workshop's standard Compose setup includes SearXNG. To restore it after opting out, remove the `no-searxng.yaml` override from the installation's Compose file list and reapply the stack with your other overrides intact. Check that SearXNG is running and Projects can access its private search socket. Don't expose the search service publicly. Have the user select engines and test again.

For hosted providers, supply `PROJECT_DISCOVER_KEY` to Projects through the deployment's secret settings. Use 32 random bytes encoded as base64. Keep it stable and back it up separately from the database. Restore the original key if saved credentials stop working after a move. This protects users' keys; it isn't the API key to enter in Settings.

## Enable MyMiniFactory as an operator

1. [Register a web application with MyMiniFactory](https://www.myminifactory.com/pages/for-developers). Set `PRISM3D_PUBLIC_URL` to the workshop's HTTPS origin. Register that exact origin followed by `/api/projects/community-accounts/myminifactory/callback`. For example, `https://workshop.example/api/projects/community-accounts/myminifactory/callback`. The browser returns through the workshop; don't publish the Projects service separately.
2. Supply `PROJECT_MYMINIFACTORY_CLIENT_ID` and `PROJECT_MYMINIFACTORY_CLIENT_SECRET` to Projects. For `PROJECT_COMMUNITY_KEY`, use another 32 random bytes in standard base64, not the search key. Back it up securely. Keep secrets, callback queries and authorization headers out of shared logs.
3. Recreate Projects with the updated settings. Open **Connected accounts** at the registered workshop address and check that **Connect** is available. If not, check that all three values reached Projects. For a failed return, verify the origin and callback, then start a fresh attempt.
