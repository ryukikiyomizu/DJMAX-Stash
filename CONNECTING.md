# Connecting to DJMAX Stash

## For invited friends

The shared stash is private at `https://fursekai.app` and uses Cloudflare Zero Trust Access. Ask the stash owner to invite the email address you plan to use. The app is read-only: it can browse and download stash files, and shows which DLCs and songs are already on your disk.

1. Extract `DJMAX-Stash-for-friends.zip` into a folder (keep `DJMAX-Stash.exe`, `cloudflared-windows-amd64.exe`, and `config.json` together).
2. Double-click `DJMAX-Stash.exe` and click **Sign in** in the top toolbar.
3. Enter your invited email in the browser page and paste the one-time PIN Cloudflare sends to your inbox.
4. Return to DJMAX Stash — the DLC tree loads automatically. Click any DLC, folder, or song to inspect its files on the right, or filter by **Missing** / **Partial** / **On Disk**.

No Python installation or shared stash token is required.

## Owner setup

The `fursekai.app` Worker is protected by a Cloudflare Access allow policy for invited email addresses (`workers_dev = false`, `REQUIRE_ACCESS = "true"`, read-only `BUCKET` R2 binding). Add or remove friends in the Cloudflare Zero Trust Access policy, then package a fresh friends ZIP with:

```powershell
cargo build --release
.\target\release\DJMAX-Stash.exe package --package-url https://fursekai.app --package-root-prefix ""
```

For an alternate self-hosted deployment that uses an `APP_TOKEN` instead of Cloudflare Access, see [`worker/README.md`](worker/README.md).
