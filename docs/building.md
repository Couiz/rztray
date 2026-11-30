# Building from source

On Windows, with [rustup](https://rustup.rs) and MinGW-w64 from [WinLibs](https://winlibs.com):

```powershell
winget install Rustlang.Rustup BrechtSanders.WinLibs.POSIX.UCRT
```

Then, in a new terminal (the old one doesn't see the updated `PATH`):

```powershell
rustup set default-host x86_64-pc-windows-gnu   # the GNU toolchain, not MSVC
rustup toolchain install   # in the checkout: the Rust release rust-toolchain.toml names
[Environment]::SetEnvironmentVariable('WINDRES', 'windres', 'User')   # WinLibs has no x86_64-w64-mingw32-windres
$env:WINDRES = "windres"   # the line above only applies to new terminals
Get-Item "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_*\mingw64\x86_64-w64-mingw32\lib\default-manifest.o" | Rename-Item -NewName default-manifest.o.disabled
cargo win                  # → target/x86_64-pc-windows-gnu/release/{rzctl,rztray}.exe
cargo test
```

The exes carry a PE load configuration that makes Windows take the DLLs they import from System32 only, never from the folder they are run from (see [SECURITY.md](../SECURITY.md)). The linker writes it only since binutils 2.45 (Ubuntu 26.04 has it; CI builds there). An older one links exes that work but lack it, without a warning: `bash tools/release.sh package <folder of the exes> <new folder>` tells, and CI and a release refuse such exes.

`rust-toolchain.toml` in the repository names the Rust release every build uses, with rustfmt, clippy and the Windows target; `rustup toolchain install`, run in the checkout, downloads it.

WinLibs links its own `default-manifest.o` into every exe, which clashes with rztray's manifest; hence the rename (redo it after updating WinLibs).

Or cross-compile from Linux/WSL:

```sh
rustup toolchain install   # in the checkout: the Rust release rust-toolchain.toml names
sudo apt install gcc-mingw-w64-x86-64
cargo win
cargo test           # protocol tests run on the host
```

With the repo on a Windows drive, build from WSL with `bash tools/build.sh`. It keeps cargo's target dir on the Linux filesystem, which is much faster than `/mnt/c`: each checkout gets its own `~/.cache/rztray-target-<hash of the checkout's path>` (`CARGO_TARGET_DIR` overrides it, and the script prints where the exes are), and `--install` copies the exes to `%LOCALAPPDATA%\Programs\rztray` and restarts rztray. An autostart entry that still points at the install folder of early development builds is repointed to the new folder. That old folder is never deleted: the script says it can be removed by hand, unless autostart still points into it in another form (such as `%LOCALAPPDATA%\...`), which it leaves alone and tells you how to fix (turn "Start with Windows" off and on in rztray's settings).

Copy the `.exe` files to a local folder, e.g. `%LOCALAPPDATA%\Programs\rztray`. Don't run them from `\\wsl.localhost`: Windows shows a security prompt for those paths, and "Start with Windows" would point at WSL.
