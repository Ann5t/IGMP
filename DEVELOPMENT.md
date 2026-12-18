# IGMP 开发与实测手册

[返回项目主页](README.md) · [发行范围](docs/发布检查.md)

这里保留了原型迭代时的版本记录。文中的 out 文件均为本地生成物，仓库没有预编译安装包。不同阶段的耗时和资源量仅对应当时的构建与设备。

## C2 开发版

主屏从左到右为曲目音量、播放或暂停、设置。播放中静置约 3 秒后隐藏按钮，轻触画面或移动鼠标可唤出。曲间留白时隐藏曲名。设置中选择 Minecraft 可更改版本、漫游场景、环境音和间隔。云顶之弈 S10 可在设置中点「切换并播放」，默认用原创试听分轨模拟对局，支持独立准备的本地分轨。浏览选项不会切换。Minecraft 的清晨、白天、黄昏、夜晚、阴雨与雷暴共用播放世界的时钟。两款游戏各有横、竖屏构图。见 [风景与切换验证](results/风景与切换验证.md)。

## 0.1.16 使用提示

- Windows 播放或暂停时关闭窗口默认保留托盘。左击图标或再次启动可恢复，右键可切歌和退出。在「关于」中可以改为直接退出，也可以设置打开时自动播放。未开始播放时关闭即退出。
- Windows 可直接运行 out/igmp.exe，也可以在构建后运行 tools/windows-install.ps1 创建当前用户的开始菜单快捷方式。重复执行升级，加 -Uninstall 卸载并保留数据。安装脚本仅做了检查模式验证。
- Android 安装 out/igmp-debug.apk。Linux x86_64 实验包解压后运行 ./igmp，需要图形桌面、系统字体、Fontconfig、ALSA 和音频设备。Linux 及 macOS 本地构建使用 sh tools/desktop-package.sh。macOS 仅提供本地构建脚本，未签发或实机验证。
- 「设置」可修改间隔和版本。资源失败时点击底部提示重试。只有开启实验性联网功能的构建才会检查游戏正式版更新。
- 详见[阶段验证记录](results/阶段验收16.md)。

## 首次打开

首次打开先阅读并确认资源使用说明。默认构建使用本地文件和原创试听，不发起下载。以下记录描述此前的联网实验。开发者显式启用联网实验功能后，联网模式另行确认，随后自动从官方资源服务器补齐所选版本缺失的音乐和音效。26.4 从零开始约需 159 MiB，移动网络也会下载。进度按文件数计算。可以先点播放，尚无匹配音乐时会先用个人音乐或合成试听，资源到位后可点下一首。重启复用已完成文件。Windows 启动参数 `--offline` 可关闭下载。安装包和源码均不含原版录音。详见[第六阶段实测](results/原版调音.md)。

## 运行

- Windows 打开 out/igmp.exe。自动只读查找 %APPDATA%/.minecraft/assets/objects 和 %APPDATA%/PrismLauncher/assets/objects。便携版也会检查程序同级的 .minecraft/assets/objects、PrismLauncher/assets/objects 和 assets/objects。其他安装可以将 IGMP_ASSETS 环境变量指向对应的 assets 目录。也可以点音乐文件夹，将有权使用的 OGG Vorbis、MP3、WAV 或 FLAC 放到 %LOCALAPPDATA%/IGMP/dev/music，点下一首刷新。最小化继续播放，关闭行为可在「关于」中设置。
- Android 安装 out/igmp-debug.apk，开发签名，包名 dev.igmp，目标 arm64-v8a 和 x86_64，最低 API 26。点导入音乐用系统文件选择器多选文件。拷贝到应用私有目录，按内容去重，每个文件上限 256 MiB。可锁屏或回到桌面。黑屏常亮会把当前窗口亮度调至最低并隐藏系统栏，轻触恢复。常亮模式仍会耗电。仅在模拟器上验证。
- 点版本、场景或频率可循环选择。修改不会打断正在播放的曲目或重置已开始的间歇。暂停冻结当前进度，下一首立即切换。对应版本和场景的已知录音优先，其次随机播放无法匹配的个人曲目，最后使用试听。已知但只属于其他曲池的录音不参与个人曲目抽取。请仅使用许可范围内的音频。

