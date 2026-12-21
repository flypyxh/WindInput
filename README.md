> **非官方分支声明**：本项目是 [清风输入法 (WindInput)](https://github.com/huanfeng/WindInput) 的独立分支，
> 由小鹤音形方案作者维护，与原项目及其作者无关。程序源代码依照 GPL-3.0 开源；
> **小鹤音形方案设计与词库/码表数据为专有内容，不随 GPL-3.0 授权**，详见 [NOTICE.md](NOTICE.md)「本项目专有内容」一节。

<p align="center">
  <img src="pic/logo.png" alt="小鹤音形QF" width="128">
</p>

<h1 align="center">小鹤音形QF (flypyQF)</h1>

<p align="center">
  基于清风输入法引擎、面向小鹤音形方案的中文输入法 · 轻量、快速
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20(x64%20%7C%20ARM64)-brightgreen" alt="Platform">
  <img src="https://img.shields.io/badge/macOS-12%2B-blue" alt="macOS">
  <img src="https://img.shields.io/badge/Linux-Fcitx5-orange" alt="Linux">
  <img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="License">
</p>

<p align="center">
  <a href="https://flypy.cc"><b>官网</b></a> ·
  <a href="https://flypy.cc/download"><b>下载</b></a> ·
  <a href="https://flypy.cc/help"><b>帮助文档</b></a> ·
  <a href="https://github.com/flypyxh/WindInput"><b>源码</b></a> ·
  <a href="https://github.com/flypyxh/WindInput/releases"><b>更新日志</b></a>
</p>

## 特性

- **小鹤音形方案** — 双拼 + 双形构成单字全码的音形类输入方案；支持双检、空码切分等功能
- **方案驱动** — 通过方案文件灵活定义输入行为
- **图形设置** — 配套设置工具，配置可视化调整，修改即时生效
- **主题与外观** — 亮暗主题可随系统切换，支持异形皮肤与动画
- **命令直通车与扩展程序** — 让短语执行动作（开网址、启程序、模拟按键），并可通过扩展程序按需增加外围功能
- **轻量运行** — Rust 实现，资源占用低，启动迅速
- **跨平台** — 同一套核心引擎，支持 Windows 10/11（x64 与 ARM64）、macOS 12+ 与 Linux（Fcitx5）

## 小鹤音形方案

本分支以小鹤音形方案为核心输入方式，在清风输入法引擎上提供：

- **双拼 + 双形**：小鹤双拼为单字前两码，小鹤双形为单字后两码
- **双检联想**：通过 `#` / `&` 双检词条实现候选替换前缀与联想链；支持可选标点 `[。]`、中段编码补全，
  长句可分多次上屏、逐段联想
- **空码切分**：四码空码可自动切分为两个二简组合以降低码长（音形方案独享）
- **词库**：小鹤音形词库与码表数据随安装包分发

> ⚠️ **专有内容**：小鹤音形编码方案的设计、词库与码表数据、以及由它们衍生的编码表，
> 均由小鹤音形方案作者独立创作并保留全部权利，**不属于本仓库 GPL-3.0 授权范围**。
> 仅授权随本软件安装、使用；未经书面许可不得复制、再分发或商用。
> 完整声明见 [NOTICE.md](NOTICE.md)「本项目专有内容」一节。

## 安装

前往 [flypy.cc/download](https://flypy.cc/download) 下载对应平台的安装包：

- **Windows 10/11（x64 / ARM64）** — 安装版或便携版，安装后按 `Win + Space` 切换到小鹤音形QF；
  ARM 设备（骁龙等）请下载文件名带 `-arm64` 的专用包，与 x64 包不通用。
- **macOS 12+** — `.pkg` 通用安装包（Apple Silicon / Intel），安装后在
  「系统设置 → 键盘 → 文本输入 → 编辑」中添加输入法，再从输入法菜单切换；
  macOS 版未做苹果签名与公证，首次运行要在「隐私与安全性」里放行，并授权「辅助功能」。
- **Linux** — `.deb` 安装包（amd64 / arm64），以 Fcitx5 输入法引擎形式工作，X11 与 Wayland 均可；
  系统输入法框架需为 Fcitx5。

Windows 版的程序文件与安装包已做数字签名；SmartScreen 在版本发布初期仍可能拦截，
按提示「更多信息 → 仍要运行」继续即可。macOS 版被 Gatekeeper 拦下时到「系统设置 → 隐私与安全性」放行。

## 文档

完整的使用说明与帮助见 [flypy.cc/help](https://flypy.cc/help)。

## 仓库范围

本仓库包含核心部分：

| 组件 | 技术 | 职责 |
|------|------|------|
| `wind_input` | Rust | 核心服务：输入引擎、词库、候选管理、UI 渲染、IPC（跨平台） |
| `wind_tsf` | C++ | Windows TSF 输入法框架接口，键盘事件捕获 |
| `wind_macos` | Swift | macOS IMKit 输入法客户端 |
| `wind_linux` | C++ | Linux Fcitx5 addon |
| `flake.nix` + `wind_linux/nix/` | Nix | Linux 端 Nix 打包 |

配套项目（安装器、便携版、设置程序等）在上游仓库维护，本分支构建时按需检出；
详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 从源码构建

- **Windows**：Rust stable + Visual Studio 2022（C++ 桌面开发）+ CMake，运行 `.\scripts\dev.ps1`
- **macOS**：Rust stable + Xcode（Swift 5.9+），运行 `scripts/mac/dev.sh`
- **Linux（Fcitx5 前端）**：见 `wind_linux/README.md`
- **Linux（Nix / NixOS）**：`nix build .#windinput`

构建脚本会自动下载第三方词库数据并生成完整的数据目录。详细说明见 [贡献指南](CONTRIBUTING.md)。

## 参与贡献

欢迎贡献代码、报告 Bug 或提出建议！请阅读 [贡献指南](CONTRIBUTING.md)。

> 首次提交 PR 需要签署 [贡献者许可协议 (CLA)](CLA.md)。

## 致谢

本项目基于上游清风输入法，并参考了以下优秀开源项目：

- **[清风输入法 WindInput](https://github.com/huanfeng/WindInput)** — 核心引擎基础
- **[RIME 中州韵输入法引擎](https://rime.im)** — 方案与词库格式、候选排序与整句解码模型的主要参考
- **[OpenCC](https://github.com/BYVoid/OpenCC)** — 简繁转换词典数据来源

数据来源部分适用各自的许可证条款，详见 [NOTICE.md](NOTICE.md)。

## 许可证

本项目**程序源代码**采用 [GNU 通用公共许可证第 3 版或更高版本](LICENSE)（GPL-3.0-or-later）。
基于本项目修改并分发的作品须同样以 GPL-3.0 发布并提供完整源代码。

例外：扩展程序协议的 Rust 实现 `wind_input/crates/wind-hook` 采用 [MPL-2.0](wind_input/crates/wind-hook/LICENSE)。

**注意**：小鹤音形方案设计与词库/码表数据为小鹤音形方案作者的专有内容，不随上述 GPL-3.0
许可证授权；未经许可不得再分发或商用。详见 [NOTICE.md](NOTICE.md) 的「本项目专有内容」一节。

## 关于项目名称

本分支已按约定更名为「小鹤音形QF (flypyQF)」并更换 logo，以区别于上游清风输入法。
若你将本项目再次分支后公开发布，请再次更换项目名称与 logo，并注明为非官方分支。

## Star 趋势

<a href="https://star-history.com/#flypyxh/WindInput&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=flypyxh/WindInput&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=flypyxh/WindInput&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=flypyxh/WindInput&type=Date" />
  </picture>
</a>

## 交流与反馈

- **GitHub Issues**：[问题反馈](../../issues)
- **QQ 群**：182883808

## 相关项目

- [WindInput-Go](https://github.com/huanfeng/WindInput-Go) — 上游清风输入法的前身（Go 实现）