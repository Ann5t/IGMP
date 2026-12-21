# IGMP 开发与实测手册

[返回项目主页](README.md) · [发行范围](docs/发布检查.md)

这里保留了原型迭代时的版本记录。文中的 out 文件均为本地生成物，仓库没有预编译安装包。不同阶段的耗时和资源量仅对应当时的构建与设备。

## 0.1.24-preview.1 本机构建

本节命令使用当前源码的版本号。已发布的安装包及其适用范围见[下载预览版](README.md#下载预览版)。

当前入口是 [Slint 客户端](crates/client/src/view.rs)、[桌面窗口](crates/app/src/desktop.rs) 与 [Android 宿主](platforms/mobile/src/lib.rs)。编译无需任何游戏媒体。本机打包把校验公钥写进程序，只收录已验证的声景文件，安装后无需检出源码。本机预览默认使用独立声景库，未启用目录在线更新。Minecraft 和 S10 的 r13 均使用[声景接口第一版](docs/声景接口第一版.md)，通过可选的 `now-playing-detail-1` 在主屏显示玩家活动和当前回合。S10 从 r10 起要求 `wave-loops-1`，从 r11 起可按需启用 `low-pass-1`。r13 还要求 `webp-art-1` 和 `preview-fallback-1`，S10 的本地合成需要 `score-1`。构建声景前先用当前播放器源码更新 SDK。

### Windows 与 Linux

首次试听请按[从源码运行](README.md#在源码工作区运行)准备两个仓库。下方命令用于离线测试，不下载游戏音频。需要 Rust stable、Python 3.11+，Windows 需要 MSVC。Linux 同时需要构建工具、pkg-config、ALSA 开发库、可用的 PulseAudio 兼容服务和系统字体。在 IGMP 根目录执行。

```sh
rustup target add wasm32-unknown-unknown
python -B ../IGMP-Soundscapes/tools/assemble.py --player . --profile preview --current-only
cargo run --locked --release -p igmp -- --library ../IGMP-Soundscapes/out/preview --data lab/first --offline
```

- `--current-only` 只为独立安装包列入当前修订，保留本机修订记录和撤回列表。要为多个播放器版本维护兼容目录，请另用工作区并省略该参数。
- `--library` 指向包含 `public.hex` 和 `library/catalog.json` 的可信开发目录。配套工具会运行本地构建脚本，先审查再执行。
- `--data` 隔离设置、缓存与日志。`--offline` 禁止外部资源请求。可重复传入 `--objects DIR` 只读查找已有的对象目录。`--muted` 在最后一步静音，仍实际打开音频设备，适合无声检查。
- `python -B tools/preview.py` 生成 `out/IGMP-preview.exe` 或 `out/IGMP-preview`，可以加 `--objects DIR`。程序记住本机配套目录和验证公钥。直接打开即可，不要移动配套目录。双击运行允许在用户确认相应声景的说明后联网。目录或公钥改变需重新构建。这个程序包含本机路径，不能用作发行包。
- Windows 正常启动默认支持托盘。指定 `--data` 或 `--muted` 关闭托盘，退出时只影响测试进程。Linux 暂无托盘。按需打开「设置」更改声景选项、音量或启动时播放。调试时在新目录验证首次说明，不要直接重写用户的设置。
- `IGMP_LIBRARY_KEY` 和 `IGMP_LIBRARY_URL` 是将来网络构建的编译期选项。网络版不能从同一个远端自取公钥作为可信依据。仅编译源码且未配公钥时，运行须传 `--library`。

### 本机打包

先按上一节生成 `../IGMP-Soundscapes/out/preview`。下列命令都在 IGMP 根目录运行。使用 Python 3.11 或更新版本，准备好目标所需的 Cargo 依赖。先执行 `python -B tools/license_review.py --fetch-notices`，按[发布检查](docs/发布检查.md)审阅 `out/dependency-review.csv` 和 `out/license-review.zip`。该步骤需要联网。已有匹配两仓锁文件的审阅结果时可复用。每个平台只需执行对应一组命令。便携目录必须尚不存在。

**Windows x64** 需要 MSVC 和 Inno Setup 6。安装程序使用当前用户的程序目录。退出托盘后可再次运行安装程序升级。在 Windows 设置的「应用」中卸载。

```powershell
python -B tools/runtime_notices.py windows --soundscapes ../IGMP-Soundscapes --output out/windows-notices.zip
python -B tools/preview.py --portable out/IGMP-0.1.24-Windows-x64 --notices out/windows-notices.zip --packages
pwsh -File tools/windows-install.ps1 -CheckOnly
```

最后一条命令输出安装程序摘要，不会安装。去掉 `-CheckOnly` 可打开安装向导。`-Uninstall` 仅用于清理旧脚本管理的原型。

**Linux x86-64** 还需要 binutils 和 dpkg。请用计划支持的最老系统或相应的构建环境编译，打包工具会根据可执行文件实际引用的 glibc 符号填写依赖。新系统直接编译的结果可能有更高要求。本机兼容性测试使用 Ubuntu 22.04 的 glibc、ALSA 和 Fontconfig 链接库。

```sh
python3 -B tools/runtime_notices.py linux --soundscapes ../IGMP-Soundscapes --output out/linux-notices.zip
sh tools/desktop-package.sh --portable out/IGMP-0.1.24-Linux-x86_64 --notices out/linux-notices.zip
dpkg-deb -f out/IGMP-0.1.24-Linux-amd64.deb Depends
```

**Android** 配好下文的 SDK、NDK 和 JDK 后运行。产物 `out/igmp-listening-preview.apk` 使用本地调试签名，包名 `dev.igmp.listening`。包含 arm64-v8a 和 x86_64。升级保留数据需要相同签名。

```powershell
python -B tools/runtime_notices.py android --soundscapes ../IGMP-Soundscapes --output out/android-notices.zip
pwsh -File tools/android-preview.ps1 -Bundled -Notices out/android-notices.zip
```

**HarmonyOS** 面向 ARM64 手机和平板的[本机试听工程](platforms/harmony/README.md)使用同一份预览目录。原生版包名为 `dev.igmp.harmony`，可与 Android 预览版区分。脚本生成未签名 HAP，请用 DevEco Studio 绑定测试设备。升级时沿用原签名和声景库公钥。0.1.22.1 增加了屏幕边缘避让、设置页拖动与后台绘图缓冲释放。锁屏长听和耗电仍待验证。

### 公开预览版

请用同一份声景源码生成和核验依赖通知。打包时还会逐项对照两个仓库的锁定版本。声景仓库默认在播放器旁的 `../IGMP-Soundscapes`，如位置不同，Python 和 Linux 打包命令加 `--soundscapes DIR`，Android 加 `-Soundscapes DIR`。默认声景目录为 `DIR/out/preview`，`--catalog` 或 `-Catalog` 只更换声景目录。单独检查 Windows 通知可运行 `python -B tools/runtime_notices.py windows --check out/windows-notices.zip --soundscapes ../IGMP-Soundscapes`。

源码包包括同一版本的两个仓库和 `cargo/` 中未修改的依赖源码归档。解压后进入 `IGMP/`，从上面的声景库构建指令开始。Cargo 默认按锁文件取依赖，构建工具及平台 SDK 仍需单独安装。自编译时会生成自己的声景校验密钥。

Android 发布构建使用 `dev.igmp.player`，关闭调试，为 `arm64-v8a` 和 `x86_64` 分别生成可独立安装的 APK，二者都使用版本代码 24。先按上节生成通知，再执行下列命令。两份 APK 使用同一把发行密钥签名。示例假定已设置 `IGMP_KEYSTORE` 并将 Android Build Tools 35.0.0 加入 PATH。签名口令由工具提示输入。私钥和口令不要放进仓库或安装包。

```powershell
pwsh -File tools/android-preview.ps1 -Bundled -Release -Notices out/android-notices.zip
foreach ($abi in 'arm64-v8a', 'x86_64') {
    $base = "out/IGMP-0.1.24-Android-$abi"
    apksigner sign --ks "$env:IGMP_KEYSTORE" --out "$base.apk" "$base-unsigned.apk"
    apksigner verify --verbose --print-certs "$base.apk"
    zipalign -P 16 -c 4 "$base.apk"
}
```

打包前，在工作区外准备好本次完整签名目录，设置 `IGMP_TEST_RELEASE_CATALOG` 为包含 `public.hex` 和 `library/` 的目录，执行 `cargo test --locked --release -p igmp-client --lib four_layouts_use_the_same_touch_targets`。此检查还会核对新修订在中英文首屏的下载和试听提示。非发行的本地声景可改用 `IGMP_TEST_CATALOG`，检查构图和交互，不要求命中已审查的说明。

检查最终包中的开发机路径时，也要解开 `library/blobs` 逐项扫描。安卓脚本映射宿主路径，但在此之前声景算法已单独编译。构建声景前通过 `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS` 为开发机用户目录和源码路径传入 Rust 的 `--remap-path-prefix`。重编译后重新签署目录，三端使用同一份目录。不要直接改已签名的内容。

Android Skia 的上游、声明和许可证见 [NATIVE-NOTICES.txt](platforms/mobile/NATIVE-NOTICES.txt)。预览版使用 Rust 1.100.1、Slint 1.19.1 及 rust-skia 0.157.0 的 Android 预编译库。

在两份干净的 Git 工作树中核对版本，以实际 Cargo 缓存目录替换占位路径。下面的工具只打包 Git 提交内的两个源码树和与锁文件摘要一致的依赖归档，不会读取游戏音频或签名密钥。

```sh
python -B tools/release_sources.py --soundscapes ../IGMP-Soundscapes --cache /path/to/cargo/registry/cache/index.crates.io-1949cf8c6b5b557f --output out/IGMP-0.1.24-Source.zip
```

**可选的联网复测**。默认使用「本机声景库」。有可信的 HTTPS 测试目录时，桌面打包参数可增加 `--updates-url HTTPS_BASE`，Android 增加 `-UpdatesUrl HTTPS_BASE`。地址末尾不带斜杠。服务器提供 `catalog.json` 与 `blobs/<sha256>`，目录签名要匹配构建时固定的公钥。更新前保留仍有效的旧修订。公开仓库的源码页不能充当这个地址。签名密钥留在签名端。游戏音频按各包声明的来源另行准备。

### 在 WSL 中复测 Linux

[微软的跨文件系统指南](https://learn.microsoft.com/zh-cn/windows/wsl/filesystems#file-storage-and-performance-across-file-systems)建议把 Linux 侧频繁读写的文件放在 WSL 文件系统中。Windows 版可以继续使用原工作区。在 Linux 的主目录另备两个经过审查的源码副本，按上一节在 Linux 内生成本地声景目录。每次只导入需要的素材，保留原有文件。

- 用 `findmnt -no FSTYPE -T <目录>` 分别检查源码、Cargo 产物、声景目录、对象缓存、测试档案与日志。WSL2 下通常会看到 `ext4`，Windows 挂载盘可能显示 `9p`。仅设置 `CARGO_TARGET_DIR` 仍可能跨盘读取音频。声景打包、验证、旧版导入和本机预览脚本通过 [Cargo 元数据](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html) 查找构建输出，支持 `build.target-dir` 与 `CARGO_TARGET_DIR`。本机工具按默认目标查找可执行文件，使用这些脚本时不要设置 `build.target` 或 `CARGO_BUILD_TARGET`。
- 下面的例子从播放器根目录启动无界面的静音输出检查。声景目录和 `lab` 目录均位于 Linux 文件系统。`IGMP_LAB_OBJECTS` 指向已有且有权使用的对象目录。若没有这些对象，可不设置该变量，记录中须注明使用的是合成试听。程序只在隔离目录中模拟接受说明。

```sh
export IGMP_LAB_ORIGIN=https://resources.download.minecraft.net
export IGMP_LAB_SECONDS=7
mkdir -p lab
profile=$(mktemp -d "$PWD/lab/linux.XXXXXXXX")
cargo run --offline --locked --release -p igmp-client --no-default-features --example smoke -- \
  ../IGMP-Soundscapes/out/preview "$profile" tft-set10 minecraft-java tft-set10
```

比较挂载盘时，保持同一可执行文件、音源、设备和声景顺序，每轮新建独立测试档案。分开报告首次启动、切换耗时和缺帧。WSL 同时涉及虚拟化和音频转发，单次缺帧无法定位具体原因。[对照记录](results/共享播放器验证.md)列出当时的运行方式。

### Android

Windows 开发机使用 JDK 21、Android SDK 35、Build Tools 35.0.0 与 NDK，设置 `JAVA_HOME`、`ANDROID_HOME` 和 `ANDROID_NDK_HOME`，确保 `adb` 在可执行路径。先按上节整理声景库。以下命令中 `$serial` 为专用测试设备序列号。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
pwsh -File tools/android-preview.ps1
adb -s $serial install -r out/igmp-preview.apk
python -B tools/pair_android.py --serial $serial
adb -s $serial shell am start -W -n dev.igmp.preview/.Main
```

安装调试包和放入本地声景库分开执行。APK 只固定公钥。配对脚本只传目录索引及当前索引引用的文件，最后替换索引。不要复制整个 `out`。包名 `dev.igmp.preview` 独立于旧版。

模拟器可用 `pwsh -File tools/android-preview.ps1 -Lab -X86Only` 和 `out/igmp-lab.apk`，配对时相应加 `--lab`。实验包强制离线和静音，使用 `no_backup/lab`。两种调试包包名相同，安装前确认设备。真机长时间锁屏、音频路由、电话打断与电量仍需复核。

### 可选的旧版数据对照

第一次使用可以跳过本节。普通启动只使用新目录，旧版继续使用原目录。要在副本中验证升级，停止旧程序并备份数据，从声景库运行 `python -B tools/import_legacy.py --source <旧版数据副本> --output <全新目录> --player <IGMP根目录>`。新程序用 `--data` 指向生成目录。只转换本地数据，不自动接受新声明。旧版可通过 `cargo run --locked --release -p igmp --features legacy --bin igmp-legacy -- --offline` 对照。不要让两个进程同时写同一数据目录。

### 复测

- 对照协议和两款游戏，在配套仓库执行 `python -B tools/verify.py --player ../IGMP --seconds 28800`。实际使用的播放器目录可以显式替换。检查会用一秒钟的 44.1 kHz 合成分轨单独验证左右声道，再按指定时长验证默认播放。实际渲染帧与静音时间相加必须达到目标。每次验证使用 `out/tests/` 下独立的临时目录和测试密钥，不会重写手动测试目录或试听目录。
- 在已登录的 Windows 桌面运行 `cargo test --locked -p igmp --bin igmp --features windows-media-tests owned_session_receives_remote_controls -- --test-threads=1`。应有一个测试通过。它只控制自己的系统媒体会话，不发送全局按键。无交互桌面的测试环境使用默认功能。
- 验证完整静默间歇时运行 `cargo test --locked --release -p igmp-player --test transport twenty_minute_rest_reopens_the_device_on_its_own -- --ignored --nocapture`。该测试按墙钟等候 20 分钟，使用模拟设备回调。
- 已留存前后两份用同一公钥签署的本地目录时，可用 `cargo run --locked --release -p igmp-player --example revisions -- <旧目录> <新目录> https://resources.download.minecraft.net <只读对象目录>`。测试在临时目录模拟镜像丢失、恢复、明确选择更新与离线回退。命令只在本机运行，外部请求计数应为零。
- `cargo test --locked -p igmp-player --lib store::network_tests` 使用本机回环 HTTPS 测试服务。需要额外隔离存储的用例默认跳过，详见[公共接口验收](results/公共接口验收.md)。开发人员无需填满电脑磁盘。
- `python -B tools/inspect_logs.py --live --sounds` 查看当前桌面日志。若传入 `--data DIR`，检查 `DIR/diagnostics`。Android 调试包的取回方法和时间字段见[开发版诊断](docs/开发版诊断.md)。
- [共享播放器原型](results/共享播放器验证.md)和[本轮验收结果](results/公共接口验收.md)分别记录原型、真实设备输出、带窗口的程序和加速渲染。

## 0.1.16 及更早原型记录

下文的窗口、安装脚本、专用参数和游戏目录针对旧版。如需重现，请使用基线 `59993ea`。

### C2 开发版

主屏从左到右为曲目音量、播放或暂停、设置。播放中静置约 3 秒后隐藏按钮，轻触画面或移动鼠标可唤出。曲间留白时隐藏曲名。设置中选择 Minecraft 可更改版本、漫游场景、环境音和间隔。云顶之弈 S10 可在设置中点「切换并播放」，默认用原创试听分轨模拟对局，支持独立准备的本地分轨。浏览选项不会切换。Minecraft 的清晨、白天、黄昏、夜晚、阴雨与雷暴共用播放世界的时钟。两款游戏各有横、竖屏构图。见 [风景与切换验证](results/风景与切换验证.md)。

## 0.1.16 使用提示

- Windows 播放或暂停时关闭窗口默认保留托盘。左击图标或再次启动可恢复，右键可切歌和退出。在「关于」中可以改为直接退出，也可以设置打开时自动播放。未开始播放时关闭即退出。
- 早期 Windows 原型使用 out/igmp.exe，Android 使用 out/igmp-debug.apk。现行安装办法见[本机打包](#本机打包)。
- Linux x86_64 实验包解压后运行 ./igmp，需要图形桌面、系统字体、Fontconfig、ALSA 和音频设备。macOS 仅保留本地构建脚本，未签发或实机验证。
- 「设置」可修改间隔和版本。资源失败时点击底部提示重试。只有开启实验性联网功能的构建才会检查游戏正式版更新。
- 详见[阶段验证记录](results/阶段验收16.md)。

## 首次打开

0.1.16 首次打开先阅读并确认资源使用说明。确认后，联网模式自动从官方资源服务器补齐所选版本缺失的音乐和音效。26.4 从零开始约需 159 MiB，移动网络也会下载。进度按文件数计算。可以先点播放，尚无匹配音乐时会先用个人音乐或合成试听，资源到位后可点下一首。重启复用已完成文件。Windows 启动参数 `--offline` 可关闭下载。安装包和源码均不含原版录音。详见[第六阶段实测](results/原版调音.md)。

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
