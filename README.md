# Custom Cursor Installer

![Made with AI](https://raw.githubusercontent.com/ajsem1337/ajsem1337/main/assets/made-with-ai.svg)
[![CI](https://img.shields.io/github/actions/workflow/status/ajsem1337/CustomCursorInstaller/windows.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=F2C9DC&label=CI&labelColor=161B22)](https://github.com/ajsem1337/CustomCursorInstaller/actions/workflows/windows.yml)

**Choose. Name it. Apply.**

I got tired of assigning 17 cursors by hand after every Windows reinstall. This does it in one go.

Single `.exe`, no install, no admin rights.

## Use

1. Download `CustomCursorInstaller.exe` from [Releases](https://github.com/ajsem1337/CustomCursorInstaller/releases).
2. **Choose files…** – pick the pack's `install.inf` or its `.cur` / `.ani` files (extract ZIPs first).
3. Fix any role marked *Several files match*, type a name, **Apply**.

Files go to `%LOCALAPPDATA%\Cursors\<name>`, the scheme to `HKCU\Control Panel\Cursors`. To go back, pick another scheme in Mouse Properties (`main.cpl`).

The EXE is not code-signed, so SmartScreen may warn on first run.

## TODO

- Drag & drop files onto the window, once Slint supports dropping files from Explorer on Windows in a stable release.

## Build

```
cargo build --release
```

The old PowerShell version is on the [`legacy-powershell`](https://github.com/ajsem1337/CustomCursorInstaller/tree/legacy-powershell) branch.

## License

MIT. UI built with [Slint](https://slint.dev) under the Slint Royalty-free License.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

---

<p align="center"><sub>Built by <a href="https://github.com/ajsem1337">ajsem</a> with AI assistance.</sub></p>
