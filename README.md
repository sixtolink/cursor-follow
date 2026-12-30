[English](README.en.md) | 简体中文

# 喵随 MeowFollow（cursor-follow）

一只跟着鼠标跑的桌面猫，加一个挂在它身上、会随动作摆动的鼠标挂件（按键/滚轮实时点亮）。Rust 编写，无需安装；托盘菜单可设置，不加服务、驱动。Windows 是单个 exe（设置存在 exe 旁的 `MeowFollow.ini`）；macOS 是 `MeowFollow.app`；Linux 是单个二进制（设置存在用户配置目录）。

**官网（在线体验·下载）：[meowf.lwertp.com](https://meowf.lwertp.com/)**

在托盘的「猫咪品种」里可切换十四种猫。奶牛猫的毛色以黑为主，金黄色的双眼之间有一道细白纹，沿鼻梁向下展开，连着雪白的口鼻和下巴。胸口和四只爪子也是白的。阿比西尼亚猫身形修长，耳朵大，红棕色的毛尖细密，背线和尾尖颜色更深。浅奶银色的曼基康有一双大圆眼和四条小短腿，额纹很淡，红围巾上挂着金边招财吊牌。[查看十四种猫的动作预览](sprites/preview.png)。

从 v0.11.0 起，桌面版和网页只内置默认的橘白虎斑。首次选择其他猫时，喵随从官网按需下载对应的品种包，核对 SHA-256 后切换。桌面版把包缓存在设置文件旁的 `MeowFollow-coats/v1/` 中，之后可离线使用。网页版使用浏览器缓存。详见[品种包与离线使用](docs/运行与快捷键.md#品种包与离线使用)。

在托盘的「猫咪品种 → 删除品种包」里，点选未使用的猫即可清掉它的本地缓存。当前品种单独列在末尾，确认删除后会切回橘白虎斑。重新选择已删除的品种需要联网下载。

## 下载安装

在[官网下载区](https://meowf.lwertp.com/#download)选择平台。默认从杭州下载，连接失败时可点同一栏的「GitHub 备用」。两条链接指向同一版本、同名的压缩包。

| 平台 | 文件 | 说明 |
|---|---|---|
| Windows 10/11 x64 | `MeowFollow-vX.Y.Z-win-x64.zip` | 解压后双击 `MeowFollow.exe`；“未知发布者”提示点“更多信息 → 仍要运行”（没有买代码签名证书） |
| macOS 13+（Apple Silicon / Intel） | `MeowFollow-vX.Y.Z-macos-universal.zip` | 解压得 `MeowFollow.app`，首次右键 → 打开（ad-hoc 签名，Gatekeeper 会拦一次）；菜单栏图标 |
| Linux x64（X11 会话） | `MeowFollow-vX.Y.Z-linux-x64.tar.gz` | 解压后运行 `./MeowFollow`；需 `libasound2`；**不支持 Wayland**（登录时选 Xorg 会话），无托盘宿主时只剩快捷键 |

`Xiaoyugan-cursors-vX.Y.Z.zip` 是与猫同画风的小鱼干主题 Windows 系统指针（17 个动画指针），解压后双击 `安装.bat` 生效，`卸载.bat` 恢复默认。

## 行为

- 小猫面向鼠标，随鼠标移速从小步慢走过渡到奔跑。静止约 2 秒后坐下，近处绕圈时坐着跟看，移远才起身追。静止约 15 秒后趴睡，再移远时先原地醒来。摇晃晕倒后，猫会在原地完成约 2.4 秒的动画再追。
- 单击左键、右键或中键分别伸出左爪、右爪或双爪，原地双击分别扑抓、竖耳或跳跃。滚轮向上前空翻，向下后空翻。可在托盘调节[真猫录音](sounds/README.md)的音量或静音。
- 鼠标挂件：左/右/中键按下实时点亮，滚轮按真实方向走箭头。
- 快捷键：`Ctrl+Alt+Shift+S` 显隐（mac 上对应 `Control+Option+Command+S`，`Q` 退出）。托盘菜单：显隐、挂件、大小、跟随速度、毛色、音量、开机自启、语言、检查更新、退出。
- 平台差异：Windows 可选用小猫替代系统指针、可恢复默认指针；macOS/Linux 不做这两项。macOS/Linux 版目前**编译通过、未真机验证**，欢迎反馈。

## 更新和配置

从 v0.7.0 或更早版本升级时，先退出喵随，手动替换一次原位置的程序。Windows 只替换 exe，保留同目录的 `MeowFollow.ini`。macOS 和 Linux 沿用用户配置目录。

点击托盘的「更新日志」可直接打开[官网日志窗口](https://meowf.lwertp.com/#changelog)，查看本版和往期更新。

想收到新版提醒、自己决定何时安装，可以在托盘开启「更新推送」，关闭「自动更新（下载并重启）」。小猫显示时，喵随每小时检查一次官网签名清单。收到提醒后，点击菜单顶部的「发现新版本 vX.Y.Z · 安装并重启」即可安装该版本。

自动更新每 24 小时独立检查一次。开启后，手动点「检查更新」也会自动安装新版。新装默认两项都开，升级时沿用原有设置。关闭两项会停止后台版本检查，仍可手动检查。选择或恢复未缓存的猫时，喵随仍会请求对应的品种包。

喵随只根据[官网签名清单](https://meowf.lwertp.com/updates.txt)判断是否升级，安装前核对压缩包的 SHA-256。两条线路都失败时保留原程序，可从托盘重试。重启后保留设置和显隐状态。安装目录需可写，详见[更新设置](docs/运行与快捷键.md#更新设置)。

从 v0.8.2 开始，右键托盘猫头，选择「官网下载页」即可打开[官网下载区](https://meowf.lwertp.com/#download)。自动更新优先从杭州下载，失败时尝试 GitHub 上的同版本安装包。v0.8.0 和 v0.8.1 仍从 GitHub 获取更新，连接困难时可从官网手动下载。

## 构建

Rust stable，依赖按平台拆在 `Cargo.toml` 的 target 段（Windows 只有 `windows-sys`）：

- Windows：`cargo build --release`（主力机开发环境工具链隔离在 `.tools\rust`，`. .\env.ps1` 后再构建）
- macOS：`cargo build --release --target aarch64-apple-darwin --target x86_64-apple-darwin`，用 `lipo -create` 合并成 universal，再按 `.github/workflows/ci-multi.yml` 打包 `.app`
- Linux：`sudo apt install libasound2-dev pkg-config && cargo build --release`（CI 用 ubuntu-22.04 基线，glibc 2.35）

## 网页体验

[官网画板](https://meowf.lwertp.com/)使用 [`web/meow_core`](web/meow_core) 将桌面版的跟随、骨架和绘制逻辑编译为 WebAssembly。GitHub 仓库维护 Rust 应用和这个核心。官网页面由独立的 GitLab 仓库维护，本地检出到 `site/`，构建桌面应用时无需下载站点。

Windows 下运行 `.\web\build-wasm.ps1`，产物默认写入 `site\meow`。只验证核心时可用 `-OutDir .\target\meow` 指定独立输出目录，详见[开发与构建](docs/开发与构建.md)。

## 发版

运行 `.\release.ps1` 做本地检查，确认发布时执行 `.\release.ps1 -Publish`。GitHub Actions 在三平台通过后发布四个包和 `SHA256SUMS`。详见[发版与官网同步](docs/发版与官网同步.md)。

## 灵感来源

喵随的灵感来自 [Bitan Paul（@bitan_builds）](https://x.com/bitan_builds) 在 X 上发布的 [Cat Cursor 演示](https://x.com/bitan_builds/status/2136065279038029899)。演示里的小猫会跟着鼠标跑，点击时伸爪，调节音量时还会喵一声。

喵随独立开发，未使用 Cat Cursor 的代码或素材。猫咪形象由灼晚设计，参考了本地用 ComfyUI（SDXL）生成的概念图。

## 许可证

[MIT](LICENSE)
