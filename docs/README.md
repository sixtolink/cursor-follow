# cursor-follow 项目文档

- [GitHub 主仓库](https://github.com/sixtolink/cursor-follow) 的 `main` 分支维护桌面程序和 `web/meow_core/`。
- [官网](https://meowf.lwertp.com/)由独立的 GitLab 仓库维护，本地工作区为 `site/`。验证桌面程序时无需检出官网。
- 运行：[操作、音效和设置](运行与快捷键.md)；开发：[工具链、精灵和模块](开发与构建.md)；平台层设计：[平台抽象层](架构/平台抽象层.md)

- [发版与官网同步](发版与官网同步.md)

## 构建（三平台）

`cargo build --release --locked` 三平台同一命令；平台依赖按 target 拆在 `Cargo.toml` 的 `[target.'cfg(target_os = …)']` 段，Windows 仍只有 `windows-sys` 一个依赖。CI（`.github/workflows/ci-multi.yml`）每次推送跑三平台：Windows `swallow-follow.exe`；macOS universal 二进制 + 最小 `MeowFollow.app`（ad-hoc 签名）；Linux 二进制按 ubuntu-22.04（glibc 2.35）基线编译；Ubuntu job 还在 Xvfb + xcompmgr 下冒烟（进程活过 3 秒、第二实例以 0 退出）。

- Windows：主力机 `. .\env.ps1` 后按下面的验收命令。
- macOS：`cargo build --release --locked`（Apple 稳定工具链即可，无系统包）；CI 产出 universal 二进制和最小 `MeowFollow.app`（ad-hoc 签名，从浏览器下载后要右键「打开」）。开机自启只在从 `MeowFollow.app` 运行时可用（裸二进制能跑但不能自启）；设置在 `~/Library/Application Support/MeowFollow/MeowFollow.ini`；热键 ⌃⌥⇧S / ⌃⌥⇧Q。做不到：替代指针、忙碌指针检测、托盘毛色（模板图）。
- Linux：构建需 `libasound2-dev pkg-config`；运行需 X11 会话与 `libasound2`。**只支持 X11 会话**：Wayland 会话请在登录时选 Xorg（GNOME 41+ / Fedora 41+ 若没有 Xorg 会话则暂不支持）；没有合成器时启动即退出并提示，没有托盘宿主（StatusNotifierItem）时降级为只剩热键和 ini。设置在 `$XDG_CONFIG_HOME/MeowFollow/meowfollow.ini`，开机自启写 `~/.config/autostart/MeowFollow.desktop`；热键 Ctrl+Alt+Shift+S / Q。做不到：替代指针、忙碌指针、确认弹窗；菜单打开期间动画继续。

## 验收

```powershell
. .\env.ps1
cargo test --locked --offline
cargo build --release --locked --offline
```

运行 `bin\MeowFollow.exe`，依次切换十四种猫，对照[实时矢量预览](../sprites/preview.png)检查花色。确认阿比西尼亚猫的深色背线和尾尖、曼基康的短腿和带招财吊牌的红围巾清晰可见。奶牛猫的头、耳朵、背和尾巴应为黑色。确认金黄色双眼之间的窄白纹沿鼻梁向下展开，口鼻、下巴、胸口和四只爪子都呈白色。切换时托盘头像应同步变化，菜单语言保持不变。

检查[品种包与离线使用](运行与快捷键.md#品种包与离线使用)。默认橘白虎斑无需下载。首次选择其他品种后，确认 `bin\MeowFollow-coats\v1\` 中对应文件与仓库 `coats/v1/` 中的同名文件一致。阿比西尼亚猫对应 `11.txt`，曼基康对应 `12.txt`，奶牛猫对应 `13.txt`。断网重启后应能加载已缓存的猫。离线切换到未缓存的猫时应保留当前猫，联网后可重试。启动时若保存的品种包缺失且下载失败，应暂用橘白虎斑，保留原 `coat` 值。

绕着小猫画圈应原地转身，甩远时追跑或跳扑，停止后不回弹。检查拖动、滚轮、左右键、睡醒与静音。隐藏时恢复原指针，重新显示时恢复圆点。独立指针皮肤见 [cursors](../cursors/README.md)。

切换到曼基康，检查转身时红围巾贴合颈部、正面能看到流苏和金边吊牌，背面看不到吊牌。删除一个未使用的品种，确认当前猫保持不变。点末尾的「删除当前品种」，先取消，检查猫和缓存都没变。再确认删除，检查猫、头像和设置都切回橘白虎斑，重启不会再次下载。重新选择该品种时应下载并校验同名包。点「更新日志」，核对官网窗口显示当前发布版和可展开的历史版本。

检查[更新设置](运行与快捷键.md#更新设置)的两个开关能否独立保存。仅开推送时，发现新版应置顶安装项，同一次运行中对该版本只提醒一次，点击安装前不下载程序。两项都关时应停止后台版本检查，仍可手动点「检查更新」或按需下载品种包。
