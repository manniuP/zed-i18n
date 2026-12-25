# Zed i18n 自动同步与构建

本仓库通过 `i18n` 分支维护中文界面改动，并借助 GitHub Actions 自动跟随上游更新、编译、发布二进制。

## 分支结构

- `main`：默认分支，保留手动运行入口所需的 workflow；功能改动会同步至此分支
- `i18n`：**工作分支兼模板**，每周合并上游 main。所有 i18n 改动都在这里
- `i18n-release-vX.Y.Z`：从官方对应标签建立的独立 Release 分支，应用模板差异后构建，不混入更新的 main
- `upstream/main`：指向 `zed-industries/zed`，只读跟踪源

相对上游，`i18n` 分支仅保留 i18n crate、翻译表、少量接入点与自动化文件的差异。

仓库保留 `i18n-auto-build.yml`、`i18n-release-recover.yml`、`i18n-release-watch.yml` 和 `i18n-special-build.yml` 四个工作流。上游的测试、部署、社区机器人及官方发布工作流全部移除；同步脚本会在每次合并或模板重放时再次清理，避免上游更新将其恢复。官方 `script/bundle-*` 打包脚本仍保留并用于构建。

## 自动化流程

`.github/workflows/i18n-auto-build.yml` 定义流程：

1. 每周任务检出 `i18n`，用 `i18n_sync.py` 以 `git merge -X theirs` 合并上游 main，再**幂等重放**所有 i18n 注入点并生成检查报告
2. Release 监听任务发现官方 `vX.Y.Z` 后，主流程从该标签建立 `i18n-release-vX.Y.Z`，通过三方补丁应用当前 `i18n` 模板相对其上游基线的差异，再以 `--reapply-only` 检查并提交；不会把较新的 main 混入旧 Release
3. 推送本次源分支后，各平台固定检出其完整 SHA；周任务发布 `i18n-日期-提交号`，Release 任务发布与官方对应的 `vX.Y.Z-i18n`
4. 按官方发布矩阵并行构建 Linux x86_64/aarch64、macOS x86_64/aarch64、Windows x86_64/aarch64
5. 直接调用官方 `script/bundle-linux`、`script/bundle-mac`、`script/bundle-windows.ps1`；WebRTC 等依赖由官方构建链处理
6. 按官方 Nix 目标 `nixpkgs#pkgsStatic.bubblewrap` 构建两种 Linux 架构的静态 bwrap
7. 汇总并精确核验全部 14 个产物，以官方文件名上传到草稿 Release，再正式发布；单个平台失败不阻断其他平台的 artifact，但缺件或出现额外资产时不发布残缺 Release
8. **发送邮件反馈**（成功或失败都发），含同步检查明细、各平台结果、Release 标签与运行日志地址

发布资产包括：`zed-linux-{x86_64,aarch64}.tar.gz`、`Zed-{x86_64,aarch64}.dmg`、`Zed-{x86_64,aarch64}.exe`、三平台各架构的 `zed-remote-server` 压缩包，以及 `bwrap-linux-{x86_64,aarch64}.gz`，共 14 个平台文件。GitHub 会附带给源代码和 Release 校验信息。

为保持官方应用布局与资产命名，构建时临时使用 `stable` channel，不提交该临时改动。客户端的自动更新与远程服务器下载仍指向上游官方分发地址；如不希望客户端被上游版本覆盖，应在设置中关闭自动更新。发布出的 remote-server 可用于手动部署，尚未切换为从本 fork 自动分发。

触发方式：

- 每周同步：每周一 UTC 03:00（北京时间 11:00）跟随上游 main
- Release 监听：`i18n upstream release watch` 每小时第 17 分钟查询一次官方最新正式 Release；fork 无法直接接收其他仓库的 release 事件，因此采用轻量轮询，只有发现新版本或未完成草稿时才触发完整构建
- 手动：GitHub 仓库 Actions 页面 → `i18n auto sync and build` → Run workflow；留空 `upstream_tag` 表示同步 main，填写 `vX.Y.Z` 表示跟随指定正式版

## 复用已有产物恢复 Release

