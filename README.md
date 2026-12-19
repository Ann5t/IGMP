# IGMP · Immersive Game Music Player

[官网试听](https://ann5t.github.io/igmp-site/) · [English walkthrough](https://ann5t.github.io/igmp-site/en.html) · [开发指南](CONTRIBUTING.md) · [检查结果](https://github.com/Ann5t/IGMP/actions/workflows/checks.yml) · [GPL-3.0-only](LICENSE)

按下播放，去做自己的事。

IGMP 的灵感来自一次切出游戏后的偶然体验。人已经回去工作了，远处还听得见雨声，过了很久，音乐又慢慢响起来。IGMP 用一个轻量的模拟器安排这些声音，无需启动游戏。

| Minecraft Java 版 · 湖畔 | 云顶之弈 S10 · 强音争霸 |
| --- | --- |
| ![夕阳下的湖畔，左下角显示曲名，底部是三个操作按钮](docs/screens/lake.png) | ![夜色中的舞台，唱片下方显示当前声部](docs/screens/stage.png) |
| 时间、天气、群系与附近的生物共同影响听到的声音。曲终保留自然的空白。 | 自动对局推动阵容变化。旋律、和声、鼓共用一个时钟，在节拍上过渡。 |

**本地开发预览 0.1.20-dev** · Rust 2024 + Slint。一个播放器，一个按需加载的声景库。声景决定什么时候响起音乐、环境音如何变化。播放、缓存、音量、后台运行和界面由 IGMP 统一处理。上图来自原型。当前约定见[声景接口第一版](docs/声景接口第一版.md)，测试范围见[公共接口验收](results/公共接口验收.md)。

## 第一次听

游戏规则和背景由 [IGMP-Soundscapes 声景库](https://github.com/Ann5t/IGMP-Soundscapes) 独立维护。两个仓库都提供源码。当前可自行构建带本机声景库的试听版，公开下载和在线更新尚未开放。打开试听版，选择声景，按需确认使用说明。只听 S10 不会请求 Minecraft 音频。

Minecraft 的「Java 版」指[参考的曲目与播放规则](docs/Java版调研.md)。手机也能使用这套声景。确认后，播放器优先读取已有音频，联网时从 `resources.download.minecraft.net` 按需获取缺少的文件，先准备选中的曲子。若先听到合成试听，试听结束后，匹配的原曲就绪就能接上。其余文件在后台下载。短暂断网会自动重试。若重试已经结束，联网后按播放或下一首就能再试一次，也可以在设置中点「补齐资源」。

- **湖畔**　世界、天气、版本和附近的声源共同影响播放。默认保留曲间留白，音乐暂歇时仍可能听到环境音。切回时继续上次世界并重新选曲。
- **舞台**　开场从序曲开始，旋律、和声和鼓组随对局变化。切回时开新局。默认使用原创合成试听，支持自备有权使用的分轨。
- **日常使用**　暂停保留当前进度。静置时保留曲名，轻触显示控制。新版本只提示，确认后才切换，可以恢复上一个可用版本。

[内部试听说明](docs/内部试听.md)介绍首次播放、定时关闭与常亮模式。按下方步骤生成配套声景库后，可用 `python -B tools/preview.py --catalog ../IGMP-Soundscapes/out/preview --portable out/listening` 生成可移动的桌面目录。输出目录须为新目录。Windows 安装程序、Linux 的 deb 和 Android APK 的生成步骤见[本机打包指南](DEVELOPMENT.md#本机打包)。

## 在源码工作区运行

从一个空目录开始，将两个仓库放在同一父目录。需要 Git、Rust stable 和 Python 3.11+。Windows 还需要 MSVC 构建工具。首次编译需要取得依赖。下面的试听命令禁止外部资源请求。

以下命令使用本机默认编译目标，试听数据单独保存在播放器的 `lab/first/`。若设置过 `CARGO_BUILD_TARGET` 或 Cargo 的 `build.target`，请在未指定这些选项的环境中运行，避免误用其他构建产物。

```sh
git clone https://github.com/Ann5t/IGMP.git
git clone https://github.com/Ann5t/IGMP-Soundscapes.git
cd IGMP
rustup target add wasm32-unknown-unknown
python -B ../IGMP-Soundscapes/tools/assemble.py --player . --profile preview
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first --offline
```

`--library` 用于明确选择自己审查过的本地目录。联网模式下 Minecraft 按说明从官方对象服务器请求所需音频。离线缺资源时可以听合成试听。仓库不含第三方游戏录音、原始录像、用户存档或发行密钥。

## 平台进度

| 平台 | 当前状态 |
| --- | --- |
| Windows | 已验证桌面启动、真实音频设备静音输出和切换，支持托盘、系统媒体控制与本机诊断。 |
| Android | 使用独立的调试包。模拟器验证过锁屏、媒体控制、常亮与退出，真机耗电和厂商后台行为待测。 |
| Linux | 已在 WSL 下验证构建、窗口和独立 PulseAudio 输出和 MPRIS 媒体控制。WSLg 转发曾停顿，原生桌面和物理声卡待验证。 |
| 鸿蒙、iOS、macOS | 鸿蒙预留接口，苹果平台暂缓。 |

[统一架构](docs/统一架构规划.md) · [构建与操作手册](DEVELOPMENT.md) · [调度研究](docs/Java版调研.md) · [S10 模型与边界](docs/S10使用与验证.md) · [开发版诊断](docs/开发版诊断.md) · [提交改动](CONTRIBUTING.md)

## 许可与关联声明

项目自有代码按 [GNU GPL 第 3 版，仅此版本](LICENSE) 授权。第三方依赖、游戏资源和商标各按其适用条款使用。模拟规则是独立实现的近似模型。有关联网实验、素材来源及二进制发行前仍需确认的事项，请阅读[发布检查](docs/发布检查.md)和[资源获取与授权](docs/资源获取与授权.md)。

IGMP 是非官方项目，与 Mojang 和 Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
