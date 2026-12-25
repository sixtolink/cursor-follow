# 喵随 MeowFollow（cursor-follow）

一只跟着鼠标跑的小黑猫，加一个实时点亮的鼠标按键指示器。Rust 写的，只依赖 `windows-sys`，单个 exe，托盘菜单可设置，无服务、无配置目录（设置存在 exe 旁的 `MeowFollow.ini`）。形象由灼晚设计。

| 项 | 值 |
|---|---|
| 主力机工程 | `C:\Users\Administrator\Documents\HomeLab\cursor-follow` |
| 可执行文件 | `bin\MeowFollow.exe`（约 6 MB，猫 76 帧与鼠标本体 46 帧精灵内嵌） |
| 运行 | 双击 exe；托盘图标右键菜单；`Ctrl+Alt+Shift+S` 显隐，`Ctrl+Alt+Shift+Q` 退出 |
| 仓库 | GitLab `root/cursor-follow`（main） |
| 文档 | [docs/README.md](docs/README.md)：仓库、路径、环境、验收命令 |

行为：待机（坐着甩尾、眨眼、动耳朵）；移动鼠标就追着跑并随方向转身；左键扑抓、右键坐起警觉、中键跳一下、滚轮抬头竖耳、侧键 X1 舔爪、X2 伸懒腰。鼠标按键指示器：指针旁的小鼠标，左/右/中键与两个侧键按下实时点亮，滚轮滚动有箭头。

构建：`. .\env.ps1; cargo build --release`（Rust 工具链隔离在 `.tools\rust`，不进 PATH）。
