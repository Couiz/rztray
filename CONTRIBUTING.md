# Contributing to rztray

Thanks for helping. This file says what helps most, how to build and test, and the rules the code follows. Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## What helps most

### 1. A dump from an untested device

Only two products have been tried on hardware: the Razer Viper V4 Pro and the Razer BlackWidow V3 Pro. Every other catalogued product is marked untested. `rzctl list` shows each connected device's status. A report from an owner is the only way an untested device gets checked.

Make a dump in one of two ways:

- `rzctl dump --out dump.txt` (all connected Razer devices; `rzctl dump SELECTOR --out dump.txt` for one, where `SELECTOR` is the number or product id `rzctl list` shows), or
- **Save diagnostics** on the device's Power & device page in rztray, where it is available (it is shown for untested devices that rztray can talk to).

What a dump contains:

- the program and version that wrote it (rzctl also adds its commit), the Windows version and the date;
- the devices dumped (all connected Razer devices, or the one selected) and their collections: product id, name, link, catalog status, interface, usage and report lengths, with device paths and container ids replaced by short hashes;
- for each of them, what that kind of device's dump reads: where it applies, its firmware (and the dongle's), serial number, layout and edition, and the settings in its entry with the decoded value and the raw bytes sent and received, or the error. Not every kind of device has a detailed dump yet: a camera's lists its controls without firmware or raw frames, and a few transports are only listed.

