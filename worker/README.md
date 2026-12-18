# DJMAX Stash Worker

Cloudflare Worker that exposes a **read-only, prefix-scoped** view of an R2
bucket. Cloudflare Zero Trust Access requires an invited email identity before
the Worker can serve any request.

## Why this exists

R2 credentials remain in Cloudflare. The shared client receives no reusable
secret and cannot change or delete stored objects:

| | R2 keys handed out | This Worker + Access |
|---|---|---|
| Read your music | yes | yes |
| Read outside the configured prefix | yes | no |
| Delete / overwrite | yes | no (no write or delete route) |
| Revoke for one person | no | yes - remove their email from the Access policy |
| Credentials visible in the app | yes | no reusable API credential |

## Deploy

This checkout is configured in `wrangler.toml` for the `djmax` bucket, the
read-only bucket root, and `https://fursekai.app`. It sets
`REQUIRE_ACCESS = "true"` and disables `workers.dev`, so the custom domain is
the only Worker entry point. Cloudflare Access must have an application for
this Worker with an email allow policy before invited people can sign in.

```bash
npm install -g wrangler
wrangler login

cd worker
wrangler deploy
```

The desktop app uses `https://fursekai.app` and obtains a short-lived
Cloudflare Access token from `cloudflared` after the invited user signs in.
There is no shared `APP_TOKEN` secret for this deployment.

## Endpoints

| Route | Purpose |
|---|---|
| `GET /api/ping` | Health check: Access identity and bucket reachable, shows scope |
| `GET /api/list?prefix=&delimiter=/&cursor=` | List objects / sub-folders |
| `GET /api/stats?prefix=` | File count + total bytes for a folder |
| `GET /api/search?q=&depth=` | Name search across the tree |
| `GET /api/file?key=` | Stream an object (supports `Range`, resumable) |
| any other route | 404; the Worker has no write or delete endpoint |

All routes require Cloudflare Access and support only `GET` and `HEAD`.

## Locking it down further

* Set `ALLOWED_PREFIX` to the narrowest subtree you intend to share.
* Add only the invited email addresses to the Access policy. No policy means
  Access denies everyone.
* Remove an address from that policy to revoke one person's access.
* Keep `workers_dev = false` so the Worker cannot be reached through an
  alternate public URL.
