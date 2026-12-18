# Connecting to DJMAX Stash

## For invited friends

The shared stash is private at https://fursekai.app and uses Cloudflare Zero Trust Access. Ask Jen to invite the email address you plan to use. The app is read-only: it can browse and download stash files, but cannot upload or change them.

1. Extract the ZIP into a folder.
2. Open DJMAX-Stash.exe and press Sign in.
3. Enter an invited email in the browser page and use the one-time PIN Cloudflare sends to that inbox.
4. Return to DJMAX Stash. The list loads after sign-in; expand a DLC and its Songs row to browse song titles.

The friends ZIP includes Cloudflare's official cloudflared helper. Keep it beside DJMAX-Stash.exe. The app stores no shared stash token. Cloudflare Access checks each person's invited email before the Worker can list or download anything.

## Owner setup

The fursekai.app Worker is protected by a Cloudflare Access allow policy for invited email addresses. The Worker has workers_dev = false, uses the BUCKET R2 binding, and serves read-only list/download routes. Add or remove friends in the Access policy; send them the ZIP and have them sign in with an invited email.

For an alternate self-hosted deployment that uses an app token instead of Access, see worker/README.md. Do not distribute the Worker app token or any R2 credentials.