A dump only reads: the session is put in read-only mode, and any request that is not a read fails before it is sent. The one exception is the Ripsaw HD capture card, whose dump starts with the fixed initialisation report Synapse sends when it opens the card; it carries no setting. The serial number is masked except for its last four characters, in the raw bytes too. `--full-serial` turns the masking off; you don't need it for a report. The names Synapse gave the device's onboard profiles are masked too, always: a dump shows a `*` for each character, and in the raw bytes the whole name block (Synapse's id of the profile, the name and the start of its owner field) is `*`. Nothing else is masked, so look through the file before you attach it. `--probe` also tries an additional fixed set of read commands, where probing is implemented for the device's family, which helps when the entry is missing something.

Open a **Device report** issue and attach the file. Add what you tried (rztray page or `rzctl` command), what happened, and the firmware version if the dump or the Power & device page shows one. Use a dump made with the current release.

### 2. Bug reports

Use the **Bug report** form. Include the version (at the bottom of the settings window's sidebar when the window is tall enough, and on the first line of a dump), the Windows version, the device, the steps, and what you expected and got. If there is a crash log at `%LOCALAPPDATA%\rztray\crash.log`, paste its last lines in. Read them first: the log can hold the folder rztray runs from, and with it your Windows user name. Replace what you don't want published.

### 3. Code

Pull requests are welcome. For anything larger than a fix, open an issue first so we can agree on the approach. Read the rules below before you start.

## How a device goes from untested to verified

Each device entry has a status: verified or untested. On untested entries, rzproto (the library both programs use) enforces these rules for rzctl and rztray alike:

- A setting is written only after the same setting was read successfully in the same process. Otherwise the write fails before anything is sent.
- Values are checked against the entry's ranges. Where the data gives no range, rzproto uses its own conservative limits (for example the cooling pad's 500..2700 rpm and the AIO's 20..100 % duty cycle).
- After the write, the setting is read back. If the device answers with something else, the command reports that the setting was not kept.
- rztray shows only the controls whose read succeeded.

The exceptions are writes the firmware has no read for: custom lighting frames, whole-device effects on older devices, a controller's USB mode, profile resets and laptop mute LEDs are not read back (mute LEDs are not read first either), and a Core X's fixed fan speed is sent with only its manual mode read back. One more write is sent without being asked for: the dongles of the BlackShark V2 Pro (2023), Barracuda Pro and Barracuda get "set remote mode" before every other command, reads included, as Synapse sends it, with no read first and no read back. `rzctl raw` sends a command as given, without the rule, and prints a warning on untested devices.

Verified entries skip the read-first and read-back steps, so the bytes they send stay exactly as tested.

Today a device becomes verified when the maintainers change its status, after reviewing an owner's dump and report that its settings work on hardware, and record the firmware version it was confirmed on. There is no fixed checklist yet. Contributors don't change the status in a pull request.

The device tables, `crates/rzproto/src/catalog/gen/*.rs` and `crates/rztray/src/kbdpics/gen.rs`, are generated by a tool that is not part of this repository, because its input is not redistributable. Don't edit them by hand: corrections to a device's entry are made by the maintainers from a dump. If an entry is wrong, say so in a Device report with the dump attached. The two verified products are written by hand in `crates/rzproto/src/catalog/verified.rs`.

More detail: the rules as rzproto implements them are in [docs/protocol.md](docs/protocol.md#5-safety-rules-for-untested-devices), and what each kind of device can expect is in [docs/devices.md](docs/devices.md#capability-families).

## Building and testing

There are two supported ways to build, both described in [docs/building.md](docs/building.md):

- natively on Windows with rustup (toolchain `stable-x86_64-pc-windows-gnu`) and MinGW-w64 from WinLibs, or
- cross-compiling from Linux or WSL with the `x86_64-pc-windows-gnu` target and `gcc-mingw-w64-x86-64`.

`cargo win` builds the release exes; `cargo test` runs the tests on the host. With the repository on a Windows drive, `bash tools/build.sh` builds from WSL (`--fmt`, `--test` and `--clippy` add the format check, the tests and clippy; `--win-tests` builds the tests for Windows without running them).

CI runs the checks on every pull request, and a pull request must pass them. `tools/ci.sh` runs the same ones on your computer with one command; from a Windows checkout, `wsl -- bash tools/ci.sh`. They are these commands (and every `tools/test_*.sh` found in the checkout):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo test --workspace
bash tools/test_install.sh
bash tools/test_release.sh
cargo win
cargo deny --all-features check
```

and the same clippy, test and build steps with `--features rztray/demo`. `tools/test_install.sh` runs its PowerShell part when `powershell.exe` or `pwsh` is on `PATH` and skips it otherwise; the CI runner requires it. `cargo deny` needs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) installed (`cargo install --locked cargo-deny` in WSL); its configuration is `deny.toml`.

The script continues after failures, streams output, and prints a summary and failed log paths. It keeps the newest five `target-demo/ci.XXXXXXXX` log folders per checkout. `--fail-fast` stops early; `--list`, `--only STEP,...` and `--skip STEP,...` select checks. Partial runs cannot record a status. Build output uses the same per-checkout Linux cache as `tools/build.sh`, or `CARGO_TARGET_DIR`, with a separate demo directory.

Default targets keep their names: `~/.cache/rztray-target-<first 8 hex digits of sha256 of the checkout's real path>`, plus `-demo`. Pruning runs before either `.rztray-checkout` marker is written, so it can recover space on a full disk; failed marker writes stop with a free-space message and exit code 2. Both markers are refreshed on each build or CI run. Before building, the scripts remove caches whose marked checkout is missing or has no `.git` entry (a path under `/mnt/<drive>` is only considered gone when that drive is mounted), unmarked caches (including empty markers) with no changes at any depth for over a day, and markers older than `RZ_TARGET_MAX_AGE_DAYS` (7). They then remove the least recently used caches above `RZ_TARGET_MAX_GB` (40 GiB), protecting the current checkout's two directories and caches used within `RZ_TARGET_BUSY_MINUTES` (60). The busy window is checked again immediately before deletion and also protects expired markers, including when the age limit is zero; only a gone checkout bypasses it. Busy and current caches can keep the total above the cap. Each removal prints its reason and size; interrupted deletions are cleaned up next run. `RZ_TARGET_PRUNE=0` disables pruning. Below `RZ_MIN_FREE_GB` (10 GiB) free on the cache filesystem, the build stops with exit code 2; below twice that it warns. A caller-supplied `CARGO_TARGET_DIR` skips marking, pruning and space checks (used by CI and hermetic tests).

For agents:

- Never set `CARGO_TARGET_DIR` by hand or build with plain cargo into a directory of your own. Use `tools/build.sh` or `tools/ci.sh`.
- Put renders, logs and copies of executables in your own worktree's gitignored `target-demo/`. They leave with the worktree. Do not write them into Windows temp, `/tmp` or `~/.cache`.
- The thread that started delegates removes their worktrees only once their work is pushed and their threads are finished for good: `wsl -- bash tools/worktrees.sh --remove <name>...`. Use `--finished` only when the user asks.

`tools/worktrees.sh` runs from the main checkout or any worktree and lists every registered worktree and its verdict by default. `removable (clean, pushed, unlocked)` describes Git state, not whether a thread or process still uses it. Use `git worktree lock <path>` to protect one from this script. A T3 thread resumed after removal silently starts in an empty folder that is no repository; `git worktree add <same path> <branch>` restores its checkout. It fetches and prunes origin first, keeping PR heads under the private `refs/rztray/pull/*` namespace (`--no-fetch` uses existing branch and PR refs). Removal refuses the main checkout, the current checkout, locks, uncommitted changes including untracked files, and any commit reachable from HEAD that is not reachable from an origin remote-tracking ref or an origin PR head. Commits replaced by a force-push (rebase) stay kept; inspect and delete those worktrees by hand. Ignored files do not block removal. Explicit names or paths are the normal mode; `--remove --finished` additionally requires inactivity for `--min-age-hours N` (24 by default), using the newest root or Git admin entry mtime, including logs. `--dry-run` previews removals. The tool uses plain `git worktree remove`, never force, leaves branches and stash alone, and runs the full target-cache prune after real removal attempts (orphans, age and size cap). It never runs global worktree pruning. If the app holds an empty folder open, removal succeeds and the folder can be deleted once that process ends. If Git refuses and the worktree remains registered with its checkout .git entry, it reports kept. If the checkout is gone but its admin entry remains in use, it reports removed and exits successfully; a later manual `git worktree prune` clears that registration. If Git unregisters it but cannot delete files, it exits nonzero and prints the path of the unregistered leftover, holding the files git did not delete; delete that folder by hand once nothing uses it.

The workflow runs on GitHub's runner unless the repository variable `CI_RUNNER` names another one (a JSON list of labels, such as `["self-hosted","rztray"]`), which must already have the Rust toolchain with the Windows target, MinGW-w64, cargo-deny and `pwsh`. A release does not follow that variable: the exes it publishes are built on GitHub's runner, or on the one `RELEASE_RUNNER` names, so that nothing a pull request's code left on a runner can reach them. The workflow does not run on `main` after a merge: the merged tree was tested in its pull request.

When CI cannot run, a maintainer can record a local run instead: after pushing a clean commit, add `--status` to publish a `ci/local` commit status. This requires a complete run, no tracked changes or untracked non-ignored files, and HEAD accessible through the origin GitHub repository API. The script checks cleanliness and HEAD again before posting. `--status-dry-run` uses the same preconditions and prints the exact request without posting it. Check a PR with `gh pr checks N --repo OWNER/REPO`: no status means no recorded run on that head commit.

Opt in to Windows tests with `--win-tests`. These tests render to memory DCs or use invisible message-only windows; the script builds their harnesses, copies them to `target-demo/` and runs them through WSL interop. CI logs also stay under `target-demo/`. Ignored network tests stay ignored. This is additional coverage, not part of the CI checks.

### UI work without the hardware

The demo build runs rztray with simulated devices. From WSL, `bash tools/build.sh --demo` builds it in a separate cache and copies it to `target-demo\rztray-demo.exe`. The commands below call that exe `rztray-demo.exe`. Then:

```
rztray-demo.exe --demo all-pages [--lang pl] [--theme dark|light]
```

runs it as a tray app beside a real rztray, without touching its autostart entry. `--demo` also takes the preset `audio` or a list of product ids (`00E5,025A`). Add `--shots <folder>` to render every page of every simulated device and each flyout into BMP files without showing a window, then exit. The demo never contacts the network. The published release binaries never include it.

## Project rules

- **Lightweight.** Plain Win32 through `windows-sys`. No GUI frameworks and no heavy crates; new dependencies must pass `cargo deny`.
- **Nothing in the background.** People game while rztray runs. With no window open it does only this: a battery read every 60 seconds, a re-read when Windows reports that a device came or went or the PC woke up, and, unless turned off, one update check a day (a single request, described in [docs/install.md](docs/install.md#updates)). Nothing else may run, poll or wake up on its own. Windows are created when they are opened and destroyed when they are closed.
- **Settings live in the device.** rztray and rzctl read and write what the firmware stores. Features that need a process running on the PC to work (host-played macros, software lighting animations, fan curves from host temperatures, audio processing) are out of scope. rztray's own registry key holds only its own preferences.
- **Verified devices send the same bytes.** `crates/rzproto/tests/golden_frames.rs` checks every frame sent to the two verified products byte for byte. A change that alters those frames is wrong unless that is its stated purpose.
- **A capability family is a vertical slice.** One family's code lives in `crates/rzproto/src/cap/<family>.rs`, `crates/rzctl/src/cmd/<family>.rs`, `crates/rztray/src/model/<family>.rs`, `crates/rztray/src/settings/sections/<family>.rs`, `crates/rztray/src/i18n/<family>.rs`, and for quick settings `crates/rztray/src/flyout/<family>.rs`. Keep changes to shared files (`session.rs`, `io/`, `proto/`, the dispatch lists) small and separate.
- **English and Polish.** Every string rztray shows is in `crates/rztray/src/i18n/`, with the English and Polish text side by side; a missing translation does not compile. If you can't write the Polish, say so in the pull request.
- **No copied code.** Don't copy code, comments or tables from Razer's software or from [openrazer](https://github.com/openrazer/openrazer) (GPL-2.0). Facts (product ids, command bytes, value ranges) may be restated in our own words and structures.
- **Tests.** A change in behaviour comes with a test. Protocol code is tested against the simulated device in `crates/rzproto/src/io/fake.rs`, so most tests run on any host.

## Pull requests

- Keep them small and about one thing.
- Say what changed and why, and what you tested: on which device (with its product id and firmware), or with the demo, or with tests only.
- Don't bump the version or add release headings to [CHANGELOG.md](CHANGELOG.md). If the change is visible to users, add a line under `## [Unreleased]`.
- Fill in the [pull request template](.github/pull_request_template.md).

## Licence

rztray is under the [MIT licence](LICENSE). By submitting a contribution you agree that it is licensed under the same terms. There is no contributor licence agreement.
