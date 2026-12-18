# 开发指南

[统一架构与分工](docs/统一架构规划.md) · [已实现的接口](docs/声景接口第一版.md) · [本机验证](results/共享播放器验证.md)

## 改动放在哪儿

| 修改内容 | 仓库与入口 |
| --- | --- |
| 界面和通用操作 | IGMP 的 [Slint](crates/client/src/view.rs) 与 [界面绑定](crates/client/src/binding.rs) |
| 播放、混音、下载、版本和存档 | IGMP 的 [播放器](crates/player/src/lib.rs) 与 [协议](crates/protocol/src/lib.rs) |
| 设备、窗口、后台服务和日志 | [设备输出](crates/client/src/device.rs)、[桌面入口](crates/app/src/desktop.rs)、[Android](platforms/mobile/src/lib.rs)、[诊断](crates/journal/src/lib.rs) |
| Minecraft Java 版 | IGMP-Soundscapes 的 `packs/minecraft-java/`，包含世界、环境、调度、曲池、版本、声明和风景 |
| 云顶之弈 S10 | IGMP-Soundscapes 的 `packs/tft-set10/`，包含对局、声部选择、同步点、试听分轨和舞台 |

在工作目录先运行 `git status --short --branch` 和 `git worktree list`。两个会话分别用自己的工作树和 `--data` 目录。日常只改负责的包，独立提交。共享工具、依赖、平台或协议变更单列，并说明缺少的通用能力、对旧包的影响和两个声景的验证结果。

保留 `crates/core`、`igmp-legacy` 及 `platforms/android` 作为旧行为对照。新增游戏规则落在声景库。播放器界面、回调、媒体栏、设备适配均不能根据游戏名、曲名或游戏版本编码选择行为。

## 本机检查

需要 Rust stable、Python 3.11+ 和 Git。仅检查播放器时无需声景库。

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
