![GitRill，Rust 驱动的 Git 客户端。macOS 上实测 10 万条提交，首屏内存约 50 MiB，建索引后约 76 MiB，索引搜索耗时中位数为 44.5 ms。](docs/images/readme/zh-header.jpg)

<p align="center">
  <a href="https://github.com/Airnan946/gitrill/releases"><strong>下载安装包</strong></a> ·
  <a href="#功能截图与快速上手">功能截图</a> ·
  <a href="#性能对比">性能对比</a> ·
  <a href="docs/features.md">功能指南</a> ·
  <a href="docs/README.en.md">English</a>
</p>

**GitRill 是一款用 Rust 构建的跨平台桌面 Git 客户端。** 在 macOS 上打开一个有 **10 万条提交** 的测试仓库，首屏加载后主进程约占 **50 MiB** 内存。首次搜索遍历全部历史并建立索引后，[内存占用](#内存占用)约为 **76 MiB**。在单独的[搜索测试](#可复现的本地样本)中，复用索引的查询耗时中位数为 **44.5 ms**。

在 macOS、Windows 和 Linux 上，你可以沿提交图追踪分支、对比版本、逐行暂存修改。GitRill 调用本机 Git 操作仓库，支持简体中文、繁体中文和英文，可跟随系统切换浅色或深色外观。

## 下载与安装

先安装 **Git 2.25.1 或更高版本**，再到 [GitHub Releases](https://github.com/Airnan946/gitrill/releases) 选择系统和处理器架构。Apple 芯片和其他 ARM64 设备选 `arm64`，Intel Mac 及使用 Intel 或 AMD 64 位处理器的电脑选 `x64`。下载后可用同名的 `.sha256` 文件核对摘要。

| 系统 | 安装包 | 安装方式 |
| --- | --- | --- |
| macOS 13+ | DMG、应用 ZIP | 打开 DMG 或解压 ZIP，把 GitRill.app 拖到「应用程序」后启动。 |
| Windows 10+ | EXE 安装程序、便携 ZIP | 运行安装程序，或将便携版解压到可写目录。便携版把偏好保存在程序旁的 `data` 目录。 |
| Linux | DEB、RPM、AppImage、tar.gz | 用系统包管理器安装 DEB 或 RPM。AppImage 需赋予执行权限。tar.gz 解压后运行 `./install.sh` 安装到当前用户目录。 |

<details>
<summary>首次打开时的签名提示与 Linux 兼容性</summary>

- macOS 版使用 ad hoc 签名，未经过 Apple 公证。若系统无法验证开发者，请先确认来源和文件摘要，再按 [Apple 的说明](https://support.apple.com/zh-cn/guide/mac-help/mh40616/mac)在「系统设置 → 隐私与安全性」中允许此次打开。若提示文件损坏或包含恶意软件，请停止安装。
- Windows 安装程序和便携版未使用 Authenticode 签名。请核对下载来源和文件摘要。
- Linux 源码兼容目标为 glibc 2.28 及以上。预编译包的要求取决于构建环境，旧发行版可尝试[从源码运行](#从源码运行)。

</details>

## 功能截图与快速上手

在欢迎页或命令面板选择 **「打开示例仓库」**。GitRill 会创建临时的 **CloudNotes** 仓库和本地远端，无需托管平台账号。以下截图来自这个示例，点击可查看大图。正常退出时，GitRill 会清理示例数据。

| ① 追踪分支 | ② 对比版本 |
| :--- | :--- |
| [![提交图中选中了 feature/search 分支的高亮搜索结果提交，下方显示文件差异](docs/images/readme/zh-history.png)](docs/images/readme/zh-history.png) | [![双栏对比 SearchView.tsx，突出显示标题和正文新增的高亮逻辑](docs/images/readme/zh-compare.png)](docs/images/readme/zh-compare.png) |
| 悬停在绿色分支线上，沿着 `feature/search` 找到它合入 `main` 的位置。选中 **Highlight matches in search results** 查看代码变化。 | 先选 `fix/sidebar` 指向的提交，按住 `⌘` 或 `Ctrl` 单击 `main` 的最新提交，打开 `SearchView.tsx` 并切到双栏。 |
| **③ 按行暂存** | **④ 核对推送目标** |
| [![本地更改中勾选了 Editor.tsx 的两行，editor.css 已暂存](docs/images/readme/zh-stage.png)](docs/images/readme/zh-stage.png) | [![推送预览列出当前分支 main、目标 origin/main 和待推送的四次提交](docs/images/readme/zh-push.png)](docs/images/readme/zh-push.png) |
| 在「本地更改」打开 `Editor.tsx`，将鼠标移到变更行，在行号左侧勾选需要的变更，用浮动工具栏或右键菜单点击「暂存所选行」。提交前再检查已暂存的 `editor.css`。 | 点击「推送」，核对本地分支、远端目标和地址。示例中 `main` 比 `origin/main` 多 4 个提交。只想预览时，点「取消」即可。 |

### 使用自己的仓库

将仓库目录拖入窗口，或在欢迎页打开、克隆、新建仓库。GitRill 一次打开一个仓库。点击顶部仓库名可从最近打开的 5 个仓库中切换，关闭仓库后直接回到仓库管理。项目较多时，可以扫描父目录批量导入，用分组和收藏整理项目。

- **查找代码来源**　按作者、提交信息、SHA、路径或内容搜索，从文件历史或逐行追溯跳回提交图。
- **审阅文件**　文本差异默认保留变更前后各 3 行，可点击折叠行展开一段或在工具栏展开全文。对比图片时可并排查看、拖动分隔线或叠加两版。二进制文件支持十六进制预览。
- **整理历史**　合并、变基、摘取或还原提交。处理[合并提交](docs/features.md#合并提交的主线)时可选择主线并预览差异。遇到[冲突](docs/features.md#解决冲突)时可逐块选左侧、右侧或两侧，撤销选择并编辑合并结果。
- **同步远端**　强制推送使用显式的 `--force-with-lease`。若远端分支与预览时的预期不符，Git 会拒绝覆盖。请先获取更新再[核对差异](docs/features.md#远端同步)。

仓库信任默认只在当前会话生效。确认目录来源并勾选「始终信任此目录」后，GitRill 才会把路径写入 Git 全局配置的 `safe.directory`。

### 常用快捷键

| 操作 | macOS | Windows / Linux |
| --- | --- | --- |
| 打开仓库 | `⌘ O` | `Ctrl O` |
| 命令面板 | `⌘ P` | `Ctrl P` |
| 搜索 | `⌘ F` | `Ctrl F` |
| 偏好设置 | `⌘ ,` | `Ctrl ,` |
| 刷新 | `F5` | `F5` |

可在「偏好设置 → 快捷键」修改或恢复默认值。按 `⌘ P` 或 `Ctrl P` 还能找到仓库统计、二分查找、补丁、GitFlow 和 Git LFS 等工具。

在「偏好设置 → 通用与外观 → 显示」选择日期格式和 12 或 24 小时制。提交图、提交信息、文件历史和行历史会同步更新。

### 软件更新

在「偏好设置 → 关于 GitRill」查看版本、架构和更新历史。带发布公钥的正式构建默认在启动后及每小时检查一次。点击状态栏版本号可手动检查，出现升级箭头后点击下载。校验通过后，保存草稿并点击「重启以更新」。

自动线路在 GitHub 请求失败时可能使用第三方代理。可在「关于 GitRill」直接选择自动、GitHub 或 gh-proxy，按版本查看更新历史，也可关闭自动检查。安装受限或升级中断时，请查看[手动安装与恢复说明](docs/features.md#软件更新)。

## 性能对比

### 内存占用

在 Apple M4 Pro、macOS 27.3 上，用 GitRill v0.1.0 的原生窗口打开一个临时仓库。仓库按[搜索测试](crates/gitrill-app/src/app/pages/tests.rs)生成，包含 **10 万条线性提交**，每次修改同一个短文本文件。GitRill 按页加载历史，打开仓库时只读取最近 1,000 条提交。

| 测量阶段 | 主进程物理内存（footprint） | 驻留内存（RSS） |
| --- | ---: | ---: |
| 安装版加载首屏，历史列表已有 1,000 条提交 | **49.88 MiB** | 146.27 MiB |
| 首次搜索无匹配，已扫描全部 10 万条提交并保留索引 | **75.75 MiB** | 157.72 MiB |

第二阶段使用同版源码的 release 测试构建，自动触发搜索并核对扫描条数。该构建首屏占用 49.86 MiB。各阶段独立启动三轮，每轮在加载或搜索完成后等待 2 秒，再用 [macOS 进程计数器](scripts/soak_macos.c)每 200 毫秒采样一次，共 21 次。先取每轮中位数，再取三轮中位数。

首图采用主进程物理内存的四舍五入值，不含 Git 子进程。表中两项内存指标不可相加。实际占用会随分支结构、文件大小和打开的仓库数量变化。

### 大仓库首次搜索与换词搜索

在三个开源仓库中分别搜索两个不同的关键词，两个词都没有匹配项。每次都要查完整段历史，换词后可以复用会话内的搜索索引。下表同时列出每页 1,000 条时加载第 55 页的用时。

| 仓库与样本 HEAD | 提交数 | 加载第 55 页 | 首次搜索 | 换词搜索 |
| --- | ---: | ---: | ---: | ---: |
| Homebrew/brew `32a8866f741c` | 55,000 | 57 ms | 1,362 ms | **69 ms** |
| git/git `b8df996a24bc` | 86,839 | 54 ms | 2,033 ms | **85 ms** |
| python/cpython `b3fb63549b87` | 175,819 | 44 ms | 5,291 ms | **192 ms** |

以上为此前在 macOS ARM64 上用开发构建测得的单轮数据，Git 对照查询不计时。系统可能已有文件缓存，前两组测量时还在准备下一套仓库。引用变化或索引超出内存预算时，GitRill 会[重新读取历史](docs/architecture.md#历史搜索与提交图)。

### 可复现的本地样本

GitRill v0.1.0，Apple M4 Pro，macOS 27.3，Rust 1.99.1，Git 2.54.0。下表列出开发构建的观测范围。10 万条提交的搜索测试独立运行四轮，其余样本各三轮。离屏计时不含显示器呈现延迟。

| 测试场景 | 测量结果 |
| :--- | :--- |
| 1 万条提交 | 首条提交可见 **520–591 ms**，滚动处理 p95 为 **0.32–0.52 ms** |
| 10 万条线性提交 | 首次无匹配 **665–745 ms**，随后每轮查询 5 次。20 次查询的单次耗时为 **38–47 ms**，中位数 **44.5 ms**，索引预留 **27.625 MiB** |
| 1 万行、128 条泳道的提交图 | 每轮 11 次重新布局的中位数 **6.27–6.38 ms**，单图数据约 **1.32 MiB** |
| 读取 8 MiB 工作区变更 | **21.8–22.1 ms** |

## 开发与构建

### 从源码运行

准备 Rust 1.89+、Cargo 和 Git 2.25.1+。Debian 或 Ubuntu 还需安装 `build-essential`、`pkg-config` 和 `libfontconfig1-dev`。

```sh
git clone https://github.com/Airnan946/gitrill.git
cd gitrill
cargo run --locked -p gitrill-app -- .
```

省略 `-- .` 可直接启动应用。将 `.` 换成其他仓库路径可打开指定仓库。若可执行文件已在 `PATH` 中，可使用 `gitrill <路径>`。目录名以短横线开头时，使用 `gitrill -- -topic`。

默认从 `PATH` 查找 Git，也可在「设置 → Git 与差异」选择「跟随系统」或「自定义」并指定可执行文件。跟随系统时可用 `GITRILL_GIT_PATH` 指定 Git。用 `GITRILL_CONFIG_DIR` 隔离应用偏好和最近仓库记录。模块分工、后台任务和写入保护见[架构说明](docs/architecture.md)。

<details>
<summary>运行测试与复测性能</summary>

按[桌面端 CI](.github/workflows/desktop.yml)检查工作区。性能样本请逐条运行。

```sh
cargo test --workspace --locked --no-fail-fast
cargo test --locked -p gitrill-app --test performance -- --ignored --nocapture
cargo test --locked -p gitrill-app --lib large_search -- --ignored --nocapture
cargo test --locked -p gitrill-ui --lib wide_history_cost -- --ignored --nocapture
```

复测[真实仓库搜索](crates/gitrill-app/src/app/pages/tests/field.rs)时，使用可丢弃的完整工作副本，保留远端跟踪引用。将 `GITRILL_BENCH_REPO` 设为该副本的绝对路径，`GITRILL_BENCH_PAGES` 设为 `55`，`GIT_OPTIONAL_LOCKS` 设为 `0`，保持 `GITRILL_BENCH_CASE` 未设置。运行 `cargo test --locked -p gitrill-app --lib real_history_pages -- --ignored --nocapture`，核对输出中的提交数。未指定仓库时该测试会跳过。

</details>

<details>
<summary>构建桌面安装包</summary>

- **macOS**　安装 Xcode 命令行工具及对应 Rust 目标，执行 `scripts/package-macos.sh`。可传入 `arm64` 或 `x86_64`。
- **Linux**　在 Debian 或 Ubuntu 上另装 `curl rpm squashfs-tools desktop-file-utils`，执行 `scripts/package-linux.sh`。
- **Windows**　安装 NSIS 3 和对应的 Rust MSVC 目标，在独立 PowerShell 窗口执行以下命令。ARM64 使用 `aarch64-pc-windows-msvc`。

```powershell
$target = 'x86_64-pc-windows-msvc'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release -p gitrill-app --bin gitrill --target $target
if ($LASTEXITCODE -eq 0) {
    python -B scripts/package.py windows "target/$target/release/gitrill.exe" --installer
}
```

按目标目录将六组产物及对应的 SHA-256 文件汇总到 `target/package/v<版本号>/`，执行 `python3 -B scripts/package.py check-set`。手动运行[桌面打包工作流](.github/workflows/packages.yml)可演练六组构建、Fedora 44 双架构 RPM 安装验证和临时签名。正式发布由受保护的版本标签触发。

</details>

## 致谢

GitRill 使用 [Rust](https://www.rust-lang.org/) 和 [CPUI](https://github.com/DEEIX-AI/cpui) 构建，仓库操作由 [Git](https://git-scm.com/) 执行。感谢 [SourceGit](https://github.com/sourcegit-org/sourcegit)（MIT）为功能设计、部分 Git 命令和状态处理提供参考，感谢 [Winc](https://github.com/DEEIX-AI/Winc) 为界面和交互设计提供参考。

## 开源协议

GitRill 自有代码和资源采用 [Apache License 2.0](LICENSE-APACHE)，版权信息见 [NOTICE](NOTICE)。第三方内容保留各自的许可，详见[来源与版权声明](THIRD-PARTY-LICENSES.md)和[依赖许可清单](LICENSE-THIRD-PARTY.txt)。
