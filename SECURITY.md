# Security policy

## What counts as a security issue

rztray and rzctl run as your user, talk to USB and Bluetooth devices, store a few values in the registry and can replace their own program files with an update. A security issue is anything that lets that go further than intended, for example:

- the updater downloading or installing something other than the release's own `rztray.exe` and `rzctl.exe` after checking them against its `SHA256SUMS`, installing them somewhere other than the folder rztray runs from, fetching over plain HTTP, or asking any host other than github.com and the hosts under `githubusercontent.com` that GitHub serves release files from;
- the update check sending more than [docs/install.md](docs/install.md#updates) describes;
- a crafted device reply, network response or downloaded file causing memory unsafety (a crash in `unsafe` code, an out-of-bounds read or write) or running code;
- rztray or rzctl writing or deleting anything outside their own files and settings (the program folder during an update, `HKEY_CURRENT_USER\Software\rztray`, the autostart value `rztray`, `%LOCALAPPDATA%\rztray`, and files you choose to save, such as a dump, each written through a temporary file `rztray-<number>-<number>.tmp` in the same folder);
- a device being sent a write that the rules in [CONTRIBUTING.md](CONTRIBUTING.md#how-a-device-goes-from-untested-to-verified) should have stopped, such as a write during a dump.

## How to report

Report it privately through GitHub's private vulnerability reporting: on the repository's **Security** tab, choose **Report a vulnerability**. The maintainers have to enable this when the repository is published; if the button is missing, open an ordinary issue that asks for a private channel and leave the details out of it.

Please include the version, what you did, what happened and, if you can, a proof of concept. The report stays private until a fix is released.

## What not to report there

Ordinary bugs, crashes without a security impact, and requests for unsupported devices go to the [issue forms](../../issues/new/choose) instead.

## Supported versions

Only the latest release gets fixes. There is no bug bounty.

## What rztray does not protect against

- **A compromised release or GitHub account.** The updater checks each download against the `SHA256SUMS` of the same release. The checksums come from GitHub over the same HTTPS connection as the files, so they are not a second, independent proof: they catch a download that was cut short, corrupted or not the release's file. What keeps a file from being swapped on the way is HTTPS alone. Whoever can publish a release can publish matching checksums, and so can whoever can answer in GitHub's place (for example a proxy that inspects HTTPS with a certificate your Windows trusts).
- **Unsigned programs.** The exes are not code-signed, so Windows cannot tell you who built them. Releases made while the repository is public carry a build provenance attestation you can check by hand with `gh attestation verify` (see [docs/install.md](docs/install.md#checking-the-download)); the updater does not check it.
- **Other programs running as you.** Anything that runs under your account can replace rztray's files or settings, or talk to the devices itself.
