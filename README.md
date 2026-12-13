<div align="center">

# GTPS-Launcher

Connect your Growtopia client to a private server with one click.

[![Project Views](https://komarev.com/ghpvc/?username=gtps-launcher&label=PROJECT+VIEWS&style=for-the-badge)](#)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?style=for-the-badge&logo=windows)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-CE422B?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![License GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue?style=for-the-badge)](LICENSE)

[Join Discord Community](https://discord.specialgrowtopia.web.id/) &nbsp;&middot;&nbsp; [Features](#features) &nbsp;&middot;&nbsp; [Quick start](#quick-start) &nbsp;&middot;&nbsp; [Usage](#usage)

</div>

---

GTPS-Launcher starts Growtopia and relaxes the client's TLS peer verification in memory, so the game accepts a Growtopia Private Server (GTPS) certificate. It does not modify any file on your disk.

## Why use this launcher?

1. **No local CA install.** You do not add a certificate authority to the user's device.
2. **Easy to use.** Run one file and the launcher handles the rest.
3. **Easy to distribute.** Ship a single executable, with no extra setup.
4. **Legacy GTPS support.** Works with older Growtopia private-server setups.

## Features

| Feature | Description |
|---|---|
| One-click launch | Finds Growtopia, starts it, and applies the bypass. |
| Guided console | Shows color-coded, step-by-step status for each stage. |
| Automatic detection | Searches the common install locations, so you rarely set a path. |
| In-memory patch | Uses a vectored exception handler. Your `Growtopia.exe` on disk stays unchanged. |
| Self-cleaning | Removes its temporary hook and log files on exit. |
| Single-instance guard | Refuses to start when Growtopia is already running. |

## Requirements

| Requirement | Notes |
|---|---|
| Windows 10 or 11, 64-bit | The launcher runs on Windows only. |
| Growtopia installed | The launcher auto-detects standard install locations. |
| Rust toolchain | Needed only to build from source. Use `rustup` with the `x86_64-pc-windows-msvc` target. |

## Quick start

Download `GTPS-Launcher.exe` from the releases, then run it:

```powershell
.\GTPS-Launcher.exe
```

Close Growtopia first if it is open. The launcher starts the game for you. When the green `SIAP DIGUNAKAN` box appears, play as usual and keep the window open.

### Build from source

```powershell
.\build_rust.ps1
```

The script builds both crates and writes `dist\GTPS-Launcher.exe`.

## Usage

```
GTPS-Launcher [--exe PATH] [--cwd PATH] [--wait SECONDS] [--once] [--quiet-timeout SECONDS]
```

| Option | Description |
|---|---|
| `--exe PATH` | Sets the path to `Growtopia.exe` and skips auto-detection. |
| `--cwd PATH` | Sets the working directory for the game process. |
| `--wait SECONDS` | Stops monitoring after the given number of seconds. |
| `--once` | Applies the bypass for the first connection, then detaches. |
| `--quiet-timeout SECONDS` | Stops after no new activity for the given number of seconds. |
| `--help` | Prints usage and exits. |

To set the game path without `--exe`, use the `GROWTOPIA_EXE` environment variable.

## How it works

1. The launcher starts `Growtopia.exe` in its own process.
2. It injects a small hook DLL that installs a vectored exception handler.
3. When the client reaches the TLS verification routine, the handler clears the OpenSSL verify mode so the client accepts a private-server certificate.
4. The launcher keeps the hook active while you play, then restores the original state and cleans up on exit.

The launcher patches only the running process. It never patches files on disk, so the original game binary stays intact.

## Contributing

1. Fork the repository.
2. Create a feature branch: `git checkout -b feature/my-change`.
3. Commit your changes and open a pull request.

Keep changes focused, and run a clean build with `.\build_rust.ps1` before you submit.

## Community and support

For questions, bug reports, or updates, join the Discord community:

<div align="center">

[![Join Discord Community](https://img.shields.io/badge/Join-Discord%20Community-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.specialgrowtopia.web.id/)

</div>

## Disclaimer

Use this project only with Growtopia Private Servers that you own or are authorized to use. It is not affiliated with, endorsed by, or connected to Ubisoft or the official Growtopia game. You use it at your own risk and under the terms of any server you connect to.

## License

Distributed under the GNU General Public License v3.0. See [`LICENSE`](LICENSE) for the full text.