## 局部环境

戴耳机可以听到附近水流、篝火、熔岩和动物的相对位置。支持羊、猪、鸡、牛、兔和蝙蝠。每个地点保留自己的声源布局，附近可以完全安静。无需单独配置。26 个已核对的 Java 正式版按音乐与局部环境差异分为 12 段。[第五阶段实现和测试](results/局部环境.md) 说明触发规则与近似。out/igmp-spatial.wav 是独立合成试听，不会随应用自动播放。

## 自然环境音

默认开启。播放时可以单独关闭环境音。音乐间歇仍可能有雨、流水、雷声或偶发的洞穴声，暂停会让两层声音一起停下。天气晴朗、附近没有流动水时，长时间安静属于预期。Android 会记住开关，Windows 每次启动默认开启。

Windows 沿用游戏资源目录，Android 可以通过导入音乐同时选择有权使用的原版 OGG 音效。按文件内容识别，不要求保留原始文件名。只能识别表中收录的版本和原始编码。无法匹配的个人文件仍会作为普通歌曲，请避免把未识别或重编码的短音效放入个人曲库。缺少匹配音效时，用本地合成试听替代，无需联网。没有打包原版音频。详见[第四阶段实测](results/自然环境音.md)。

## 世界怎样运行

首次播放随机选择地表起点。自动漫游会经过平原、森林、繁茂洞穴、草甸、樱花林、沼泽、丛林、沙漠、恶地、雪林和积雪山坡。下一首按所在群系抽取，当前音乐会正常播完。也可点自动漫游切换至固定场景。已保存偏好的旧 Android 安装可能需点场景按钮切回自动漫游。

每 20 分钟一昼夜。播放和音乐间歇都推进，暂停、菜单和退出时冻结。界面显示最近一次播放或环境事件的世界快照，长间歇没有固定刷新频率。下次打开按播放继续上次世界，重新选曲。详见[第三阶段记录](results/自动世界.md)。

## 复现构建

Windows PowerShell 7.4+，Rust stable 及 MSVC 构建环境。测试时 rustc 1.100.1、Slint 1.19.1。保留 Cargo.lock。Python 用于开发者日志核对与曲库表生成。

~~~powershell
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo build --locked --release -p igmp
New-Item -ItemType Directory -Force out | Out-Null
Copy-Item target/release/igmp.exe out/igmp.exe
~~~

Android 构建使用 JDK 21、Android SDK 35、Build Tools 35.0.0 和 NDK 30。设置 JAVA_HOME、ANDROID_HOME、ANDROID_NDK_HOME 指向各自安装目录。Slint 使用 Skia，首次构建需获取依赖。脚本将签名保存在本机开发目录，不能作生产密钥。

~~~powershell
rustup target add aarch64-linux-android x86_64-linux-android
./tools/android.ps1
adb devices
~~~

## 诊断与验收

- Windows 测试只测指定进程的系统音量峰值，不捕获其他程序的音频。运行 ./tools/windows-smoke.ps1，或加 -Pause -Output lab/pause 测试暂停。每次使用新输出目录。
- out/igmp.exe --ui-lab 自动运行 10 秒间隔的最小化窗口实验。--lab 1200000 是无界面的完整等待。--lab 1200000 546000 在进程启动约 546 秒时暂停，持续观察至原截止点后退出。
- Android 在明确指定的实验设备上调用下方命令。安装完成后先启动再回到桌面手动锁屏，不要强停应用。服务使用系统 MediaSession、AudioTrack 与受限时长的唤醒锁。音乐间歇释放音轨与锁。新版同时预排进程内定时器与一次 elapsed-time 闹钟，重复信号由代号过滤。系统深度省电和进程回收仍可能延迟或取消，不承诺准点。
- 连续记录 20 分钟时，采样命令占用终端。最后一首结束后再取日志。测试设备必须由操作者明确指定。

~~~powershell
$serial = 'emulator-5588'  # 改为实际测试设备
adb -s $serial install -r out/igmp-debug.apk
adb -s $serial shell am start -W -n dev.igmp/.Main -a dev.igmp.LAB --el gap 1200000
./tools/sample-android.ps1 -Serial $serial -Output lab/android.csv
./tools/android-logs.ps1 -Serial $serial
python -B tools/inspect_logs.py lab/android-logs --timeline
~~~

