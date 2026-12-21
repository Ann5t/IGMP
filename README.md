<p align="center">
  <img src="docs/screens/igmp.png" width="208" alt="">
</p>

<h1 align="center">IGMP 播放器</h1>

<p align="center">
  <strong>不用开游戏，湖边也会下雨。</strong><br>
  Minecraft Java 版　·　云顶之弈 S10
</p>

<p align="center">
  <a href="#下载预览版"><strong>下载预览版</strong></a>　·　<a href="https://ann5t.github.io/igmp-site/?scene=rain">试听原创小样</a>
</p>

<p align="center">
  <img src="docs/screens/lake.png" width="740" alt="Minecraft 声景的横屏播放界面。湖边日落，曲名 Mice On Venus 下方显示玩家正在回营地。">
</p>

写东西时，听 Minecraft 玩家冒雨回家。换到强音争霸，听一局里的阵容变化怎样带动鼓点。IGMP（Immersive Game Music Player）在本机模拟这些变化，可以一直在后台播放。

**[游戏原声从哪来？](https://ann5t.github.io/igmp-site/#soundtracks)** 安装包不含游戏录音。Minecraft 在你确认后按需获取官方音频。强音争霸默认用原创分轨，听原声需[自行导入](docs/S10使用与验证.md#本地分轨)。网页试听均为原创示例。

## 下载预览版

[0.1.24-preview.1 版本说明与校验值](https://github.com/Ann5t/IGMP/releases/tag/v0.1.24-preview.1) · [English guide](https://ann5t.github.io/igmp-site/en.html#download)

- **Android 8.0+**　多数 64 位手机和平板选 [ARM64 APK · 19.7 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Android-arm64-v8a.apk)。x86_64 设备或模拟器选 [x86_64 APK · 20.2 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Android-x86_64.apk)。
- **Windows 10+**　[x64 安装程序 · 18.9 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Windows-x64-Setup.exe)，尚未签名。安装后在开始菜单打开 **IGMP Listening**。
- **Linux**　[amd64 DEB · 18.3 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Linux-amd64.deb)，适用于有图形桌面和 glibc 2.35+ 的 Debian、Ubuntu 等系统。

免安装可选 [Windows ZIP · 18.6 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Windows-x64.zip) 或 [Linux tar.gz · 21.3 MiB](https://github.com/Ann5t/IGMP/releases/download/v0.1.24-preview.1/IGMP-0.1.24-Linux-x86_64.tar.gz)。GitHub 绿色 Code 按钮下载的是[源码](#在源码工作区运行)。

**从 0.1.21 至 0.1.23 升级**　退出后覆盖安装，便携版解压到新目录。可继续使用原有声景、设置、缓存和导入的分轨。想切换到 r13，在「本机声景库」分别点「更新 → 确认并播放」。[升级与回退](docs/内部试听.md#从旧版升级)

## 第一次听

打开「本机声景库」，选一个声景，点「播放」。静置片刻，控件会收起，曲名和当前动作仍然可见。轻触或移动鼠标可唤回控件。

### Minecraft Java 版 · 湖畔

采木、搭屋、下矿，天黑了再回家。雨天走进屋里，你会听见雨声变轻。离开这个声景再回来，世界从上次继续，音乐重新选择。想关掉玩家动作，在「设置 → 自动世界」选「仅漫游」。

第一次请阅读资源说明，确认有权使用后点「同意并播放」。播放器会先找本地音频，再按需从官方服务器补齐，默认世界约 **400 MiB**。原曲就绪前可能先播放合成示例。

[支持的版本与曲目](docs/Java版调研.md) · [下载中断怎么办](docs/内部试听.md#第一次听)

### 云顶之弈 S10 · 强音争霸

<p align="center">
  <img src="docs/screens/stage.png" width="740" alt="强音争霸第 3-4 回合。舞台上显示迪斯科、心之钢、爵士乐三个声部，选秀即将轮到第二批玩家。">
</p>

八名模拟玩家共用一个卡池。跟着其中一人买牌、换阵容，你会听到旋律、和声和鼓点重新组合。选秀时，等待入场的音乐变轻，轮到你时再回到原来的节拍。一局结束，乐队收尾，下一局从序曲开始。

播放器在本机边播边合成原创分轨，没有游戏录音也能离线听完整一局。只听强音争霸不会下载 Minecraft 音频。暂停会保留本局，点「下一局」或切换声景再回来会重新开局。

[听一轮选秀](docs/S10使用与验证.md#听一轮选秀) · [导入立体声 WAV](docs/S10使用与验证.md#本地分轨)

## 在源码工作区运行

[播放器](CONTRIBUTING.md)用 Rust 和 Slint 实现界面、混音、缓存与后台播放。[声景库](https://github.com/Ann5t/IGMP-Soundscapes)提供规则、风景和原创试听。两个模拟程序编译成 WebAssembly，在本机运行，无需浏览器。预览版随包提供声景，在线声景库尚未开放。

先安装 Git、Rust stable（含 rustup）和 Python 3.11+。Windows 需要 MSVC，Linux 需要[桌面构建依赖](DEVELOPMENT.md#windows-与-linux)。从空目录执行，首次构建需要联网。

```sh
git clone https://github.com/Ann5t/IGMP.git
git clone https://github.com/Ann5t/IGMP-Soundscapes.git
cd IGMP
rustup target add wasm32-unknown-unknown
python -B ../IGMP-Soundscapes/tools/assemble.py --player . --profile preview
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first
```

看到「本机声景库」和两个声景即为启动成功。在最后一行末尾加 `--offline` 可禁止播放器联网。没有缓存时，Minecraft 可能只响一小段，强音争霸可以连续播放原创分轨。

<details>
<summary>构建目标、本地数据与打包</summary>

使用本机默认编译目标。如果设置了 `CARGO_BUILD_TARGET` 或 Cargo 的 `build.target`，请先改用未指定这些选项的环境。只从审查过的源码和本地目录构建。试听设置、日志和缓存保存在 `IGMP/lab/first/`。

在 IGMP 根目录运行 `python -B tools/preview.py --catalog ../IGMP-Soundscapes/out/preview --portable out/listening` 可生成便携目录。输出目录须为新目录。安装程序、DEB 和 APK 的生成步骤见[本机打包](DEVELOPMENT.md#本机打包)。

</details>

<details>
<summary>各平台的验证范围</summary>

- **Windows** 已验证桌面启动、真实设备静音输出和切换。支持托盘和系统媒体控制。
- **Android** 模拟器验证过锁屏、媒体控制、常亮与退出。真机耗电和厂商后台行为待测。
- **Linux** 在 WSL 下验证过窗口、独立 PulseAudio 输出和 MPRIS 媒体控制。WSLg 转发曾停顿，原生桌面和物理声卡待验证。
- **HarmonyOS** 在 DevEco Studio 打开 [ARM64 原生试听工程](platforms/harmony/README.md)，为自己的设备签名。已在一台手机上验证同包名、同签名升级和 Minecraft 前台播放。锁屏长听和耗电仍待验证。公开预览版不含 HAP。
- **iOS 和 macOS** 暂缓。

[公共接口验收](results/公共接口验收.md) · [开发版诊断](docs/开发版诊断.md) · [预览版使用指南](docs/内部试听.md)

</details>

## 参与开发

[反馈播放问题](https://github.com/Ann5t/IGMP/issues)时，请写明系统、版本、声景和触发步骤。公开页面请勿粘贴完整日志、个人路径或音频文件。

- **改播放器**　[开发指南](CONTRIBUTING.md) · [统一架构](docs/统一架构规划.md) · [声景接口](docs/声景接口第一版.md)
- **做一个声景**　从[一首曲子和一段留白](https://github.com/Ann5t/IGMP-Soundscapes/blob/main/CONTRIBUTING.md#新增简单曲库)开始。
- **改试听网页**　查看[试听站源码与本地预览](https://github.com/Ann5t/igmp-site)。

## 许可与关联声明

项目自有代码按 [GPL-3.0-only](LICENSE) 授权。第三方依赖、游戏资源和商标各按其适用条款使用。模拟规则是独立实现的近似模型。详见[资源获取与授权](docs/资源获取与授权.md)与[发布检查](docs/发布检查.md)。

IGMP 是非官方项目，与 Mojang 和 Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
