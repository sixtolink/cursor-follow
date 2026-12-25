# cursor-follow 项目文档

- Windows 工作副本：`C:\Users\Administrator\Documents\HomeLab\cursor-follow`
- 仓库：GitLab `ssh://git@192.168.31.70:2223/root/cursor-follow.git`，默认分支 `main`
- 运行：[操作、音效和设置](运行与快捷键.md)；开发：[工具链、精灵和模块](开发与构建.md)

## 验收

```powershell
. .\env.ps1
cargo test --locked --offline
cargo build --release --locked --offline
```

运行 `bin\MeowFollow.exe`，确认只有一只猫，普通指针变成小点；对照[精灵预览](../sprites/preview.png)检查走跑、出爪、翻滚、摇晃和睡醒。调音量应听到喵声，关闭互动音效后动作仍在。隐藏时原指针恢复，再显示时重新启用，退出后原方案保持不变。
