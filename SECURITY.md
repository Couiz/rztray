# Security policy

## What counts as a security issue

rztray and rzctl run as your user, talk to USB and Bluetooth devices, store a few values in the registry and can replace their own program files with an update. A security issue is anything that lets that go further than intended, for example:

- the updater downloading or installing something other than the release's own `rztray.exe` and `rzctl.exe` after checking them against its `SHA256SUMS`, installing them somewhere other than the folder rztray runs from, or fetching over plain HTTP;
- the update check sending more than [docs/install.md](docs/install.md#updates) describes;
- a crafted device reply, network response or downloaded file causing memory unsafety (a crash in `unsafe` code, an out-of-bounds read or write) or running code;
- rztray or rzctl writing or deleting anything outside their own files and settings (the program folder during an update, `HKEY_CURRENT_USER\Software\rztray`, the autostart value `rztray`, `%LOCALAPPDATA%\rztray`, and files you choose to save, such as a dump);
- a device being sent a write that the rules in [CONTRIBUTING.md](CONTRIBUTING.md#how-a-device-goes-from-untested-to-verified) should have stopped, such as a write during a dump.

## How to report

Report it privately through GitHub's private vulnerability reporting: on the repository's **Security** tab, choose **Report a vulnerability**. The maintainers have to enable this when the repository is published; if the button is missing, open an ordinary issue that asks for a private channel and leave the details out of it.

Please include the version, what you did, what happened and, if you can, a proof of concept. The report stays private until a fix is released.

## What not to report there

Ordinary bugs, crashes without a security impact, and requests for unsupported devices go to the [issue forms](../../issues/new/choose) instead.

## Supported versions

Only the latest release gets fixes. There is no bug bounty.

## What rztray does not protect against

- **A compromised release or GitHub account.** The updater checks each download against the `SHA256SUMS` of the same release. That catches a file corrupted or swapped on the way from GitHub, not a release that was itself replaced: whoever can publish a release can publish matching checksums.
- **Unsigned programs.** The exes are not code-signed, so Windows cannot tell you who built them. Releases made while the repository is public carry a build provenance attestation you can check by hand with `gh attestation verify` (see [docs/install.md](docs/install.md#checking-the-download)); the updater does not check it.
- **Other programs running as you.** Anything that runs under your account can replace rztray's files or settings, or talk to the devices itself.
- **A folder others can write to.** The exes tell Windows to take the system libraries they import from System32 only, so a file such as `hid.dll` put beside them (in Downloads, for one) is not loaded in their place. That covers the libraries the exes name themselves, on Windows 10 1607 and later. Libraries that Windows' own components load afterwards are searched the way Windows decides, which can include the exe's folder. Keep rztray in a folder only you can write to, and don't run it from a shared one.
