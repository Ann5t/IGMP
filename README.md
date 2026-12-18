# IGMP · Immersive Game Music Player

[官网试听](https://ann5t.github.io/igmp-site/) · [English walkthrough](https://ann5t.github.io/igmp-site/en.html) · [开发指南](CONTRIBUTING.md) · [检查结果](https://github.com/Ann5t/IGMP/actions/workflows/checks.yml) · [GPL-3.0-only](LICENSE)

按下播放，去做自己的事。

IGMP 的灵感来自一次切出游戏后的偶然体验。人已经回去工作了，远处还听得见雨声，过了很久，音乐又慢慢响起来。IGMP 用一个轻量的模拟器安排这些声音，无需启动游戏。

| Minecraft Java 版 · 湖畔 | 云顶之弈 S10 · 强音争霸 |
| --- | --- |
| ![夕阳下的湖畔，左下角显示曲名，底部是三个操作按钮](docs/screens/lake.png) | ![夜色中的舞台，唱片下方显示当前声部](docs/screens/stage.png) |
| 时间、天气、群系与附近的生物共同影响听到的声音。曲终保留自然的空白。 | 自动对局推动阵容变化。旋律、和声、鼓共用一个时钟，在节拍上过渡。 |

**首版源码预览** · Rust 2024 + Slint。两个模式共用一个播放器。首次确认后会按需联网补齐 Minecraft 音频，默认版本约 159 MiB。只用本地音频和原创试听时，可在桌面端加 `--offline`。仓库不含游戏录音、录像、账号凭据或安装包。

## 第一次听

桌面端需要 Rust stable，Windows 还需 MSVC 构建工具。首次编译需要联网获取依赖。

```powershell
git clone https://github.com/Ann5t/IGMP.git
cd IGMP
cargo run --locked --release -p igmp
```

- **听湖畔**　确认首次说明后按播放。默认间隔可能长达 10 至 20 分钟，想更快听下一首可在设置里选连续播放。缺少本地曲目时会听到短合成乐句。
- **听舞台**　打开设置，选择「云顶之弈 S10」，再点「切换并播放」。开场从序曲开始，声部随模拟回合逐渐加入。可以[准备自己的同步分轨](docs/S10使用与验证.md)。
- **换用本地音乐**　桌面端可从设置打开音乐文件夹，放入 OGG Vorbis、MP3、WAV 或 FLAC。Android 通过系统文件选择器导入。Windows 也会只读查找本地游戏资源目录。诊断日志留在设备上。

## 平台进度

| 平台 | 当前状态 |
| --- | --- |
| Windows | 可从源码构建。支持托盘、后台播放、世界状态续播和本机诊断。 |
| Android | 有 ARM64 和 x86_64 调试构建脚本。已做模拟器验证，真机长时间锁屏和耗电仍需验证。 |
| Linux / macOS | 有[本地打包脚本](tools/desktop-package.sh)，平台验证仍不完整。 |
| iOS | 尚未实现客户端。 |

[构建与操作手册](DEVELOPMENT.md) · [调度研究](docs/Java版调研.md) · [S10 模型与边界](docs/S10使用与验证.md) · [开发版诊断](docs/开发版诊断.md) · [提交改动](CONTRIBUTING.md)

## 许可与关联声明

项目自有代码按 [GNU GPL 第 3 版，仅此版本](LICENSE) 授权。第三方依赖、游戏资源和商标各按其适用条款使用。模拟规则是独立实现的近似模型。有关联网实验、素材来源及二进制发行前仍需确认的事项，请阅读[发布检查](docs/发布检查.md)和[资源获取与授权](docs/资源获取与授权.md)。

IGMP 是非官方项目，与 Mojang 和 Microsoft 无关联，未获其批准或背书。

IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
