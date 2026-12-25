---
id: projects.search-providers
title: Choose a Discover search provider
---

In **Settings → Library → Search providers**, Members and Admins can set up search for their own profiles. A provider runs the search. [Communities](help:projects.discover-communities) limit which sites appear in the results.

## Set up a provider

- For **SearXNG**, choose **Manage** and [select your search engines](help:projects.built-in-search). You don’t need a personal key.
- For a hosted provider, choose **Add**, enter your own API key and choose **Test and save**. The key is not shown again. Searches go to the selected provider and may incur charges.

If hosted setup is unavailable, ask the operator to [enable search](help:projects.model-communities#enable-search-as-an-operator) or use SearXNG if installed. You can still [import a file from your device](help:projects.import) without search.

## Set your default

Beside **Default for Discover**, choose **Change**. If a summary opens, choose **Choose default** or **Change default**. Select an available provider and **Save**. **No default** starts with the first provider you can use.

Saving doesn’t submit a search. On your next visit to **Library → Discover**, check **Search with**. Switching there lasts only for that visit.

## If a hosted connection stops working

Open **Manage → Test connection**. If you’ve reached a request limit, wait before retrying. To change a refused key, choose **Edit connection → Replace key**, then **Test and save**. A failed replacement leaves the saved key in place.

**Remove key** disconnects only that provider for your profile. If your default is unavailable, choose another or clear the default.
