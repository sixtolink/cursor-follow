# cursor-follow 项目文档

主力机工程：`C:\Users\Administrator\Documents\HomeLab\cursor-follow`。本仓库放代码、精灵生成器与文档。

| 文档 | 内容 |
|---|---|
| [开发与构建](开发与构建.md) | 工具链、env.ps1、编译、精灵生成、卸载 |
| [运行与快捷键](运行与快捷键.md) | 模式、快捷键、开机自启、注意事项 |

## 环境与路径

| 项 | 值 |
|---|---|
| 仓库 | GitLab `root/cursor-follow`（`ssh://git@192.168.31.70:2223/root/cursor-follow.git`），默认分支 `main` |
| 主力机工作副本 | `C:\Users\Administrator\Documents\HomeLab\cursor-follow` |
| Hub 项目检出 | `/home/agent/workspaces/cursor-follow`（只读代码与文档，不在 Hub 编译） |
| Rust 工具链 | 隔离在 `.tools\rust`（rustc 1.101 stable-x86_64-pc-windows-gnu，rustup `--no-modify-path`），`. .\env.ps1` 激活 |
| 依赖 | 仅 `windows-sys 0.52`；crate 源走 rsproxy 镜像（`$env:CARGO_HOME\config.toml`） |
| 产物 | `bin\SwallowFollow.exe`，单文件 |

## 验收命令

```powershell
cd C:\Users\Administrator\Documents\HomeLab\cursor-follow
. .\env.ps1; cargo build --release          # Finished release profile
Get-Process SwallowFollow                    # 运行中：内存约 8 MB，CPU ≈ 0
```
