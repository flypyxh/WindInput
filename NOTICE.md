# 版权与第三方资源声明

> **非官方分支声明**：本项目是 [清风输入法 (WindInput)](https://github.com/huanfeng/WindInput) 的独立分支，
> 由小鹤音形方案作者维护，与原项目及其作者无关。程序源代码依照 GPL-3.0-or-later 开源；
> **小鹤音形方案设计与词库/码表数据为专有内容，不随 GPL-3.0 授权**，详见下文「本项目专有内容」一节。

## 本项目专有内容（非 GPL 授权）

以下内容由小鹤音形方案作者独立创作并保留全部权利，**不属于**本仓库
GPL-3.0 许可证的授权范围：

- 小鹤音形编码方案的设计
- 小鹤音形词库与码表数据（含随安装包 / 便携版分发的 `data/schemas/flypy.schema.toml`、
  `data/schemas/flypy/` 下的各码表与词库、`data/schemas/flypy/00_xh.wdat` 等）
- 由上述内容衍生的编码表

上述专有内容仅授权本项目用户**随本软件安装、使用**；未经作者书面许可，任何个人或组织
不得复制、摘录、改编、再分发、公开传播，或用于任何商业用途（包括但不限于打包进其它
输入法产品、作为独立词库/码表发布、用于商业服务）。

本仓库的程序源代码仍依 [GPL-3.0-or-later](LICENSE) 授权；本声明不改变程序代码的开源义务，
也不影响本文件下列明的第三方资源各自的许可条款。

## 与上游清风输入法 (WindInput) 的关系

本项目的程序源代码衍生自上游 [清风输入法 (WindInput)](https://github.com/huanfeng/WindInput)，
按 GPL-3.0 要求保留上游的原始版权声明与许可证文本，并提供完整源代码。
依上游 [BRANDING.md](BRANDING.md) 的请求，本分支已更换项目名称、logo 与应用图标，
并注明为非官方分支；上游的「清风输入法」「WindInput」名称与标识不归本项目所有。

本分支发行版的 `data/` 目录以小鹤音形定制数据源为准，仅含小鹤音形方案与词库、
简繁转换词典、主题及配置，不含上游的拼音 / 五笔 / 笔画词库、辅助码表、emoji 表与
语言模型等第三方数据。源码构建脚本中虽仍保留上游 `gen-data` 的下载逻辑，但所获文件
仅存于本机 `.cache/`（已 gitignore），不进入本分支仓库或发行版。

小鹤音形 (FlyPY) 使用了以下第三方资源，在此表示感谢并声明其许可证信息。

## 词库与数据资源

### 已随本分支发行版分发的资源

#### 简繁转换词典 (data/opencc/*.octrie)

- **用途**: 简繁 / 香港字形变体转换，供候选与上屏文本转换使用
- **文件**: `data/opencc/STCharacters.octrie`、`data/opencc/STPhrases.octrie`、
  `data/opencc/STVariants.octrie`、`data/opencc/HKVariants.octrie`
- **来源**: [OpenCC](https://github.com/BYVoid/OpenCC) 的简繁转换词典，经转换生成 octrie
  格式后随仓库与发行版分发
- **许可证**: Apache-2.0；允许修改后再分发，分发时须保留上游版权与许可声明

### 源码中包含的第三方协议文件

#### Wayland 协议描述（wind_linux/protocols/）

- **用途**: Linux 版 Wayland 候选窗（输入法 popup surface）生成客户端绑定所需的协议 XML，
  构建时由 wayland-scanner 生成代码；因发行版的 wayland-protocols 包不一定带
  `input-method-unstable-v2`，随仓库原样收录
- **文件**: `input-method-unstable-v2.xml`、`viewporter.xml`、`xdg-output-unstable-v1.xml`、
  `xdg-shell.xml`、`relative-pointer-unstable-v1.xml`
- **仓库**: https://gitlab.freedesktop.org/wayland/wayland-protocols
- **许可证**: MIT（各文件头部保留原版权声明）
- **另收**: `wlr-layer-shell-unstable-v1.xml`（屏幕锚定的浮层用），出自
  https://gitlab.freedesktop.org/wlroots/wlr-protocols ，HPND 式宽松许可（文件头部保留原版权与许可声明）

## 技术参考

以下项目/文档为上游清风输入法实现本分支所继承程序代码时的参考；其中个别算法按上游
思路以 Rust 移植实现，相关源文件头部已标注，其余未复制其原始代码：

### Windows TSF 官方文档

- **来源**: https://learn.microsoft.com/en-us/windows/win32/tsf/text-services-framework
- **用途**: TSF 框架接口实现参考

### Windows Classic Samples

- **仓库**: https://github.com/microsoft/Windows-classic-samples
- **许可证**: MIT
- **用途**: TSF 输入法示例代码参考

### 鼠须管 (Squirrel)

- **仓库**: https://github.com/rime/squirrel
- **许可证**: GPL-3.0
- **用途**: macOS IMKit 输入法架构参考

### RIME / librime

- **仓库**: https://github.com/rime/librime
- **许可证**: BSD-3-Clause，`Copyright (c) 2014, RIME Developers`
- **用途**: 方案与词库格式（`.dict.yaml` 列序与元数据语义）、候选排序层级、
  词频权重模型的设计参考；整句解码（Viterbi / 格子 / DAG 构建）与补全策略
  （`enable_completion`）的算法依其实现移植为 Rust，相关源文件头部已标注

### librime-octagram

- **仓库**: https://github.com/lotem/librime-octagram
- **许可证**: BSD-3-Clause，`Copyright (c) 2014, RIME Developers`
- **用途**: 语法模型 `.gram` 文件格式（darts-clone double-array trie）的读取与
  `octagram.cc::Query` 查询流程依其实现移植为 Rust
  （`wind-dict/src/gramdb.rs`、`wind-engine/src/pinyin/octagram.rs`）

BSD-3-Clause 许可要点：再分发源码须保留上述版权声明、条件清单与免责声明；
再分发二进制须在随附文档中复现上述声明；未经书面许可不得以版权持有人或贡献者的名义
为衍生产品背书。许可全文见 https://github.com/lotem/librime-octagram/blob/main/LICENSE 。

### 小狼毫 (Weasel)

- **仓库**: https://github.com/rime/weasel
- **许可证**: GPL-3.0
- **用途**: Windows TSF 焦点语义、编辑会话与候选窗定位行为的对照参考

### Fcitx5 / libime

- **仓库**: https://github.com/fcitx/fcitx5 、https://github.com/fcitx/libime
  （实际查阅的是 https://github.com/fcitx5-android/fcitx5-android 内置的 libime 源码）
- **许可证**: LGPL-2.1
- **用途**: 拼音解码（不完整拼音、`overLengthCost` 超长词惩罚、`partialLongWordLimit`）、
  用户词频模型（`HistoryBigram` / `UserLanguageModel`）的设计参考

### fcitx5-macos

- **用途**: macOS 端应用打包、代码签名与输入源注册细节的对照参考

## 许可证兼容性说明

本项目**程序源代码**采用 [GPL-3.0-or-later](LICENSE)；其中扩展程序协议的 Rust 实现
`wind_input/crates/wind-hook` 单独采用 [MPL-2.0](wind_input/crates/wind-hook/LICENSE)。
依赖的第三方 Rust crate 均为与 GPL-3.0 兼容的许可证（MIT、Apache-2.0、BSD、ISC、Zlib、MPL-2.0 等）。

小鹤音形编码方案设计、词库与码表数据为本项目专有内容，**不随 GPL-3.0 授权**，
亦不适用上述 MPL-2.0 例外，详见「本项目专有内容」一节。

随本分支发行版分发的第三方数据为 OpenCC 简繁转换词典（`data/opencc/*.octrie`），
适用 Apache-2.0 条款。上游依据 GPL-3.0、LGPL-3.0 等许可发布的词库与语言模型数据
均不随本分支发行版分发，故其 copyleft 条款不适用于本分支的发行版；若将来启用，
须先按其各自许可证履行相应义务。

发行版须随附本文件与本项目自身的 LICENSE，以履行「向每一位接收者提供许可证副本」
（GPL-3.0 §4、Apache-2.0 §4(a) 等）的义务。

⚠️ **尚未补全**：本分支打包脚本目前未生成 `licenses/` 目录，Apache-2.0（OpenCC 简繁词典）
的许可证**全文**也未随包分发——本文件的逐条声明不等于许可证副本。补齐方式是在打包流程中
将本项目 LICENSE、本文件及上游 Apache-2.0 的 LICENSE 全文一并放入 `licenses/`，打包时不得省略。

## 本项目自身的名称与标识

本项目的名称「小鹤音形」「FlyPY」，以及 logo（`pic/logo.png`、`assets/logo.png`）、
安装器图标（`assets/installer.ico`）、应用图标与语言栏图标为原创图形作品，
不在 GPL 许可证的授权范围内。依据 GPL-3.0 第 7 条 (e) 款，本项目的许可证不授予使用
上述名称与标识的权利。

上游项目名称「清风输入法」「WindInput」及其 logo、应用图标与视觉标识归上游项目及其作者所有；
本项目的任何授权均不涵盖上述名称与标识，详见上游 [BRANDING.md](BRANDING.md)
及本仓库 README 的非官方分支声明。

若将本项目再次分支后公开发布，请再次更换项目名称与 logo，并注明为非官方分支。
