> [!IMPORTANT]
> Remove this line to confirm you've reviewed this PR before submitting.

# Zed i18n

基于 [Zed](https://github.com/zed-industries/zed) 的多语言界面本地化仓库，在保留上游编辑器功能的基础上，加入界面语言设置、欢迎页语言选择、运行时翻译以及自动同步和多平台发布流程。

> 本项目是社区维护的非官方分支，不是 Zed Industries 官方发行版。

## 功能概览

- 支持 English、简体中文、繁體中文、日本語、Français、Русский、Español、Português 和 Latina。
- 首次启动自动检测系统语言并保存选择；已有用户设置和环境变量不会被覆盖。
- 可在欢迎页或设置页选择界面语言：欢迎页保存后自动重启，设置页保存后提示立即重启或稍后重启。
- 未收录的文本自动回退为英文，不影响编辑器功能。
- 每周同步上游 `main`，自动重放本地化改动。
- 跟随官方正式 Release，构建对应的 `vX.Y.Z-i18n` 版本。
- 复用 Zed 官方打包脚本，生成 Linux、macOS 和 Windows 发布资产。

## 下载与安装

请从本仓库的 [Releases](https://github.com/manniuP/zed-i18n/releases) 页面下载对应平台和架构的安装包。

| 平台 | 架构 | 正式 Release 文件 |
|---|---|---|
| Linux | x86_64、aarch64 | `zed-linux-<架构>.tar.gz` |
| macOS | x86_64、aarch64 | `Zed-<架构>.dmg` |
| Windows | x86_64、aarch64 | `Zed-<架构>.exe` |

Release 还包含三平台的 `zed-remote-server` 和 Linux 的 `bwrap` 文件，共 14 个官方命名的发布资产。

注意：

- Actions 页面中的 artifact 下载后会是 ZIP 外包装，它不是正式安装包；请优先使用 Releases 页面中的上述文件。
- Windows 的 `.exe` 是 Inno Setup 安装器，不是 MSI；Linux 官方打包格式为 `.tar.gz`，不是 DEB 或 RPM。
- 默认构建中，macOS 使用 ad-hoc 签名且不公证，Windows 安装器未签名，系统可能显示安全提示。
- 客户端的自动更新仍指向上游官方服务。如不希望被官方版本覆盖，请在设置中关闭自动更新。
- Linux 构建基于 Ubuntu 24.04 公共运行器；较旧发行版需要确认 glibc 和系统依赖是否满足要求。

## 实验性特殊构建

Actions 中的 **`i18n experimental special builds`** 提供独立手动入口。任务在 Debian 原生架构容器中通过 QEMU 调用官方 Linux 打包脚本，成功生成的文件会进入独立的 `special-*` 预发布 Release；不执行安装、启动或真机验证，也不影响正式版的 14 项资产校验。

| 目标 | 文件名 | 当前策略 |
|---|---|---|
| LoongArch64 Linux | `loongarch64-linux.tar.gz` | 实验性构建；仅面向 Debian 系、glibc 生产环境，不考虑其他发行版系列 |
| RISC-V 64 Linux | `riscv64-linux.tar.gz` | 实验性构建；使用 Debian GNU/Linux 环境 |
| Android PAD | `androidPAD.apk` | 暂不生成：缺少 Zed Android 应用、GPUI Android 平台和 APK 工程 |
| iPadOS | `IPAD.ipa` | 暂不生成：现有代码只有 GPUI iOS 示例，不是完整 Zed 应用 |
| 鸿蒙 PAD | `harmonyOS-PAD.hap` | 暂不生成：缺少鸿蒙应用后端和 DevEco HAP 工程 |
| 鸿蒙桌面 | `harmonyOS-Desktop.hap` | 暂不生成：缺少鸿蒙应用后端和 DevEco HAP 工程 |

Linux 特殊包能否产出仍取决于 Zed 的其余原生依赖是否支持目标架构，尤其是 GUI 系统库；编译失败时保留日志，不上传空包或伪造扩展名。两种特殊 Linux 构建使用项目已有的无 WebRTC 降级实现，实时协作通话和回声消除不可用。移动端需要真实平台移植后才能接入构建，不能通过重命名桌面二进制获得。

## 界面语言

| 语言 | 区域代码 | `ui_language` 设置值 | 当前覆盖情况 |
|---|---|---|---|
| English | `en` | `english` | 默认语言 |
| 简体中文 | `zh-CN` | `chinese_simplified` | 2947 条翻译 |
| 繁體中文 | `zh-TW` | `chinese_traditional` | 2947 条翻译 |
| 日本語 | `ja` | `japanese` | 2947 条翻译 |
| Français | `fr` | `french` | 2947 条翻译 |
| Русский | `ru` | `russian` | 2947 条翻译 |
| Español | `es` | `spanish` | 2947 条翻译 |
| Português | `pt` | `portuguese` | 2947 条翻译 |
| Latina | `la` | `latin` | 2947 条翻译 |

七种非英语、非简体中文语言均与简体中文表使用相同的 2947 个英文键，已有词条全部保留。词条数量会随翻译表更新；未翻译文本回退为英文。

### 通过图形界面切换

1. 打开 **Settings → General → General Settings → Interface Language**。
2. 选择所需语言，等待设置保存完成。
3. 在提示中选择 **Restart Now** 立即重启，或选择 **Cancel** 稍后自行重启。

首次启动会按系统区域设置自动匹配受支持的语言，并将结果写入用户 `settings.json`；不支持的系统语言回退为英语。欢迎页也可以直接选择界面语言，保存成功后会自动重启。

语言初始化优先级为：`ZED_I18N_LANG` 环境变量 → 用户已有的 `ui_language` 设置 → 系统语言 → 英语。首次自动写入只补充缺失的 `ui_language`，保留设置文件中的其他选项、注释和格式。

### 通过设置文件切换

在 Zed 的 `settings.json` 中加入：

```json
{
  "ui_language": "chinese_simplified"
}
```

### 通过环境变量切换

```bash
ZED_I18N_LANG=zh-CN zed
```

环境变量优先级高于设置文件和系统自动检测。语言在启动时初始化，修改后需要重启；环境变量仅临时覆盖界面语言，不会改写用户设置文件。

## 自动同步与发布

| 触发方式 | 行为 | 发布标签 |
|---|---|---|
| 每周一 11:00（北京时间） | 合并上游 `main`，重放本地化改动并构建 | `i18n-日期-提交号` |
| 每小时检查官方正式 Release | 发现新版本后，从对应官方标签构建 | `vX.Y.Z-i18n` |
| 手动运行主工作流 | 同步 `main` 或构建指定官方版本 | 由运行模式决定 |
| 手动运行 Release 恢复工作流 | 复用已有运行的 14 项 artifact，只重新发布，不编译 | 由输入决定 |
| 手动运行特殊构建工作流 | 尝试 LoongArch64、RISC-V Debian 包并报告移动端缺口 | `special-*` 预发布 |

官方版本构建使用独立分支和白名单模板补丁，不会把较新的上游 `main` 混入旧版本。14 个发布资产全部生成并通过精确校验后，工作流才会正式发布；缺件时会明确失败并保留可用于排查的 artifact。

手动运行时：

- `i18n auto sync and build`：`upstream_tag` 留空表示同步上游 `main`；填写 `v1.30.2` 这类版本号表示构建指定正式版。
- `i18n recover existing release`：输入已有运行的 ID、Release 标签和该运行实际构建的完整源码 SHA，仅下载并校验已有 artifact 后恢复发布，不执行编译。
- `i18n upstream release watch`：查询官方最新正式版，并按需派发完整构建。

完整调度、SMTP 邮件配置、分支结构和故障处理见 [I18N_AUTOMATION.md](./I18N_AUTOMATION.md)。

## 本地验证

```bash
# 检查同步脚本及本地化注入点，不拉取、合并或提交
python3 i18n_sync.py --check --report /tmp/i18n-report.md

# 单线程运行翻译运行时测试
cargo test -p zed_i18n -- --test-threads=1
```

主要维护文件：

| 路径 | 用途 |
|---|---|
| `crates/zed_i18n/` | 翻译运行时与各语言 JSON 翻译表 |
| `crates/settings_content/src/ui_language.rs` | 界面语言枚举及区域代码映射 |
| `crates/onboarding/src/basics_page.rs` | 欢迎页语言选择 |
| `i18n-patches/` | 易受上游覆盖影响的接入点备份 |
| `i18n_sync.py` | 上游同步、模板应用、幂等重放和检查 |
| `.github/workflows/i18n-auto-build.yml` | 多平台构建与 Release 发布 |
| `.github/workflows/i18n-release-recover.yml` | 复用已有 artifact 恢复 Release，不重新编译 |
| `.github/workflows/i18n-release-watch.yml` | 官方正式 Release 监听 |
| `.github/workflows/i18n-special-build.yml` | 手动实验性特殊架构构建与独立预发布 |

上游构建说明：

- [Linux](./docs/src/development/linux.md)
- [macOS](./docs/src/development/macos.md)
- [Windows](./docs/src/development/windows.md)

## 贡献与问题反馈

本地化问题请优先在本仓库提交 Issue，并附上界面截图、原文、当前语言和 Zed 版本。新增或修正翻译时，请编辑 `crates/zed_i18n/locales/` 中对应的 JSON 文件，不要翻译 action ID、设置键、JSON 字段或协议标识符。

Zed 上游功能的问题和贡献请参考 [上游贡献指南](./CONTRIBUTING.md)。

## 上游与许可

本项目持续跟踪 [zed-industries/zed](https://github.com/zed-industries/zed)。Zed 由 Zed Industries, Inc. 开发；原始商标、项目名称及相关权利归各自所有者。

源代码主要采用 [GPL-3.0-or-later](./LICENSE-GPL)，标明为 Apache-2.0 的组件采用 [Apache-2.0](./LICENSE-APACHE)。第三方依赖的许可信息保留在相应源码和发布包中。
