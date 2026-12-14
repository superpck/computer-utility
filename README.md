# pk-computer-utility

A native Rust desktop utility for system metrics and reviewing files to clean.
Current version: **1.0.0**.

## Features

- Monitor CPU, memory, swap, disks, and available thermal sensors.
- Find junk, large files, and duplicate files for review.
- Move selected files to Trash or permanently delete them after confirmation.
- Build a native release app on Linux, macOS, or Windows.

## Run

Install Rust with Cargo, then run `cargo run --release`. The release binary is
created in `target/release/` (`pk-computer-utility.exe` on Windows).

## Build per OS

Run the matching script from the repository root on the OS you want to build
for. Rust and Cargo must be installed. These scripts create a native release
build; they do not cross-compile.

- Linux: `./scripts/build-linux.sh`
- macOS: `./scripts/build-macos.sh`
- Windows PowerShell: `.\scripts\build-windows.ps1`

The macOS script creates `target/release/pk-computer-utility.app` with the app
icon; open it from Finder to launch the GUI without a Terminal window. It also
leaves the raw binary in `target/release/`. Windows builds a GUI executable
without a console window. Linux builds a native executable; launching it from
a terminal keeps that terminal open, while launching it from a desktop
environment does not open a terminal.

On macOS and Linux, make the script executable if needed with
`chmod +x scripts/build-linux.sh scripts/build-macos.sh`.

## License

This project is distributed under the [MIT License](LICENSE).

See [CHANGELOG.md](CHANGELOG.md) for release history.

## Safety and scanning

- Nothing is selected automatically. Review paths before confirming either
  Trash or permanent deletion. Permanent deletion cannot be undone. Close apps
  that may be using the files first; caches can contain useful data.
- The junk scan searches platform cache locations and temporary files older
  than three days, installers directly in Downloads older than 14 days, and
  stale `node_modules` and `.angular/cache` folders under the home directory.
  Workspace folders are listed only when their inspected contents are also
  older than 30 days, and are checked again before deletion. Folder deletion is
  recursive; scan again before cleaning. Workspace discovery skips OS-managed home folders and Git and
  dependency directories. Symbolic links are not followed.
- Large-file and duplicate searches scan the home directory, excluding Git and
  Trash directories. The duplicate finder compares size, partial and full
  hashes, then verifies file bytes. Smart Select keeps the file with the
  oldest modification time in each group with known dates; review the result.
- Permission-denied entries are skipped; other scan and cleaning errors are
  shown in the app. A scan may take a long time and progress has no known
  total. Cancelled scans keep the previous results.
- Protected paths and the home root cannot be deleted. Paths are checked again
  before cleaning; changed files are refused. No filesystem check can prevent
  all races with other programs, especially for recursive folder deletion.
- Thermal data depends on OS support and permissions and may be unavailable.
  Disk and memory amounts are displayed in binary units (MiB/GiB).
