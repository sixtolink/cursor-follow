# 喵随 MeowFollow（cursor-follow）

一只跟着鼠标跑的小黑猫，加一个挂在尾巴下、会随动作摆动的鼠标挂件（按键/滚轮实时点亮）。Rust 写的，只依赖 `windows-sys`，单个 exe，托盘菜单可设置，无服务、无配置目录（设置存在 exe 旁的 `MeowFollow.ini`）。

## 下载安装

到 [Releases](https://github.com/sixtolink/cursor-follow/releases) 下载 `MeowFollow-vX.Y.Z-win-x64.zip`：解压后双击 `MeowFollow.exe` 即运行，无需安装；退出用托盘菜单。小鱼干主题系统指针在同一 Release 的 `Xiaoyugan-cursors-vX.Y.Z.zip`，解压后双击 `安装.bat`。

## 许可证

[MIT](LICENSE)。

## 灵感来源

灵感来自 **Bitan Paul（@bitan_builds）的 Cat Cursor**（<https://github.com/brocketdesign/cat-cursor>）：把系统指针换成一只会追着鼠标跑、按动作换动画的小黑猫。本项目是受它启发的 Windows 端独立实现，代码与美术均为自绘，未使用其素材；精灵形象由灼晚设计，并参考了本地 ComfyUI（SDXL）生成的概念图。

| 项 | 值 |
|---|---|
| 主力机工程 | `C:\Users\Administrator\Documents\HomeLab\cursor-follow` |
| 可执行文件 | `bin\MeowFollow.exe`（猫 76 帧与鼠标挂件 46 帧精灵内嵌） |
| 运行 | 双击 exe；托盘图标右键菜单；`Ctrl+Alt+Shift+S` 显隐，`Ctrl+Alt+Shift+Q` 退出 |
| 文档 | [docs/README.md](docs/README.md)：仓库、路径、环境、验收命令 |

行为：待机（坐着甩尾、眨眼、动耳朵）；移动鼠标就追着跑并随方向转身；左键伏低扑抓、右键坐起警觉、中键腾空跳、滚轮抬头竖耳。鼠标挂件：左/右/中键按下实时点亮，滚轮按真实方向走箭头。

构建：`. .\env.ps1; cargo build --release`（Rust 工具链隔离在 `.tools\rust`，不进 PATH）。

另含 `cursors/`：与猫同画风的小鱼干主题系统指针工程（`.ani` 写入器已验证系统可加载；安装/卸载脚本齐备，精灵待绘制）。
