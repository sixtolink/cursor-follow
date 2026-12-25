# cursor-follow 项目文档

- Windows 工作副本：`C:\Users\Administrator\Documents\HomeLab\cursor-follow`
- 仓库：GitLab `git@github.com:sixtolink/cursor-follow.git`，默认分支 `main`
- 运行：[操作、音效和设置](运行与快捷键.md)；开发：[工具链、精灵和模块](开发与构建.md)；平台层设计：[平台抽象层](架构/平台抽象层.md)

## 构建（三平台）

`cargo build --release --locked` 三平台同一命令；平台依赖按 target 拆在 `Cargo.toml` 的 `[target.'cfg(target_os = …)']` 段，Windows 仍只有 `windows-sys` 一个依赖。CI（`.github/workflows/ci-multi.yml`）每次推送跑三平台：Windows `swallow-follow.exe`；macOS universal 二进制 + 最小 `MeowFollow.app`（ad-hoc 签名）；Linux 二进制按 ubuntu-22.04（glibc 2.35）基线编译。

- Windows：主力机 `. .\env.ps1` 后按下面的验收命令。
- macOS：`cargo build --release --locked`（Apple 稳定工具链即可，无系统包）；universal 包由 CI 的 `lipo` 合并产出。
- Linux：构建需 `libasound2-dev pkg-config`；运行需 X11 会话与 `libasound2`。

## 验收

```powershell
. .\env.ps1
cargo test --locked --offline
cargo build --release --locked --offline
}

运行 `bin\MeowFollow.exe`，切换七种猫，检查[实时矢量预览](../sprites/preview.png)对应的花色。绕着小猫画圈应原地转身，甩远时追跑或跳扑，停止后不回弹。检查拖动、滚轮、左右键、睡醒与静音；隐藏时恢复原指针，重新显示时恢复圆点。独立指针皮肤见 [cursors](../cursors/README.md)。