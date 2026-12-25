# AGENTS.md · cursor-follow

先读 `docs/README.md` 与 `docs/开发与构建.md`。Rust 工程，入口 `src/main.rs`，猫和托盘头像由 `src/rig.rs`、`src/cat.rs`、`src/face.rs` 与 `src/canvas.rs` 实时生成。产品名「喵随 MeowFollow」。

- 主力机的 Rust 工具链隔离在 `.tools\rust`（rustup `--no-modify-path`），开发一律先 `. .\env.ps1`；不改系统 PATH、不装全局工具。
- 只允许 `windows-sys` 一个依赖；保持单文件 exe；设置只落 exe 旁的 ini，不加服务、驱动或其它落盘。
- 尾坠与独立指针皮肤改动走生成器，不手改 `mouse.bin` 或 `.ani`；生成用 ComfyUI 的 Python（`C:\AI\venv\Scripts\python.exe`，只为 Pillow），不在主力机另装 Python 包。
- `target/`、`.tools/`、`bin/` 不入库；提交走 pathspec，别卷别人的改动。
- 文档只写现状；菜单项、快捷键、行为变了，同一提交里改文档。
