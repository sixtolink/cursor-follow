English | [简体中文](README.md)

# MeowFollow (cursor-follow)

A desktop cat that chases your mouse pointer, with a tiny mouse charm dangling from its collar that lights up on clicks and scrolls. Written in Rust, no installer, no services or drivers; a tray menu holds all settings. Windows ships as a single exe (settings in `MeowFollow.ini` next to it), macOS as `MeowFollow.app`, Linux as a single binary (settings in your user config directory).

**Homepage (live demo · downloads): [meowf.lwertp.com](https://meowf.lwertp.com/)**

Choose from fourteen cats in the tray’s **Coat** menu. The **Cow cat** has a mostly black coat and golden eyes. A narrow white stripe between its eyes widens into a white muzzle and chin. Its chest and all four paws are white too. The **Abyssinian** has a slender build, large ears and a finely ticked reddish-brown coat with a dark stripe down the back and a dark tail tip. The **Munchkin** has short legs, big round eyes and faint forehead markings on a pale silvery cream coat. A gold-trimmed lucky charm hangs from its red scarf. [Preview all fourteen cats](sprites/preview.png).

Starting with v0.11.0, the desktop app and web demo include only the **Orange tabby** by default. When you first choose another cat, MeowFollow downloads its coat pack from the website and checks its SHA-256 against the expected value. The desktop app saves verified packs in `MeowFollow-coats/v1/` beside the settings file for offline use. On macOS and Linux, reading a pack requires `/usr/bin/openssl`, even when offline. The web demo uses the browser cache.

In the tray, choose **Coat → Remove coat packs**. Select an unused coat to delete its local copy. The current coat appears separately at the bottom. Confirm its removal to switch back to Orange tabby. You’ll need an internet connection to download a removed coat again.

## Download & install

Choose your platform on the [download page](https://meowf.lwertp.com/#download). The main links use the Hangzhou server. Each GitHub backup link points to the same filename and release tag.

| Platform | File | Notes |
|---|---|---|
| Windows 10/11 x64 | `MeowFollow-vX.Y.Z-win-x64.zip` | Unzip, double-click `MeowFollow.exe`. The "unknown publisher" warning is expected (no code-signing certificate) — **More info → Run anyway** |
| macOS 13+ (Apple Silicon / Intel) | `MeowFollow-vX.Y.Z-macos-universal.zip` | Unzip to `MeowFollow.app`; first launch: right-click → Open (ad-hoc signed, Gatekeeper warns once). Menu-bar icon |
| Linux x64 (X11 session) | `MeowFollow-vX.Y.Z-linux-x64.tar.gz` | Unzip, run `./MeowFollow`; needs `libasound2`; **Wayland is not supported** (pick an Xorg session at login); without a tray host only hotkeys work |

`Xiaoyugan-cursors-vX.Y.Z.zip` is a "dried little fish" animated cursor set for Windows drawn in the cat's style (17 cursors). Unzip and run `安装.bat` (install) / `卸载.bat` (uninstall) — plain PowerShell, user-profile only.

## Behaviour

- The cat faces the pointer and eases from a walk into a run as you move the mouse faster. After about 2 seconds it sits and watches you circle nearby. Move farther away to start a chase. After about 15 seconds it sleeps and wakes in place before following. A dizzy cat finishes its 2.4-second recovery before chasing again.
- Click the left, right or middle button to raise the left paw, right paw or both. Double-click to pounce, perk up the ears or jump. Scroll up for a front flip and down for a backflip. [Real cat recordings](sounds/README.md) play offline. Adjust the volume or mute them in the tray.
- The mouse charm lights the pressed button in vermilion and animates a real-direction arrow when you scroll.
- Hotkeys: `Ctrl+Alt+Shift+S` show/hide (`Control+Option+Command+S` on macOS), `Ctrl+Alt+Shift+Q` quit. Tray menu: visibility, charm, size, follow speed, coat, volume, start at login, language, check for updates, quit.
- Platform differences: replacing the system pointer and restoring default pointers are Windows-only. The macOS and Linux builds are **compiled and unit-tested but not yet verified on real machines** — feedback welcome.

## Updates and settings

For v0.7.0 and earlier, quit MeowFollow and replace the program once in its original location. Keep `MeowFollow.ini` beside the Windows executable. macOS and Linux continue to use the same per-user configuration.

Select **Release notes** in the tray to open the [changelog on the website](https://meowf.lwertp.com/#changelog) and browse current and previous versions.

To hear about new releases and choose when to install them, turn on **Update notifications** and turn off **Auto-update and restart** in the tray. While the cat is visible, MeowFollow checks the signed website manifest hourly. Select **Update available vX.Y.Z · Install and restart** at the top of the menu to install that version.

Automatic updates run on a separate 24-hour schedule. With this option on, **Check for updates** also installs any new release automatically. Both options default to on for new users. Upgrades keep your existing preferences. Turning both off stops background version checks. You can still check manually, and MeowFollow still fetches missing packs when you select a cat or restore your saved choice at startup.

Starting with v0.8.2, right-click the tray icon and choose **Official downloads** to open the [download section on our website](https://meowf.lwertp.com/#download). Automatic updates try Hangzhou first and fall back to the same release on GitHub. Versions 0.8.0 and 0.8.1 download updates from GitHub only. If GitHub is unreachable, download the update from our website.

Only the [signed website manifest](https://meowf.lwertp.com/updates.txt) determines which update MeowFollow offers. Both downloads must match the same SHA-256 digest. If both fail, the current app stays in place and you can retry from the tray. Updates preserve your settings and visibility across restarts. They need a writable installation directory and system tools (Windows tar, macOS OpenSSL/ditto/codesign, Linux OpenSSL/tar).

## Building

Rust stable; dependencies are split per platform in `Cargo.toml`'s target sections (Windows only pulls `windows-sys`):

- Windows: `cargo build --release` (the dev setup keeps its toolchain isolated under `.tools\rust` — dot-source `.\env.ps1` first)
- macOS: build both `aarch64-apple-darwin` and `x86_64-apple-darwin`, `lipo -create` them into a universal binary, bundle per `.github/workflows/ci-multi.yml`
- Linux: `sudo apt install libasound2-dev pkg-config && cargo build --release` (CI builds on ubuntu-22.04, glibc 2.35)

## Web demo

The [live demo](https://meowf.lwertp.com/) uses [`web/meow_core`](web/meow_core) to compile the desktop app’s movement, rigging and drawing code to WebAssembly. This GitHub repository contains the Rust app and the WebAssembly core. The website lives in a separate GitLab repository, checked out locally under `site/`. Building the desktop app does not require the website.

On Windows, run `.\web\build-wasm.ps1` to write the browser files to `site\meow`. To test the core separately, use `.\web\build-wasm.ps1 -OutDir .\target\meow`. See the [build guide](docs/开发与构建.md) for details.

## Releases

Run `.\release.ps1` for local checks. Use `.\release.ps1 -Publish` on a clean, synchronized main branch to push the version tag. GitHub Actions verifies all three platforms and publishes four packages with `SHA256SUMS`. See the [release guide](docs/发版与官网同步.md).

## Inspiration

MeowFollow was inspired by the [Cat Cursor demo](https://x.com/bitan_builds/status/2136065279038029899) that [Bitan Paul (@bitan_builds)](https://x.com/bitan_builds) shared on X. The cat follows the pointer, swats when you click and meows when you change the volume.

We developed MeowFollow independently and used no code or assets from Cat Cursor. 灼晚 designed the cats with reference to concept art generated locally using ComfyUI (SDXL).

## License

[MIT](LICENSE)
