# 燕随 SwallowFollow

一只跟着鼠标飞的国风燕子：透明置顶、点击穿透的小窗口里放一只青黛燕子，待机时在指针旁悬停，移动鼠标它会追着飞，点击会啄一下，滚轮会摆尾。Rust 写的，只依赖 `windows-sys`，单个 exe，无托盘、无配置、无常驻服务。

| 项 | 值 |
|---|---|
| 主力机工程 | `C:\Users\Administrator\Documents\HomeLab\cursor-follow` |
| 可执行文件 | `bin\SwallowFollow.exe`（约 3.3 MB，48 帧精灵内嵌） |
| 运行 | 双击 exe。`Ctrl+Alt+Shift+S` 显隐，`Ctrl+Alt+Shift+Q` 退出；`--hide-cursor` 隐藏系统指针并画湖光点 |
| 仓库 | GitLab `root/cursor-follow`（main） |
| 文档 | [docs/README.md](docs/README.md)：仓库、路径、环境、验收命令 |

构建：`. .\env.ps1; cargo build --release`（Rust 工具链隔离在 `.tools\rust`，不进 PATH）。