Windows 运行 python -B tools/inspect_logs.py --timeline 自动读取本机日志。控制台报告 open session 时先确认程序是否仍在运行。仅对单次完整的播放日志使用 --gap 1200000，可加 --pause 检查主动暂停。工具会报告序号断点、截断和未闭合会话。IDE、日志和测试音源都不是用户运行时依赖。

目标和待验证项见 [验收计划](docs/验收计划.md)。

[第一阶段实测与边界](results/原型实测.md)

## 第七阶段验收

[独立审查与实测](results/第七阶段审查.md) · [诊断事件](docs/开发版诊断.md)

用 IGMP_CATALOG_ROOTS 指定一个或多个 assets/objects 目录，使用系统路径列表分隔符。下面两条命令只读本机录音，缺少任何版本的文件会失败。普通用户无需执行。

~~~powershell
cargo test --locked --release -p igmp-core catalog_effects -- --ignored --nocapture
cargo test --locked --release -p igmp catalog_music -- --ignored --nocapture
~~~

开发者如需预取全部版本，可显式运行 cargo run --locked --release -p igmp-core --example fetch -- <仓库外缓存目录> --all。该操作会联网下载约 530 MiB，普通首次启动仍只准备所选版本。

## 0.1.10 开发版

Windows 和 Android 共用 crates/core/src/session.rs 处理暂停时间、下载等待、曲终和下一曲截止时间。开发验证增加了 10 万次时钟模拟，正常运行时不会执行这项测试。运行 python -B tools/test_soak.py 验证长时分析工具，采样步骤见[诊断文档](docs/开发版诊断.md)。

## 0.1.11 停雨试听

Windows 在项目目录运行 ./tools/preview-rain.ps1。需要 PowerShell 7、已构建的 out/igmp.exe 和本地 26.4 资源。约 19 秒自动退出，使用独立的 IGMP/dev/rain-preview 存档，首次从本机缓存校验并复制八个雨声对象。约第 5 秒开始转晴，第 9.5 秒进入尾音，第 11.7 秒左右雨声归零。实际时间受音频设备打开速度影响。详见[停雨模拟与实测](results/停雨.md)。

## 0.1.12 空间环境声

流水、雷声、洞穴声和附近生物按地点与事件调度。近处落雷会多一声撞击。切换地点时保留正在播放的短音，洞穴进度随光照变化。26.4 比上一版多取四个对象，合计新增约 105 KiB。详见[环境声研究与性能验证](results/环境声.md)。

## 0.1.13 空间移动与光照

自动漫游会短暂保留相邻两处的声源。交界处按距离变化更新流水、火与动物声音，洞穴氛围受附近亮度影响。Windows 可用 --play 启动即播放，普通启动保留播放键。见[移动测试](results/空间移动.md)。

## 0.1.14 播放与设置

版本、场景、间隔和音乐导入收进「设置」。常规播放暂停后切歌仍保持暂停，点继续才会播放。沿用 0.1.13 的声音频率和音量。详见[环境音可听性检查](results/环境音可听性.md)。

## 0.1.15 混音与后台恢复

主屏左侧的「曲目音量」每次点击从 100% 依次降到 75%、50%、25%，再回到 100%。只影响文件音乐，原版资源和个人曲目共用，环境声与合成试听不变。桌面和 Android 均记住选择。Android 短暂失去音频焦点后可自动继续，手动暂停、切歌、拔耳机或永久失去焦点会取消自动继续。详见[混音对照](results/混音对照.md)。

## 许可证

IGMP 的自有代码和构建脚本采用 [GNU General Public License 第 3 版](LICENSE)（`GPL-3.0-only`）。可依照许可证使用、修改、商用和再发行。向他人分发受 GPL 覆盖的修改版时，请保留相关声明，注明修改和日期，并按同一许可证授权。分发可执行文件时，须依第 6 条提供对应源码。程序不提供担保，详情见许可正文。

第三方依赖、商标、游戏音频和外部数据的权利仍归各自权利人。代码许可不授予使用或再分发这些内容的权利。详见[发布检查](docs/发布检查.md)。
