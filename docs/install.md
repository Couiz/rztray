# Installing, updating and removing rztray

The short version is in the [README](../README.md#install). This page has the details: how to check a download, what the update check sends, what removing rztray deletes, how it gets along with Synapse, and where the crash log is.

## Install

rztray has no installer. Download `rztray-X.Y.Z-windows-x64.zip` from the [latest release](../../../releases/latest), unpack it to a folder of your own (e.g. `%LOCALAPPDATA%\Programs\rztray`) and run `rztray.exe`. The zip holds both programs, the licence and the README; the release also has the two exes on their own. To start rztray with Windows, turn on "Start with Windows" in its settings. That stores the path of `rztray.exe`; if you move its folder later, rztray corrects the entry the next time it starts, once nothing is left at the old path.

## Checking the download

To check the download, put `SHA256SUMS` from the same release next to it and run, in PowerShell in that folder:

```powershell
Get-Content SHA256SUMS | ForEach-Object {
    $hash, $name = $_ -split '  '
    if (Test-Path $name) { '{0}: {1}' -f $name, ((Get-FileHash $name -Algorithm SHA256).Hash -eq $hash) }
}
```

Each file you downloaded should say `True`.

The exes are not code-signed, so Windows SmartScreen warns the first time you run them ("Windows protected your PC"): click **More info**, then **Run anyway**. Check the download first if you want to be sure it is the one the release built.

Releases made while the repository is public carry a build provenance attestation: GitHub's signed record that the files were built by this repository's release workflow from the tagged commit. With the [GitHub CLI](https://cli.github.com), verify a file with `gh attestation verify rztray-X.Y.Z-windows-x64.zip --repo OWNER/rztray`, where `OWNER/rztray` is the repository the release page belongs to (it works the same for `rztray.exe` and `rzctl.exe`).

## Updates

rztray checks whether a newer release is out: about 20 seconds after it starts (skipped while a fullscreen game or presentation runs) and when the settings window opens, at most once a day. The check is one HTTPS `HEAD` request to `https://github.com/Couiz/rztray/releases/latest`, sent through the system's proxy settings with `User-Agent: rztray/<version>` and nothing else: no cookies, no credentials, no identifiers, no device information. GitHub answers with a redirect to the latest release's tag, which rztray reads without following it. A newer version shows on the "rztray settings" page and as a line in the tray menu; **Release notes** opens its page. Turn "Check for updates" off on the "rztray settings" page and nothing is requested.

Installing it is one click: **Install**, beside "Release notes", asks first, then downloads the release's `SHA256SUMS`, `rztray.exe` and (if it is installed beside it) `rzctl.exe` from `https://github.com/Couiz/rztray/releases/download/vX.Y.Z/`, the same way as the check (no cookies, no credentials). GitHub answers each of these with a redirect to the host that serves the file (`release-assets.githubusercontent.com` at the time of writing). rztray follows a redirect only over HTTPS and only to github.com or a host under `githubusercontent.com`; any other redirect fails the install, and no other host is asked. Each file is checked against `SHA256SUMS` as it is downloaded, and read back from disk and checked again just before anything is replaced; then the old exes are renamed to `.old`, the new ones put in their place, and rztray says so, exits and starts again. If a rename fails, the ones before it are undone; if undoing fails too, rztray says exactly which file to rename back, and in which folder. Exiting rztray, or signing out, waits briefly for renames under way, and none start after that. The `.old` files go at the next start. Your device settings are not touched. If the download or the check fails, the program files stay as they were and the settings page says why. The exes are not signed, and the checksums come from GitHub over the same HTTPS connection as the files: they guard against a download that was cut short, corrupted or not the release's file, not against a release that was itself compromised, nor against someone who can answer in GitHub's place. HTTPS alone keeps a file from being swapped on the way.

rztray refuses to install, and says to download from the [Releases page](https://github.com/Couiz/rztray/releases) instead, when it does not run as `rztray.exe` from a folder it can tell, when that folder or the exe is reached through a link or junction, or when update checks are off. Where it runs from is checked when you click **Install** and again just before the files are replaced. Installed with winget (its folder is under `\WinGet\`), it says to use `winget upgrade rztray`. A folder it cannot write to is reported when the install fails.

## Removing rztray

rztray has no installer. To remove what it left on the PC, click **Remove rztray…** in the "rztray on this PC" row at the end of the "rztray settings" page. After you confirm, it waits for changes still being sent to a device, then deletes:

- the autostart value `rztray` under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`,
- its settings, `HKEY_CURRENT_USER\Software\rztray`,
- `crash.log`, `crash-demo.log` and the battery histories (`battery-*.rzb`, and a `battery-*.tmp` that an interrupted save of one may have left) in `%LOCALAPPDATA%\rztray`, then that folder if nothing else is in it (anything else is left, and the last message lists it).

It does not look for files you saved yourself. **Save diagnostics** writes through a temporary file `rztray-<number>-<number>.tmp` beside the file you chose and renames it when it is complete; one can stay behind only if rztray was stopped in the middle of a save, and is yours to delete.

Then it quits and says where its program files are. A program cannot delete itself: delete that folder, or run `winget uninstall rztray` if you installed it with winget. Settings stored in your devices stay in the devices.

## Coexisting with Synapse

Both programs work while Synapse runs, but the two can overwrite each other's settings. If a command reports a response for another command, Synapse was talking to the device at the same moment; run it again. `rzctl` and `rztray` take turns through a shared lock per device, so they do not clash with each other.

While it runs, Synapse puts the keyboard in a driver mode in which it draws the lighting itself; it hands the keyboard back when it quits. If it did not (it was killed), the keyboard's own effects and Fn keys wait for it: `rzctl kbd mode normal`, or the button on the Lighting page, fixes that.

## If rztray crashes

If rztray crashes, it first appends a line (time, version, where and why) to `%LOCALAPPDATA%\rztray\crash.log`, which keeps the last 64 KB. Include it in a bug report, after reading it: a line can name the folder rztray is installed in, and with it your Windows user name.
