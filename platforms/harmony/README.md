# HarmonyOS 原生试听

在 ARM64 鸿蒙手机或平板上对比同一段声景的原生播放与安卓兼容环境。最低系统版本为 HarmonyOS 6.0（API 20）。当前原生调试版为 0.1.22.1，需要为测试设备签名，公开预览版没有鸿蒙下载项。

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

1. 核对项目来源，用 DevEco Studio 打开**生成的目录**。通过 USB 或无线调试连接测试机。
2. 打开「文件 → 项目结构 → 项目 → 签名配置」，按[华为自动签名说明](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/ide-signing-auto/)为 `dev.igmp.harmony` 和这台设备签名。登录、授权、注册设备由账号所有者完成。签名文件和工程根目录的 `build-profile.json5` 留在本机。
3. 选中测试机，运行 `entry`。手机上打开「IGMP 原生」，进入「本机声景库」。

如果只生成了未签名包，请检查产品 `default` 的 `signingConfig` 是否指向已生成的签名配置。

### 从旧版升级

- **已安装 `dev.igmp.harmony`** 时，沿用原调试签名和声景库公钥。实测从 0.1.21 升级到 0.1.21.2 后，原有数据仍可用。更换公钥会使用独立的声景库目录。
- **已安装 `dev.igmp.player`** 时，请保留旧应用及其数据。新版使用独立的包名，不会自动迁移旧应用的设置和缓存。首次打开时重新选择声景，已获授权的本地分轨需要重新导入。

## 对比播放

- **强音争霸** 默认播放合成示例。若有已获授权的[本地分轨](../../docs/S10使用与验证.md#本地分轨)，在「设置 → 从设备导入」多选文件，停止后重新打开声景。声景包第 9 版读取成对的 PCM，从第 10 版起也支持立体声 WAV。只升级播放器不会改变旧包的音源。
- **Minecraft** 首次确认使用条件后，播放器从官方服务器下载本机缺少的音频。第 12 版默认世界的音频约 400 MiB。离线模式只读取本机文件，缺少原声时可能只能短暂试听。

用同一副耳机测试前台、回到桌面、锁屏、媒体键暂停与恢复、拔耳机和停止播放。遇到卡顿时记下时间、声景和前后台状态。

0.1.22.1 中，风景延伸到系统栏下方，曲名和按钮避开屏幕开孔与手势区。横屏打开「设置」，从选项行向上滑到「关于」，再滑回顶部，检查拖动时是否误选。退到桌面会释放绘图缓冲，返回后重绘当前页面。这个过程不需要暂停音乐。

在 DevEco 的 HiLog 里按标签 `IGMP` 过滤。打开音频时比较请求帧数和系统返回值，暂停或关闭时查看累计写入帧数和系统欠载次数。即使系统计数为零，应用也可能因队列暂时用尽而补入静音。两种情况可通过[播放日志](../../docs/开发版诊断.md)区分。

从 0.1.21.2 起，播放器向 [OHAudio](https://developer.huawei.com/consumer/cn/doc/harmonyos-references/capi-native-audiostreambuilder-h/) 请求每次读取 2,400 帧，即 48 kHz 下的 50 毫秒。实际回调长度由系统决定。鸿蒙端预留六块混音缓冲，应对连续的大块读取。

## 组成和验证

- 同一个 Rust 播放会话和 Slint 视图负责声景库与播放。原生 OHAudio 回调从有界队列取 48 kHz、16 位立体声样本。渲染和文件选择留在界面侧。应用申请网络与后台长时任务权限，导入用系统文件选择器。
- ArkTS 通过 AVSession 连接媒体控制，播放期间请求音频长时任务。界面隐藏后停止绘制。系统拒绝后台任务时提示，蓝牙、锁屏、来电、耗电和不同厂商系统行为需要实机验证。
- 桌面、Android 和鸿蒙共用[中英文音源说明](../../crates/client/src/preview_media.rs)。更新试听库时，核对实际播放版本的清单摘要、音源和下载量。同一修订的不同构建也可能需要分别核对。HAP 不含游戏原声或用户导入文件。

在 Windows 上用同一份声景库复测。以下命令要求 Node.js 和 DevEco SDK。SDK 不在默认位置时设置 `DEVECO_SDK_HOME`。测试在内存中模拟音频输出、媒体事件与文件选择，无法测得手机上的扬声器声音和耗电。

```powershell
cargo test --locked -p igmp-player --lib harmony_bursts
cargo test --locked -p igmp-player --lib pause_and_interruption_capture
node platforms/harmony/check.cjs
$env:IGMP_TEST_HAP_LIBRARY = "$HOME/Documents/IGMP-HarmonyOS/entry/src/main/resources/rawfile/library"
$env:IGMP_TEST_HAP_PIN = (Get-Content -Raw ../IGMP-Soundscapes/out/preview/public.hex).Trim()
cargo test --locked -p igmp-harmony --lib -- --include-ignored
```

第一项测试模拟了与首版日志一致的一种读取顺序，重现旧队列的两次缺口，并检查新队列和超出容量的情况。在一台手机上前台播放 Minecraft 时，0.1.21.2 的实际回调峰值为 2,400 帧。约六分钟的前台播放中，播放器经历一次自然间歇并自动恢复，应用缺帧和系统欠载计数均为零。短时结果不能说明长时间锁屏、蓝牙切换或其他设备上的表现。
