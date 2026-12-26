# AGENTS.md · cursor-follow

先读 `docs/README.md` 与 `docs/开发与构建.md`。Rust 工程，入口 `src/main.rs`，猫和托盘头像由 `src/rig.rs`、`src/cat.rs`、`src/face.rs` 与 `src/canvas.rs` 实时生成。产品名「喵随 MeowFollow」。

- Windows 的 Rust 工具链隔离在 `.tools\rust`（rustup `--no-modify-path`），开发先执行 `. .\env.ps1`。不改系统 PATH、不装全局工具。
- 依赖按平台拆在 Cargo.toml 的 target 段：Windows 只允许 `windows-sys`；macOS 用 objc2 系，Linux 用 x11rb / ksni / global-hotkey / cpal（见 docs/架构/平台抽象层.md）。不引入设计之外的依赖。Windows 保持单文件 exe，设置落 exe 旁的 ini；macOS/Linux 设置落用户配置目录。不加服务、驱动或其它落盘。
- 尾坠与独立指针皮肤改动走生成器，不手改 `mouse.bin` 或 `.ani`。使用已装 Pillow 的隔离 Python 环境，不全局安装依赖。
- GitHub 仓库维护桌面应用和 `web/meow_core/`。本地 `site/` 是独立的 GitLab 站点工作区，根目录的 `.gitignore` 将其排除。按仓库分别提交。验证 WebAssembly 时执行 `.\web\build-wasm.ps1 -OutDir .\target\meow`，仅更新站点时使用默认输出 `site\meow`。
- `target/`、`.tools/`、`bin/` 不入库；提交走 pathspec，别卷别人的改动。
- 文档只写现状；菜单项、快捷键、行为变了，同一提交里改文档。
