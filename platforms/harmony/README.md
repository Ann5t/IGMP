# HarmonyOS 原生试听

用一台 ARM64 鸿蒙手机或平板对比同一段声景的原生播放与安卓兼容环境。工程的最低版本设为 HarmonyOS 6.0（API 20）。仅供本机调试，尚未完成真机验收，公开预览版没有鸿蒙下载项。

已经拿到生成的 DevEco 工程时，直接从[签名与运行](#签名与运行)开始。

## 从源码生成

在 Windows 上准备 DevEco Studio 26.0.1 和配套的 HarmonyOS Native SDK、Rust、Python 3.11+。先按照[开发说明](../../DEVELOPMENT.md#本机打包)准备可信的本机声景库和依赖许可文件。下面的命令从 IGMP 根目录执行。

```powershell
rustup target add aarch64-unknown-linux-ohos
python -B tools/runtime_notices.py harmony --soundscapes ../IGMP-Soundscapes --output out/harmony-notices.zip
python -B tools/harmony_preview.py --project "$HOME/Documents/IGMP-HarmonyOS" --notices out/harmony-notices.zip
```

- 目标目录必须尚不存在，避免覆盖已有的签名配置。可用 `--studio` 指定 DevEco 安装目录，用 `--toolchain` 指定已安装对应目标的 Rust 工具链。用 `--catalog` 指向含 `public.hex` 和 `library/catalog.json` 的本机目录，默认使用 `../IGMP-Soundscapes/out/preview`。
- 生成器核验本机目录签名及文件摘要，只暂存受支持声景引用的包内资源。公钥编入原生库。保管好本机开发密钥，选择自己审核过的目录。生成器不会登录账号、注册设备、安装应用或签名。
- 成功时能看到 `Verified` 和 `Unsigned debug HAP`。工程内的 `entry/build/default/outputs/default/entry-default-unsigned.hap` 不能直接装到手机上。调试外壳使用优化后的 Rust 库。

## 签名与运行

1. 用 DevEco Studio 打开**生成的目录**。先核对项目来源。连接自己的测试机并在手机上确认 USB 调试。
2. 打开「文件 → 项目结构 → Project → Signing Configs」，按[华为自动签名说明](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/ide-signing-auto/)为 `dev.igmp.player` 和这台设备配置调试签名。登录、授权、注册设备由账号所有者完成。签名文件和生成的根目录 `build-profile.json5` 留在本机。
3. 选择测试机，运行 `entry`。看到「本机声景库」后，先用强音争霸的合成示例对照播放。若需要分轨，在播放页打开「设置 → 从设备导入」，按[本地分轨格式](../../docs/S10使用与验证.md#本地分轨)多选生成的立体声 WAV 或旧版 PCM 文件，停止后重新打开声景。只使用有权使用的音频。选择 Minecraft 时先确认使用条件，再按需联网获取音频。
4. 用相同输出设备测试前台、回到桌面、锁屏、媒体键暂停与恢复、拔耳机和停止播放。遇到卡顿时记下时间和当前声景。在 DevEco 的 HiLog 里按标签 `IGMP` 过滤。暂停或关闭渲染器时，`OHAudio frames` 是累计写入帧数，`underruns` 是当前渲染器的欠载计数。计数为零也不能排除其他环节造成的卡顿。

## 组成和验证

- 同一个 Rust 播放会话和 Slint 视图负责声景库与播放。原生 OHAudio 回调从有界队列取 48 kHz、16 位立体声样本。渲染和文件选择留在界面侧。应用申请网络与后台长时任务权限，导入用系统文件选择器。
- ArkTS 通过 AVSession 连接媒体控制，播放期间请求音频长时任务。界面隐藏后停止绘制。系统拒绝后台任务时提示，蓝牙、锁屏、来电、耗电和不同厂商系统行为需要实机验证。
- `preview-media.json` 只为本次预览的对应声景修订提供中英文来源说明，更新试听库时一并核对。HAP 不含游戏原声或用户导入文件。

在 Windows 上用同一份声景库复测。以下命令要求 Node.js 和 DevEco SDK。SDK 不在默认位置时设置 `DEVECO_SDK_HOME`。测试在内存中模拟音频输出、媒体事件与文件选择，无法测得手机上的扬声器声音和耗电。

```powershell
node platforms/harmony/check.cjs
$env:IGMP_TEST_HAP_LIBRARY = "$HOME/Documents/IGMP-HarmonyOS/entry/src/main/resources/rawfile/library"
$env:IGMP_TEST_HAP_PIN = (Get-Content -Raw ../IGMP-Soundscapes/out/preview/public.hex).Trim()
cargo test --locked -p igmp-harmony --lib -- --include-ignored
```
