# cursor-follow 项目文档

主力机工程：`C:\Users\Administrator\Documents\HomeLab\cursor-follow`。本仓库放代码、精灵生成器与文档。产品名「喵随 MeowFollow」。

| 文档 | 内容 |
|---|---|
| [开发与构建](开发与构建.md) | 工具链、env.ps1、编译、精灵生成、结构、卸载 |
| [运行与快捷键](运行与快捷键.md) | 托盘菜单、行为动画、注意事项 |

## 环境与路径

| 项 | 值 |
|---|---|
| 仓库 | GitLab `root/cursor-follow`（`ssh://git@192.168.31.70:2223/root/cursor-follow.git`），默认分支 `main` |
| 主力机工作副本 | `C:\Users\Administrator\Documents\HomeLab\cursor-follow` |
| Hub 项目检出 | `/home/agent/workspaces/cursor-follow`（只读代码与文档，不在 Hub 编译） |
| Rust 工具链 | 隔离在 `.tools\rust`（rustc 1.101 stable-x86_64-pc-windows-gnu，rustup `--no-modify-path`），`. .\env.ps1` 激活 |
| 依赖 | 仅 `windows-sys 0.52`；crate 源走 rsproxy 镜像（`$env:CARGO_HOME\config.toml`） |
| 产物 | `bin\MeowFollow.exe`，单文件；运行后生成 `bin\MeowFollow.ini` |

## 验收命令

```powershell
cd C:\Users\Administrator\Documents\HomeLab\cursor-follow
. .\env.ps1; cargo build --release          # Finished release profile
Copy-Item target\release\swallow-follow.exe bin\MeowFollow.exe -Force
Get-Process MeowFollow                       # 运行中：内存约 11 MB，CPU ≈ 0，托盘有图标
```
