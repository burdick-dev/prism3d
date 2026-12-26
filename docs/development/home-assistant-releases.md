# Stage Home Assistant App metadata offline

**No Prism3D App ships today.** The [schema 1 publisher](ci.md#selective-alpha-releases)
lists only Compose and Helm. Do not edit `release.json`, reuse those images or
infer an App from a Git tag. This command stages a review snapshot, not an
installable App, update feed or authorization to publish.

```sh
python3 -m tools.release.home_assistant --matrix release.json \
  --evidence verified-apps.json --previous apps.json --output staged.json
```

Use the trusted, verified alpha matrix and last **successfully published** App
snapshot. The tool checks consistency, not provenance, signatures or availability.
Both App files are JSON objects keyed by product. Today both are `{}` and the
result is `{}`. Never substitute an empty file for missing history.

- `verified-apps.json` must cover exactly the `updated` products explicitly listing
  `home-assistant` in `distributions`. Each record has `distribution` set to
  `home-assistant`, `verified` set to `true`, the product's `sha` and `version`,
  its dedicated untagged `image` repository under `ghcr.io/burdick-dev/`, the
  `digest` recorded for `image:version` in that product's `oci`, and `url` set to
  `https://github.com/burdick-dev/prism3d/releases/tag/v{version}`.
- The snapshot uses the same shape. Only `image`, `version` and `url` are App
  config fields. Supervisor [pulls the version tag](https://developers.home-assistant.io/docs/apps/publishing);
  keep the digest for verification. Do not retag. Unselected Apps retain their
  entire record; a Filament release cannot prompt a Printers update or backup.
- Missing or conflicting evidence stops the batch. Retry with the same verified
  artifacts and a fresh output path. A matching retry is identical. Never promote
  a staged file to the baseline after a partial failure.

## Version evidence

Supervisor 2026.12.4 validates [App fields](https://github.com/home-assistant/supervisor/blob/d86616857913bb082ab9026feae2649bd537757b/supervisor/apps/validate.py#L472-L480)
with [AwesomeVersion](https://github.com/home-assistant/supervisor/blob/d86616857913bb082ab9026feae2649bd537757b/supervisor/validate.py#L120-L128)
[25.8.0](https://github.com/home-assistant/supervisor/blob/d86616857913bb082ab9026feae2649bd537757b/requirements.txt#L6).
It tests [inequality, not direction](https://github.com/home-assistant/supervisor/blob/d86616857913bb082ab9026feae2649bd537757b/supervisor/apps/app.py#L653-L657),
so staging rejects regressions. Keep [ADR 0032](../adr/0032-product-releases.md)
versions verbatim without Git's `v`: `YYYY.M.R-alpha.N` < `-beta.N` < `-rc.N`
< unsuffixed stable. The pin recognizes those prereleases as SemVer and stable
as CalVer, with numeric counters. This does not enable other channels or migrate
the legacy alpha.

```sh
python3 -B -m unittest tools.release.tests.home_assistant_test
uv run --offline --no-project --with awesomeversion==25.8.0 python -B -m tools.release.tests.home_assistant_test
```

The second command also replays the ordered fixtures against the cached upstream
pin. Recheck before changing Supervisor targets. Before adoption, #497, #499,
#500 and #567 own packaging, architecture and lifecycle checks, and any separately
authorized live acceptance. The publisher must first verify and record each
distribution and its evidence. Review App config, upgrade policy and release
notes there; these fixtures prove neither installation nor upgrade safety.
