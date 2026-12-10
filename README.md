# Custom Cursor Installer

![Made with AI](https://raw.githubusercontent.com/ajsem1337/ajsem1337/main/assets/made-with-ai.svg)

**Choose. Name it. Apply.**

Every time I reinstalled Windows, I ended up in Mouse Properties assigning the same 17 cursors one by one. I got tired of it, so I made this: pick your cursor files, give the scheme a name, click Apply. Done.

It is one small `.exe`. No installer, no administrator rights, nothing running in the background.

## How to use it

1. Download `CustomCursorInstaller.exe` from [Releases](https://github.com/ajsem1337/CustomCursorInstaller/releases) and run it.
2. Click **Choose files…** and select the pack's `install.inf`, or select the `.cur` and `.ani` files themselves (Ctrl+A in the folder works).
3. Check the list. Each cursor is matched to its role from the INF or from the file names. If a role is unclear, the app leaves it for you: use the folder button next to it to pick the right file, or ✕ to leave the Windows default.
4. Type a name and click **Apply**. The new cursors show up right away.

Zipped packs need to be extracted first (right-click → Extract All).

Windows may show a SmartScreen warning the first time, because the EXE is not code-signed.

## What it changes

- Copies the chosen cursors to `%LOCALAPPDATA%\Cursors\<scheme name>`.
- Saves the scheme for your Windows account in `HKCU\Control Panel\Cursors` and makes it active.
- Remembers the light/dark choice if you change it, in `HKCU\Software\CustomCursorInstaller`.

If anything fails along the way, the previous files and settings are put back. The INF is only read, never run.

## Going back

Open **Mouse Properties** (`main.cpl`) → **Pointers**, pick another scheme and click **Apply**. To remove a scheme, select it there and click **Delete**, then delete its folder in `%LOCALAPPDATA%\Cursors`.

## Building

Needs Rust 1.95 or newer, on Windows:

```
cargo build --release
```

The EXE ends up in `target\release`. `cargo test` runs the tests; the install tests use a separate test registry key, not your real cursor settings.

The old PowerShell version lives on the [`legacy-powershell`](https://github.com/ajsem1337/CustomCursorInstaller/tree/legacy-powershell) branch.

## License

MIT, see [LICENSE](LICENSE). The interface is built with [Slint](https://slint.dev), used under the Slint Royalty-free License.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

---

<p align="center"><sub>Built by <a href="https://github.com/ajsem1337">ajsem</a> with AI assistance.</sub></p>
