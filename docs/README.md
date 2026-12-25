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

运行 `bin\MeowFollow.exe`，切换七种猫，检查[实时矢量预览](../sprites/preview.png)对应的花色。绕着小猫画圈应原地转身，甩远时追跑或跳扑，停止后不回弹。检查拖动、滚轮、左右键、睡醒与静音；隐藏时恢复原指针，重新显示时恢复圆点。独立指针皮肤见 [cursors](../cursors/README.md)。
