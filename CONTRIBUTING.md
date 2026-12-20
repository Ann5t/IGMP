# 开发指南

[统一架构与分工](docs/统一架构规划.md) · [已实现的接口](docs/声景接口第一版.md) · [本机验证](results/公共接口验收.md)

## 第一次参与

遇到无声、卡顿或安装失败，可以先在 [Issues](https://github.com/Ann5t/IGMP/issues) 查找相同现象。请附上 IGMP 版本、平台、声景、音频来源和最少复现步骤。蓝牙断连后无声时，写明切换前后的输出设备。公开报告中请隐去用户名和本地路径，不要附完整日志、音频或密钥。

准备修改代码时，从 `main` 创建分支。可以只改一处说明，也可以先修一个能复现的小问题。向 `main` 提交拉取请求，说明原来的表现、改动后听到或看到什么、在哪些设备上试过。模拟器结果请单独注明。

## 改动放在哪儿

| 修改内容 | 仓库与入口 |
| --- | --- |
| 界面和通用操作 | IGMP 的 [Slint](crates/client/src/view.rs) 与 [界面绑定](crates/client/src/binding.rs) |
| 播放、混音、下载、版本和存档 | IGMP 的 [播放器](crates/player/src/lib.rs) 与 [协议](crates/protocol/src/lib.rs) |
| 设备、窗口、后台服务和日志 | [设备输出](crates/client/src/device.rs)、[桌面入口](crates/app/src/desktop.rs)、[Android](platforms/mobile/src/lib.rs)、[诊断](crates/journal/src/lib.rs) |
| Minecraft Java 版 | IGMP-Soundscapes 的 `packs/minecraft-java/`，包含世界、环境、调度、曲池、版本、声明和风景 |
| 云顶之弈 S10 | IGMP-Soundscapes 的 `packs/tft-set10/`，包含对局、声部选择、同步点、试听分轨和舞台 |

界面、回调、媒体栏和设备适配只读取通用状态，不能根据游戏名、曲名或游戏版本选择行为。`crates/core`、`igmp-legacy` 和 `platforms/android` 保留作旧行为对照。新客户端的风景由声景包提供，`crates/app/art/` 里的横竖屏背景仍供旧入口使用。

## 两条声景开发线

改游戏规则时，请到 [Minecraft Java 版](https://github.com/Ann5t/IGMP-Soundscapes/tree/main/packs/minecraft-java) 或[强音争霸](https://github.com/Ann5t/IGMP-Soundscapes/tree/main/packs/tft-set10) 的目录提交。并行调试请分开工作树、构建输出与试听数据。按[声景验证步骤](https://github.com/Ann5t/IGMP-Soundscapes/blob/main/CONTRIBUTING.md#验证与交付)用同一份播放器分别测试。

API 1 的消息和时钟语义由[协议样例](crates/protocol/tests/api_v1.rs)和[旧修订测试](crates/player/tests/updates.rs)约束。新增能力先证明早期的包与播放器仍能选择兼容修订，再更新最先需要该能力的声景。改动共享工具、依赖、平台或协议时请单独提交，说明对旧声景的影响和两款声景的验证结果。

## 本机检查

只修改文档时，运行第一条命令并检查 GitHub 渲染和链接。修改播放器代码时，请准备 Rust stable、Python 3.11+ 和 Git，运行下列检查。仅检查播放器无需声景库。

```sh
python -X utf8 -B tools/source_check.py
python -X utf8 -B -m unittest discover -s tools -p "test_*.py"
cargo fmt --all -- --check
cargo test --workspace --all-features --locked
cargo clippy --workspace --locked --all-features --all-targets -- -D warnings
cargo build --locked --release -p igmp
```

按[开发与实测手册](DEVELOPMENT.md)准备配套目录。切换测试同时检查首次说明、取消、后台切换、暂停恢复、更新和回退。旧回调不能复播，失败不能覆盖原存档。比较性能时写明设备、编译方式、采样时长、音源与是否有界面。加速渲染和真实后台播放分别记录。

## 发布边界

用自己的可复现小样本。第三方录音、观测录像、游戏对象、私钥、凭据、用户存档和诊断文件留在仓库之外。`--offline` 阻止应用的外部资源请求，首次构建的依赖获取另行处理。请保留各包的独立说明、关于页、Slint 声明和依赖许可信息。详见[发布检查](docs/发布检查.md)。
