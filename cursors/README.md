# 小鱼干 · Windows 动画指针

![奶油橘白小鱼和肉垫指针一览](preview.png)

完整解压后双击 **安装.bat**。仅为当前用户安装，不需要管理员权限、Python 或喵随。
这是独立的 Windows 方案；请先关闭喵随的替代指针功能，或退出喵随，以免它在上层替换指针。

双击 **卸载.bat** 还原首次安装前的指针。请保留解压的脚本和原方案的文件；重装不会覆盖首次备份。
安装器在 `%LOCALAPPDATA%\Cursors\Xiaoyugan` 保存指针和 `original.json`，不要手动删除。
它逐个加载验证 17 个文件后才切换方案，不改指针大小或辅助功能。切换失败会尝试回滚；
找不到有效备份时卸载会停止，不会强制重置为 Windows 默认方案。

## 维护

每种角色有 12 帧，内含 32、48、64 像素三档和固定热点。`nolo`、`crosshair`、`handwriting`
分别对应 Windows 的 `No`、`Crosshair`、`NWPen`。不需要运行生成器即可安装。

在本目录用 Python 3 和 Pillow 10.1+ 执行 `python -B gen_skin.py` 重新生成 `.ani` 和预览。
用 `python -B test_skin.py` 检查容器、透明掩码和热点；测试只读文件，不安装指针。
