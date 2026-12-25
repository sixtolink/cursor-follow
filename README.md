[English](README.en.md) | 简体中文

# 喵随 MeowFollow（cursor-follow）

一只跟着鼠标跑的小黑猫，加一个挂在它身上、会随动作摆动的鼠标挂件（按键/滚轮实时点亮）。Rust 编写，单个 exe，无需安装；托盘菜单可设置，无服务、无配置目录（设置存在 exe 旁的 `MeowFollow.ini`）。

## 下载安装

到 [Releases](https://github.com/sixtolink/cursor-follow/releases) 下载 `MeowFollow-vX.Y.Z-win-x64.zip`：解压后双击 `MeowFollow.exe` 即运行；退出用托盘菜单。Windows 会提示“未知发布者”，点“更多信息 → 仍要运行”即可（没有花钱买代码签名证书）。

同页面还有 `Xiaoyugan-cursors-vX.Y.Z.zip`：与猫同画风的小鱼干主题系统指针（16 个动画指针），解压后双击 `安装.bat` 生效，`卸载.bat` 恢复默认。

## 行为

- 待机：坐着甩尾、眨眼、动耳朵；移动鼠标就追着跑并随方向转身。
- 左键伏低扑抓、右键坐起警觉、中键腾空跳、滚轮抬头竖耳；有轻柔的猫声音效（可在托盘菜单关掉）。
- 鼠标挂件：左/右/中键按下实时点亮，滚轮按真实方向走箭头。
- 快捷键：`Ctrl+Alt+Shift+S` 显隐，`Ctrl+Alt+Shift+Q` 退出。托盘菜单：显隐、挂件、大小、跟随速度、毛色、音量、开机自启、退出。

## 构建

Windows：`cargo build --release`（需要 Rust stable，仅依赖 `windows-sys`）。本地开发环境的工具链隔离在 `.tools\rust`，`. .\env.ps1` 后再构建。

发版：推一个 `v*` 标签即可，GitHub Actions 会编译、打包并创建 Release。

## 灵感来源

灵感来自 **Bitan Paul（@bitan_builds）的 Cat Cursor**（<https://github.com/brocketdesign/cat-cursor>）：把系统指针换成一只会追着鼠标跑、按动作换动画的小猫。本项目是受它启发的独立实现，代码与美术均为自绘，未使用其素材；形象设计灼晚，并参考了本地 ComfyUI（SDXL）生成的概念图。

## 许可证

[MIT](LICENSE)
