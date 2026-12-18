# 开发指南

IGMP 在一个 Cargo 工作区里维护两种声景。分支只用来隔离开发，两个模式随同一个播放器构建。

## 开工前先确认目录

在工作目录运行 `git status --short --branch` 和 `git worktree list`。在两个窗口里同时改代码时，每个窗口使用自己的工作树。切换当前目录的分支会同时改变所有使用该目录的窗口。

| 分支 | 负责的内容 | 主要入口 |
| --- | --- | --- |
| `main` | 两个模式可共同运行的基线 | [播放器](crates/app/src/main.rs)、[共享核心](crates/core/src/lib.rs)、[Android](platforms/android/src/lib.rs) |
| `codex/minecraft` | Java 版音乐调度、世界、环境、资源识别 | [music.rs](crates/core/src/music.rs)、[world.rs](crates/core/src/world.rs)、[ambient.rs](crates/core/src/ambient.rs)、[local.rs](crates/core/src/local.rs)、[assets.rs](crates/core/src/assets.rs)、[曲库工具](tools/catalog.py) |
| `codex/tft-s10` | 自动对局、声部选择、节拍混音、本地分轨 | [sim.rs](crates/core/src/remix/sim.rs)、[rules.rs](crates/core/src/remix/rules.rs)、[混音](crates/core/src/remix/mod.rs)、[合成场景](tools/s10_data.py)、[分轨工具](tools/s10_pack.py) |

首次在新机器上并行开发，可以在刚克隆的仓库运行以下命令。已有工作树时直接进入相应目录即可。

```sh
git fetch origin
git worktree add --track -b codex/minecraft ../IGMP-minecraft origin/codex/minecraft
git worktree add --track -b codex/tft-s10 ../IGMP-tft-s10 origin/codex/tft-s10
```

## 两个模式如何协作

- 尽量在各自模块内改动。Minecraft 还包括 `ambient/`、`pools.tsv`、`levels.tsv`、曲名与资源工具。S10 还包括 `remix/android.rs`、`remix_*.rs` 示例和 `tools/s10_*`。
- [会话](crates/core/src/session.rs)、[日志](crates/core/src/journal.rs)、桌面入口、Slint 界面、Android 服务、工作区依赖、许可与 CI 为共享部分。需要改共享接口时，在提交说明里写明两个模式如何兼容，单独提交共享改动，避免两条分支同时大改同一文件。
- 提交前同步 `main`。合并前检查双向切换、暂停恢复和退出，不让上一种声景的声音残留。比较性能时写明设备、构建方式、采样时长、音源与是否前台。加速渲染和真实后台播放分别记录。
- 多工作树仍会共用同一用户的安装目录、偏好和日志。做状态恢复测试时隔离本地测试目录，别让两个测试进程同时改一份用户状态。

## 每次提交前

使用 Rust stable、Python 3.11+ 和 Git。平台环境与实测方式见[开发与实测手册](DEVELOPMENT.md)。

```sh
python -X utf8 -B tools/source_check.py
python -X utf8 -B -m unittest discover -s tools -p "test_*.py"
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo check --workspace --locked --all-targets --all-features
cargo build --locked --release -p igmp
```

S10 场景只从生成器产生，修改配方后运行 `python -B tools/s10_data.py`，连同两份输出提交。用 `--check` 只读核对。外部录音、逐局观测、游戏对象、密钥、签名、日志和诊断包留在仓库之外。用可独立生成的最小示例重现问题。

## 发布边界

默认构建离线运行。实验性资源下载不随默认构建启用。请保留首次说明、关于页、Slint 声明与第三方许可信息。[发布检查](docs/发布检查.md)单独记录源码、安装包和外部资源的状态。