`.github/workflows/i18n-release-recover.yml` 只有手动入口，用于构建矩阵已经成功、只有 Release API 发布失败的情况。它从指定旧运行下载 `release-*` artifact，放平目录并精确校验 14 个官方资产，再通过 `RELEASE_TOKEN` 创建草稿、上传、远端复核并正式发布；没有同步或编译任务，也不会重新运行三平台矩阵。

输入包括旧运行 ID、目标 Release 标签和旧运行实际构建的完整源码 SHA。对于运行 `46811000208`，默认已填入 `v1.30.2-i18n` 和 `e1382ace158506238317f0dfed4bdeac73224765`，直接运行即可。修改默认分支上的工作流后，旧运行的 **Re-run failed jobs** 仍使用原工作流快照；恢复入口会读取新配置，因此不需要为换用 `RELEASE_TOKEN` 而重新编译。

## 实验性特殊构建

`.github/workflows/i18n-special-build.yml` 只有手动入口，不参与每周同步和官方 Release 跟随，避免 QEMU 架构模拟显著延长常规构建。

- `loongarch64-linux.tar.gz`：在 `ghcr.io/loong64/debian:trixie-slim` 的 `linux/loong64` 用户态中运行官方 `script/linux` 和 `script/bundle-linux --skip-sentry`。只面向 Debian 系、glibc 生产环境，不考虑 RPM、Arch、Alpine/musl 或旧世界 ABI 兼容。
- `riscv64-linux.tar.gz`：在 `debian:trixie-slim` 的 `linux/riscv64` 用户态中调用同一套官方脚本。
- 两种构建均使用 QEMU，单个任务最长 360 分钟，失败互不影响；成功的 tar 包独立上传 artifact，并汇总到 `special-*` 预发布 Release。按需求不执行安装、启动或真机验证。
- 特殊包不改变正式 Release 的精确 14 项资产规则。官方包与特殊包使用不同标签，避免不可变 Release 和资产集合校验互相冲突。
- WebRTC 在 LoongArch64/RISC-V 上复用仓库已有的无 WebRTC stub，不下载不适用的预编译库；特殊 Linux 包的实时协作通话和回声消除不可用。其余 GUI 原生库若尚未支持目标架构，任务会保留真实编译错误；不会上传空文件或把其他架构二进制改名冒充目标包。

Android PAD（`androidPAD.apk`）、iPadOS（`IPAD.ipa`）、鸿蒙 PAD/桌面（`harmonyOS-PAD.hap`、`harmonyOS-Desktop.hap`）目前只有预检报告，不生成安装包。仓库缺少完整 Android/鸿蒙应用工程；iOS 仅有 GPUI 示例后端，不是 Zed 编辑器。后续必须先完成相应平台移植，再接入 Gradle、Xcode 或 DevEco 的真实打包链路。

## 首次启用检查项

1. **启用 Actions**：仓库 Settings → Actions → General → Workflow permissions，选择「Read and write permissions」，否则 `GITHUB_TOKEN` 无法推送分支和创建 Release。
2. **确认 workflow 文件在默认分支**：`.github/workflows/i18n-auto-build.yml`、`i18n-release-recover.yml`、`i18n-release-watch.yml` 和 `i18n-special-build.yml` 同时推送到 `main` 和 `i18n`，手动入口及定时任务从默认分支读取。若需与官方一致的不可变 Release/Release attestation，在仓库 Release 设置中启用 **Immutable releases**；主工作流及恢复入口已按“草稿 → 上传并核验 → 发布”的顺序兼容该设置。特殊构建使用独立预发布标签，不修改正式版资产集合。
3. **依赖与签名**：构建使用 GitHub 公共 runner，不依赖官方私有 runner、Sentry 或 blob store。默认情况下 macOS 使用 ad-hoc 签名且不公证，Windows 生成未签名安装包。官方 macOS 脚本绑定 Zed Industries 的签名身份与 provisioning profile，自有 Apple 证书还需调整这些身份配置；Windows 可按官方脚本配置 Azure 签名变量。
4. **配置邮件 SMTP**：在仓库 Settings → Secrets and variables → Actions 添加以下 Secret，否则邮件步骤会跳过发送（不影响构建）：

   | Secret | 说明 | 示例 |
   |---|---|---|
   | `SMTP_HOST` | SMTP 服务器 | `smtp.gmail.com` |
   | `SMTP_PORT` | 端口（TLS） | `587` |
   | `SMTP_USER` | 发件邮箱 | `bot@example.com` |
   | `SMTP_PASSWORD` | 邮箱授权码（非登录密码） | `xxxx xxxx xxxx xxxx` |
   | `MAIL_TO` | 收件邮箱 | `you@example.com` |

