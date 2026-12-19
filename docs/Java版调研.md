# Java 版调研 · 2026-12-16

## 为什么标注 Java 版

「Java 版」说明声景参考了哪一套资源清单和调度规则。Windows、Linux 和 Android 使用同一个包。IGMP 不需要安装 Java 运行环境或启动游戏。

两个版本有大量共同曲目。[Java 1.21.6](https://www.minecraft.net/en-us/article/minecraft-java-edition-1-21-6) 和[基岩版 1.21.90](https://www.minecraft.net/en-us/article/minecraft-1-21-90-bedrock-changelog) 在同一次更新里都增加了 Amos Roddy 的五首背景音乐。即使曲名一致，也要分别核实哪些场景会选到它、切换条件和等待时间。

2026-12-19 对照了 [Java 26.4 的声音事件](https://resources.download.minecraft.net/47/47dd42d1c6987234530b4efc0d44d3c3eaebd7c7) 和 Mojang 基岩版样例的[场景映射](https://github.com/Mojang/bedrock-samples/blob/8f675ac1018d3c170a8cc1027421275c7867ad2b/resource_pack/sounds/music_definitions.json)与[声音事件](https://github.com/Mojang/bedrock-samples/blob/8f675ac1018d3c170a8cc1027421275c7867ad2b/resource_pack/sounds/sound_definitions.json)。

| 场景 | Java 版 | 基岩版样例 |
| --- | --- | --- |
| 水下 | `music.under_water` 列出 Axolotl、Dragon Fish、Shuniji | `music.game.water` 列出同样三首 |
| 创造模式 | `music.creative` 含六首创造曲，还引用普通游戏音乐事件 `music.game` | `music.game.creative` 只列出六个创造曲文件 |

这次核对仅覆盖上述配置。不能由单个事件推断实际游玩时所有可能的音乐，也没有验证两版音频文件的编码和混音一致。当前只实现 Java 版声景。

## Java 版逐版比较

从 [Mojang 版本清单](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) 读取 1.7.2 至 26.4 的 85 个正式版，逐版读取版本 JSON 的 assetIndex.url，共 34 个索引地址。比较 minecraft/sounds/music/ 下 .ogg 相对路径和 SHA-1 的完整映射。1.7.2 至 1.7.9 的旧布局未匹配，不代表没有音乐。以下为其余 77 版的文件分组，按索引 size 求和向下取整到十进制 MB，不含独立唱片目录及普通音效。

| Java 正式版 | 文件数 | MB |
|---|---:|---:|
|1.7.10–1.12.2|29|83|
|1.13–1.15.2|32|114|
|1.16–1.17.1|35|162|
|1.18–1.18.2|43|274|
|1.19–1.19.4|47|342|
|1.20–1.20.2|51|393|
|1.20.3–1.20.6|51|393|
|1.21–1.21.1|60|545|
|1.21.2–1.21.5|60|224|
|1.21.6–26.1.2|65|238|
|26.2–26.4|70|258|

文件变化可能只涉及编码或路径。相同文件也可能有不同播放条件。抽查 sounds.json 的 music.* 事件，1.21、1.21.4、1.21.5 三者一致，1.21.6、1.21.8、1.21.9、1.21.10、1.21.11、26.1 六者一致。仍需逐版比对场景、事件权重、间隔、切换和初次播放逻辑，不能据此宣称调度等价。

[1.21.4](https://www.minecraft.net/en-us/article/minecraft-java-edition-1-21-4) 增加无配乐的苍白之园。[1.21.11](https://www.minecraft.net/en-us/article/minecraft-java-edition-1-21-11) 文档列出背景音乐事件、最短和最长间隔、替换权限、水下及创造模式覆盖，还单独规定环境音触发机会。自然演化和玩家行为均不应擅自改变原版曲目规则。

[Prism Launcher 资源地址](https://github.com/PrismLauncher/PrismLauncher/blob/develop/buildconfig/BuildConfig.h) 指向官方 CDN。按索引对象哈希前两位和完整哈希定位文件。实测读取 [1.21.11 索引](https://piston-meta.mojang.com/v1/packages/50cc23ce97ae87fa49352df475d97cc1a18dd7a9/29.json) 和 sounds.json，对 a_familiar_room.ogg 发 HEAD 返回 200。未下载游戏或音频正文。声音事件表不包含所有运行时规则。

[官方 EULA](https://www.minecraft.net/en-us/eula) 和 [使用指南](https://www.minecraft.net/en-us/usage-guidelines) 涵盖声音和音乐。未找到允许独立播放器面向公众自动获取原版素材的明确授权。启动器技术先例无法解决这个问题。公开发行前需确认许可范围，代码开源与素材许可分开处理。

## 第二轮比对

读取 77 个版本的官方 sounds.json，提取所有 music.* 事件，保留顺序、权重、音量及文件名。另对照 [mcmeta](https://github.com/misode/mcmeta) 各版本 summary 分支的 data/worldgen/biome/data.json，提取 effects 和 attributes 下含 music 的字段。1.16.2 起有可用群系比对结果。详见 [逐版摘要](版本比对.txt)，列依次为版本、音乐事件、带音乐字段的群系。后两列是条目数及排序键后 JSON 的 SHA-256 前八位，横线为缺少比对数据。目录结构变化也会改变摘要。

| 可共用同一套已查数据的候选范围 | 注意事项 |
|---|---|
|1.7.10–1.8.9、1.9–1.12.2、1.13–1.15.2、1.16–1.16.1|仅比对音频及事件，逗号分隔独立组。早期硬编码选择规则待查|
|1.16.2–1.17.1、1.18–1.18.2|组内音乐事件和群系音乐配置一致|
|1.19–1.19.2、1.19.3–1.19.4|后组调整五个事件中部分曲目的音量，如 Aerie 从默认改为 0.4|
|1.20–1.20.2、1.20.3–1.20.6|事件引用的资源路径有变化，不能仅按数量判断|
|1.21–1.21.1、1.21.2–1.21.3|播放配置可以共用，音频文件不同|
|1.21.4–1.21.5、1.21.6–1.21.10|前组引入苍白之园，后组更新曲库|
|1.21.11–26.1.2|河流等群系显式定义普通、创造和水下音乐，见 [河流配置](https://raw.githubusercontent.com/misode/mcmeta/1.21.11-data/data/minecraft/worldgen/biome/river.json)。旧版本可能通过代码实现等效行为|
|26.2、26.3、26.4|各自保留群系映射。依次新增 sulfur_caves、dappled_forest、ice_caves，后两者复用森林和硫磺洞穴的事件|

[历史 MusicManager 实现](https://github.com/mahtomedi/minecraft/blob/main/src/main/java/net/minecraft/client/sounds/MusicManager.java) 初始倒计时 100 tick，曲终抽取最小至最大间隔并受当前上限约束。若目标事件变化且允许替换，会停止旧曲并抽取 0 至最小间隔一半的等待。[场景常量](https://github.com/mahtomedi/minecraft/blob/main/src/main/java/net/minecraft/sounds/Musics.java) 中普通游戏为 12000–24000 tick，菜单为 20–600 tick。该历史样本不是逐版运行验证。下一步需核实各组客户端的首曲等待、切换、静音、淡出、重复选曲和水下优先级。不能由数据相同推断全部听感相同。

## 第三轮 · 播放器采用的版本范围建议

本节更新第二轮的候选范围。以主世界背景音乐为重点，区分音乐事件、间隔算法、环境选择和具体音频。用 [官方清单](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) 中的客户端包核对 29 个版本，覆盖从 1.20 至 26.4 的全部 25 个正式版，另抽查四个旧版。按 ZIP 目录取出调度类并校验 CRC，静态分析 MusicManager 及可用的 MusicFrequency。名称参考 [映射表](https://mappings.dev/1.21.6/net/minecraft/client/sounds/MusicManager.html) 和 Fabric Intermediary。未运行游戏，未把客户端文件放入项目。

[调度核对](调度核对.txt) 列出类文件 SHA-256、tick 指令条数和指令结构摘要。摘要取指令名及 bipush、sipush 参数，以空格拼接后计算 SHA-256，忽略混淆名称。它只能协助定位结构变化，无法证明被调用方法、分支目标及音频输出一致。以下建议同时结合事件、资源和群系比对，适用于播放器的版本选项。

| 展示范围 | 实现边界 |
|---|---|
|1.20–1.20.6|七个版本共用调度。把资源路径换成实际文件哈希，按事件比较曲目、权重、音量、音高，1.20 与 1.20.6 的 31 个事件全部一致。忽略列表顺序，不保证同一种子下逐首相同。|
|1.21–1.21.3|调度同上，曲库已变。1.21.2 前后播放规则一致，音频二进制不同。保留来源版本，若要求原始编码一致，拆成 1.21–1.21.1 和 1.21.2–1.21.3。|
|1.21.4–1.21.5|加入目标音量渐变和无音乐环境处理，曲终抽取间隔。|
|1.21.6–1.21.10|引入三档频率、播放提示、重复收紧等待上限。|
|1.21.11–26.1.2|间隔仍反复收紧。切换判断及环境属性读取方式变化，保留独立规则。|
|26.2、26.3、26.4|三个独立场景范围，共用曲终抽取和按最大值限幅的计时逻辑。26.2 增加界面判断；26.4 的起播处理也有变化。|

### 为什么同一个 10–20 分钟范围听起来不同

以场景不变、每秒 20 tick、普通曲目 12000–24000 tick、无暂停或切歌为例。1.20 至 1.21.5 在曲终抽取等待，平时只用场景最大值限制计时器，平均约 15 分钟。1.21.6 至 26.1.2 起播后把计时器重置到很大的值，播放期间也每 tick 取当前值和新抽样的较小者。三分钟内约 3600 次独立均匀整数抽样，最小值比下限多出的期望秒数约为 sum((1-i/12001)^3600, i=1..12000)/20 = 0.143。故典型空白接近 10 分钟。26.2 起恢复使用场景最大值限幅。以上为推算，非实机计时，不涵盖场景切换、特殊界面及声音加载延迟。

从 [1.21.6 的频率枚举](https://mappings.dev/1.21.6/net/minecraft/client/sounds/MusicManager$MusicFrequency.html) 对应字节码可见，默认和较频繁分别把区间两端限制到最多 20 和 10 分钟，连续档对有效音乐返回 100 tick（约 5 秒）。无音乐场景优先。原版、较频繁、连续的产品命名仍可沿用，真正零间隔需视为另一个产品取舍。

旧版本仅抽样核对，1.20 以前沿用第二轮候选，不能据此确认全部历史版本等价。完整群系选择优先级、界面切换、特殊音乐、随机数序列和真实听感仍需单独验收。

## 第二阶段实现

用 25 份版本映射核对 music.game、music.menu、music.overworld.forest、music.overworld.lush_caves。按上表拆分 1.21.2 得到九组。普通游戏、森林和繁茂洞穴使用 12000–24000 tick，菜单使用历史样本 20–600 tick。中间两组以有效播放时长估计 tick 数，曲终通过离散最小值分布一次抽样，未模拟卡顿。所有版本都提供较频繁和连续两种便捷覆盖，较早版本的覆盖属于产品选项。第一首立即启动。未做跨场景抢占、淡入淡出、自动群系、完整维度和环境音。曲池比对不证明客户端行为逐 tick 相同。
