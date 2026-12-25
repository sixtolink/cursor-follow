English | [简体中文](README.md)

# MeowFollow (cursor-follow)

A little black cat that chases your mouse pointer, with a tiny mouse charm dangling from its collar that lights up on clicks and scrolls. Written in Rust, shipped as a single exe with no installer; a tray menu holds all settings, and the only thing it writes is `MeowFollow.ini` next to the exe.

## Download & install

Grab `MeowFollow-vX.Y.Z-win-x64.zip` from [Releases](https://github.com/sixtolink/cursor-follow/releases), unzip and double-click `MeowFollow.exe`. Windows shows an "unknown publisher" warning because the exe is not code-signed (that needs a paid certificate) — click **More info → Run anyway**. Quit from the tray menu.

The same release includes `Xiaoyugan-cursors-vX.Y.Z.zip`: a "dried little fish" animated cursor set drawn in the same style as the cat (16 cursors). Unzip and double-click `安装.bat` (install) / `卸载.bat` (uninstall) — both scripts are plain PowerShell and only touch your own user profile.

## Behaviour

- Idle: sits, swishes its tail, blinks, twitches its ears; moving the mouse makes it run after the pointer and turn to face the direction of travel.
- Left click: crouches to pounce. Right click: sits up alert. Middle click: jumps. Wheel: pricks up its ears. Soft meows and purrs (can be muted from the tray).
- The mouse charm lights the pressed button in vermilion and animates a real-direction arrow when you scroll.
- Hotkeys: `Ctrl+Alt+Shift+S` show/hide, `Ctrl+Alt+Shift+Q` quit. Tray menu: visibility, charm, size, follow speed, coat, volume, start with Windows, quit.

## Building

Windows: `cargo build --release` with a stable Rust toolchain; the only dependency is `windows-sys`. The dev setup keeps its toolchain isolated under `.tools\rust` — dot-source `.\env.ps1` first.

Releases: push a `v*` tag and GitHub Actions builds, packages and publishes the Release.

## Inspiration

Inspired by **Bitan Paul's Cat Cursor** (@bitan_builds, <https://github.com/brocketdesign/cat-cursor>) — the app that replaces your pointer with a cat that chases it and reacts to what you do. This is an independent implementation; all code and art are our own and none of its assets are used. Character design by 灼晚, with concept images generated locally by ComfyUI (SDXL).

## License

[MIT](LICENSE)