## 本地手动同步

在已配置 upstream 的克隆中：

```bash
git checkout i18n
python3 i18n_sync.py --ref main --report /tmp/i18n-report.md
```

脚本会：
- 拉取上游并以 `-X theirs` 合并（冲突时一律取上游）
- 幂等重放所有 i18n 注入点：每个点检查"已存在则跳过，缺失则按锚点插入"
- `gpui_shared_string.rs` 若被上游重写导致翻译丢失，从 `i18n-patches/` 的备份恢复
- 检查 `Cargo.lock` 中 zed_i18n 是否注册
- 生成 Markdown 检查报告（`--report` 指定路径）
- 无错误时自动提交；有错误时以退出码 1 结束并列出问题

这种"接受上游 + 脚本重放"的方式，彻底避免了 `Cargo.toml`、`main.rs` 等高频变动文件的合并冲突。

## gpui_shared_string 的本地补丁

上游自 `v1.33.0` 起把 `gpui`、`gpui_shared_string` 等 crate 移到独立仓库，并改为 git 依赖。本仓库继续在 `crates/gpui_shared_string/` 保留带翻译钩子的副本，并在根 `Cargo.toml` 通过

```toml
[patch."https://github.com/zed-industries/gpui"]
gpui_shared_string = { path = "crates/gpui_shared_string" }
```

让所有 gpui crate 都解析到带补丁的版本。`i18n-patches/gpui_shared_string.rs` 与 `gpui_shared_string.toml` 是同步脚本的恢复副本；上游删除该目录时，`i18n_sync.py` 会重建 crate，并补上 workspace member、`[patch]` 与 `zed_i18n` 依赖。

`Cargo.toml`、`assets/settings/default.json` 和该 crate 不再随 Release 的整文件 diff 重放，而由 `reapply()` 按锚点重建，避免上游结构变化导致 `git apply --3way` 失败。

## 冲突处理

- **Cargo.lock 冲突**：自动解决（上游依赖版本为准 + 重新注册 zed_i18n）
- **代码文件冲突**：需人工介入。通常是上游改动了 `SharedString` 的 `From` 实现、`main.rs` 启动段，或 `Cargo.toml` 的 members/dependencies 段。解决后提交即可。

## 语言设置

编译产物会按以下优先级选择界面语言：`ZED_I18N_LANG` 环境变量、用户已有 `ui_language` 设置、系统语言、英语。首次启动没有用户选择时，会把系统检测结果写入 `settings.json`；使用 JSONC 局部编辑保留其他设置、注释和格式，已有选择不会被系统检测覆盖。切换语言有三种方式：

1. **图形界面**：Settings → General → General Settings → **Interface Language**，下拉选择 English / 简体中文 / 繁體中文 / 日本語 / Français / Русский / Español / Português / Latina。设置页在保存成功后提示立即重启或稍后重启；欢迎页在保存成功后自动重启。
2. 环境变量：`ZED_I18N_LANG=zh-CN`（优先级高于设置文件）
3. 设置文件：`~/.config/zed/settings.json` 中加入 `"ui_language": "chinese_simplified"`（值来自 `UiLanguage` enum 的 snake_case 序列化）

UI 下拉选项由 `UiLanguage` enum（`crates/settings_content/src/ui_language.rs`）驱动，注册在 General 设置页。语言在启动时初始化一次，修改后需重启 Zed；已创建的 `SharedString` 不会自动重译。

翻译表位于 `crates/zed_i18n/locales/`，新增语言需：添加 JSON 文件 → 在 `zed_i18n.rs` 的 `LOCALES`、`LOCALE_JSON` 与 `TABLES` 注册 → 在 `UiLanguage` enum 加变体及其 `locale()` 映射 → 在 `normalize()` 加对应的 snake_case 别名，并在欢迎页语言选择中加入该语言。
