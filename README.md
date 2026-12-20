<p align="center">
  <img src="docs/screens/igmp.png" width="400" alt="耳机里的落日湖畔，两侧是橙紫色的声波">
</p>

<h1 align="center">IGMP</h1>

<p align="center">
  <strong>按下播放，去做自己的事。</strong><br>
  不用开游戏，音乐随世界变化。
</p>

<p align="center">
  <a href="https://ann5t.github.io/igmp-site/#download"><strong>下载预览版</strong></a> · <a href="https://ann5t.github.io/igmp-site/">试听原创示例</a> · <a href="https://ann5t.github.io/igmp-site/#soundtracks">原声指南</a> · <a href="#在源码工作区运行">源码运行</a>
</p>

<p align="center">
  <img src="docs/screens/lake.png" width="740" alt="日落时的湖畔，曲名下显示玩家正返回营地">
</p>

切出游戏去工作，湖边还在下雨。过了很久，音乐又慢慢响了起来。IGMP（Immersive Game Music Player）想留住的就是这种感觉。

**网页试听和强音争霸默认使用原创合成示例。** 安装包不含游戏录音。Minecraft 确认条款后可按需下载游戏音频，强音争霸需[自行导入获准使用的分轨](docs/S10使用与验证.md#本地分轨)才能听到对应原声。

## 下载预览版

**0.1.23-preview.1**　[Android APK](https://github.com/Ann5t/IGMP/releases/download/v0.1.23-preview.1/IGMP-0.1.23-Android.apk) · [Windows 安装程序](https://github.com/Ann5t/IGMP/releases/download/v0.1.23-preview.1/IGMP-0.1.23-Windows-x64-Setup.exe) · [Linux DEB](https://github.com/Ann5t/IGMP/releases/download/v0.1.23-preview.1/IGMP-0.1.23-Linux-amd64.deb)

Android 8.0+ 支持 ARM64 和 x86_64。Windows 10+ 需要 x64，安装程序未签名。Linux 需要 x86_64、glibc 2.35+ 和图形桌面。[便携包、校验值、对应源码与版本说明](https://github.com/Ann5t/IGMP/releases/tag/v0.1.23-preview.1)。

**从 0.1.22 升级**　直接覆盖安装。便携版请解压到新目录。两款声景仍为 r12，保留原有设置、缓存和分轨。若从 0.1.21 沿用旧声景，在「本机声景库」为每项点「更新 → 确认并播放」。

**这版改了什么**　播放前能看到音频来源和下载量。暂停时可以补齐资源、改设置、连续切歌。环境音调到零后，长留白会让音频设备休息。强音争霸手动开新局时，上一局的伴奏会更快淡出。

## 第一次听

启动播放器，在「本机声景库」选一个声景，点「播放」。静置后控件自动隐藏，曲名下仍能看到玩家动作或回合。轻触画面或移动鼠标就能唤回控件。

### Minecraft Java 版 · 湖畔

一首曲子结束后，雨声和远处的生物声可能还在。昼夜、天气和周围的环境慢慢变化。换到其他声景再切回来，世界从上次继续，播放器会重新选曲。

首次使用请阅读资源说明，确认有权使用后点「同意并播放」。播放器优先读取本地音频，联网时从官方服务器按需获取缺少的文件。原曲还没准备好时，可能先听到一段合成示例。

Minecraft r12 默认跟随一名模拟玩家。采木、搭屋、进洞、回家都会改变耳边的声音。想只听环境和音乐，把「设置 → 自动世界」改成「仅漫游」。同曲优先选用已核对的官方高码率编码，默认世界的游戏音频约 400 MiB。

[试听细雨示例](https://ann5t.github.io/igmp-site/?scene=rain) · [版本与曲目](docs/Java版调研.md) · [资源重试](docs/内部试听.md#第一次听)

### 云顶之弈 S10 · 强音争霸

<p align="center">
  <img src="docs/screens/stage.png" width="740" alt="舞台上的乐队组合和第 3-4 回合选秀，第二批即将入场">
</p>

从序曲开始，模拟对局中的阵容会改变旋律、和声与鼓点。暂停保留当前进度。在设置里点「下一局」，或换到其他声景再切回来，就会开一局新的。

默认听到的是原创合成分轨，可以离线播放。要听游戏分轨，请导入自己有权使用的文件。只听 S10 不会请求 Minecraft 音频。

S10 r12 让八名模拟玩家共用一个卡池，各自经营阵容。你跟随其中一人，能看到当前回合、选秀批次和最终名次。乐队收尾后，下一局从序曲开始。可以导入立体声 WAV，之前导入的 PCM 分轨也能继续用。

[试听舞台示例](https://ann5t.github.io/igmp-site/?scene=remix) · [分轨导入与播放](docs/S10使用与验证.md)

## 在源码工作区运行

播放器处理界面、混音、缓存和后台播放。[声景库](https://github.com/Ann5t/IGMP-Soundscapes) 提供规则、风景和原创试听。简单声景可以只写曲目表。这两个声景把模拟算法编译成 WebAssembly（WASM），让三端在本机运行同一套规则，无需浏览器。两个仓库放在同一父目录。公开预览版使用随包声景库，尚未开放在线更新。

准备 Git、Rust stable 和 Python 3.11+。Windows 需要 MSVC，Linux 需要[桌面构建依赖](DEVELOPMENT.md#windows-与-linux)。从空目录执行下面的命令。首次构建需要联网。播放器只在选择 Minecraft 并确认资源说明后，才按需获取游戏音频。

**只想离线试用？** 在最后一行末尾加 `--offline`。没有缓存时，Minecraft 可能只响一小段，S10 可持续播放合成分轨。

```sh
git clone https://github.com/Ann5t/IGMP.git
git clone https://github.com/Ann5t/IGMP-Soundscapes.git
cd IGMP
rustup target add wasm32-unknown-unknown
python -B ../IGMP-Soundscapes/tools/assemble.py --player . --profile preview
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first
```

看到「本机声景库」和两个声景即为启动成功。

<details>
<summary>构建目标、数据目录与本机打包</summary>

使用本机默认编译目标。如果设置了 `CARGO_BUILD_TARGET` 或 Cargo 的 `build.target`，请先改用未指定这些选项的环境。只从审查过的源码和本地目录构建。试听设置、日志和缓存单独保存在 `IGMP/lab/first/`。

在 IGMP 根目录运行 `python -B tools/preview.py --catalog ../IGMP-Soundscapes/out/preview --portable out/listening` 可生成便携目录。输出目录须为新目录。Windows 安装程序、Linux deb 和 Android APK 的生成步骤见[本机打包](DEVELOPMENT.md#本机打包)。

</details>

<details>
<summary>平台进度与本地验证</summary>

- **Windows** 已验证桌面启动、真实设备静音输出和切换。支持托盘、系统媒体控制和本机诊断。
- **Android** 模拟器验证过锁屏、媒体控制、常亮与退出。真机耗电和厂商后台行为待测。
- **Linux** 在 WSL 下验证过窗口、独立 PulseAudio 输出和 MPRIS 媒体控制。WSLg 转发曾停顿，原生桌面和物理声卡待验证。
- **HarmonyOS** 在 DevEco Studio 打开 [ARM64 原生试听工程](platforms/harmony/README.md)，为自己的设备签名。已在一台手机上验证同包名、同签名升级和 Minecraft 前台播放。锁屏长听和耗电仍待验证。公开预览版不含 HAP。
- **其他平台** iOS 和 macOS 暂缓。

[公共接口验收](results/公共接口验收.md) · [开发版诊断](docs/开发版诊断.md) · [预览版使用指南](docs/内部试听.md)

</details>

## 参与开发

[播放器开发指南](CONTRIBUTING.md) · [统一架构](docs/统一架构规划.md) · [声景接口](docs/声景接口第一版.md) · [官网源码](https://github.com/Ann5t/igmp-site) · [English guide](https://ann5t.github.io/igmp-site/en.html)

## 许可与关联声明

项目自有代码按 [GNU GPL 第 3 版，仅此版本](LICENSE) 授权。第三方依赖、游戏资源和商标各按其适用条款使用。模拟规则是独立实现的近似模型。有关联网行为、素材来源和各平台的验证范围，请阅读[发布检查](docs/发布检查.md)和[资源获取与授权](docs/资源获取与授权.md)。

IGMP 是非官方项目，与 Mojang 和 Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
