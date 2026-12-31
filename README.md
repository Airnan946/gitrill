<p align="center">
  <img src="logo.png" width="112" height="112" alt="GitRill">
</p>
<h1 align="center">GitRill</h1>
<p align="center">沿提交图追踪分支，在差异视图中逐行整理提交。</p>
<p align="center">
  <a href="docs/README.en.md">English</a> &nbsp; / &nbsp;
  <a href="docs/features.md">功能指南</a> &nbsp; / &nbsp;
  <a href="docs/architecture.md">架构说明</a>
</p>

GitRill 是一款面向 macOS、Windows 和 Linux 的桌面 Git 客户端，使用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui) 构建，调用本机 Git 操作仓库。界面支持简体中文、繁体中文和英文，可跟随系统切换浅色或深色外观。

## 主要功能

- **管理仓库**　打开、克隆或新建仓库，扫描目录批量导入，用标签页、分组和收藏管理多个项目。
- **追踪变更**　按分支、作者、提交信息、SHA 或路径查找提交，从文件历史和逐行追溯跳回提交图。
- **审阅差异**　对比两个版本，切换单栏和双栏视图，查看行内高亮、图片差异或二进制文件的十六进制预览。
- **整理提交**　按文件、变更块或行暂存和取消暂存，预览贮藏，逐块解决冲突并编辑合并结果。
- **管理分支**　合并、变基、摘取或还原提交。处理合并提交时可以[选择主线并预览差异](docs/features.md#合并提交的主线)。
- **同步远端**　推送前核对来源和目标。强制推送使用显式租约，远端分支与预期不符时拒绝覆盖。

## 构建安装包

手动运行[桌面打包工作流](.github/workflows/packages.yml)可演练六组构建、Fedora 44 双架构 RPM 安装验证和临时签名。只有受保护的正式版本标签通过主线、版本、回归和签名检查后，发布任务才会创建草稿、复核附件并发布到 GitHub Releases。生产签名和托管发布流程仍需验证。安装前请准备好 Git。

| 平台 | 格式 | 本机构建 |
| --- | --- | --- |
| Windows | 安装程序、便携 ZIP | 安装 NSIS 3 和对应的 Rust MSVC 目标，在 PowerShell 中执行下方命令 |
| macOS | DMG、应用 ZIP | 安装 Xcode 命令行工具，执行 `scripts/package-macos.sh`。可指定 `arm64` 或 `x86_64`，需先安装对应的 Rust 目标 |
| Linux | AppImage、deb、rpm、tar.gz | 除编译依赖外，在 Debian 或 Ubuntu 安装 `curl rpm squashfs-tools desktop-file-utils`，执行 `scripts/package-linux.sh` |

Windows 发布包静态链接 C 运行库。以下命令在单独的 PowerShell 窗口运行，ARM64 构建将目标改为 `aarch64-pc-windows-msvc`。

```powershell
$target = 'x86_64-pc-windows-msvc'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release -p gitrill-app --bin gitrill --target $target
if ($LASTEXITCODE -eq 0) {
    python -B scripts/package.py windows "target/$target/release/gitrill.exe" --installer
}
```

- Windows 便携版解压到可写目录，偏好保存在相邻的 `data` 目录。
- macOS 使用本地 ad hoc 签名，未经过 Apple 公证。将 GitRill.app 复制到“应用程序”后启动。如果系统无法验证开发者，请先确认下载来源并核对 SHA-256，再按 [Apple 的说明](https://support.apple.com/zh-cn/guide/mac-help/mh40616/mac)在“系统设置 → 隐私与安全性”中仅允许此次打开。遇到损坏或恶意软件警告时请停止安装。
- Linux 的 tar.gz 解压后运行 `./install.sh` 安装到当前用户目录，AppImage 下载后需赋予执行权限。

将六组产物和对应的 SHA-256 文件按目标目录汇总到 `target/package/v0.1.0/` 后，运行 `python3 -B scripts/package.py check-set` 检查完整性。

## 软件更新

在「偏好设置 → 关于 GitRill」查看版本和架构、检查更新或浏览更新历史。展开同页「更新」区域的「详情」可选择下载线路。在配置了发布公钥的正式构建中，点击底部版本号可检查更新。出现升级箭头后点击下载，通过校验后再点击重启。默认启动时和每小时只检查版本。自动线路在 GitHub 请求失败时可能使用第三方代理。可选择仅 GitHub 或关闭自动检查。[安装限制和恢复](docs/features.md#软件更新)列出了需要手动处理的情况。

## 从源码运行

需要 Rust 1.89 及以上版本、Cargo 和 Git 2.25.1 及以上版本。目标平台为 macOS 13+、Windows 10+ 和 Linux。

在 Debian 或 Ubuntu 上，从源码构建前请安装 `build-essential`、`pkg-config` 和 `libfontconfig1-dev`。Linux 的源码兼容目标为 glibc 2.28 及以上，预编译包所需的 glibc 版本取决于构建环境。使用较旧的发行版时，建议在本机编译。

```sh
git clone https://github.com/Airnan946/gitrill.git
cd gitrill
cargo run --locked -p gitrill-app
```

在项目根目录执行 `cargo run --locked -p gitrill-app -- .` 可打开当前仓库。将 `.` 换成其他仓库路径即可打开指定仓库。安装后可直接运行 `gitrill <路径>`。目录名以短横线开头时，使用 `gitrill -- -topic`。

默认从 `PATH` 查找 Git。可用 `GITRILL_GIT_PATH` 指定 Git 可执行文件，用 `GITRILL_CONFIG_DIR` 指定应用偏好目录。仓库信任默认只在当前会话生效，明确选择「始终信任此目录」后才写入 Git 全局配置。

## 用示例仓库上手

在欢迎页或命令面板选择「打开示例仓库」。GitRill 会创建临时仓库 **CloudNotes** 和本地远端，无需托管平台账号。正常退出时会清理示例数据。

1. 悬停在提交图的分支线上，沿高亮路径查看分支的分叉和合并。单击侧栏分支可筛选历史。
2. 选中基准提交，按住 `⌘` 或 `Ctrl` 单击目标提交。交换两个版本，观察新增与删除的方向变化。
3. 打开「本地更改」。`src/editor.css` 已暂存，`src/Editor.tsx` 尚未暂存。选几行加入暂存区，再检查下一次提交的内容。

## 常用快捷键

| 操作 | macOS | Windows / Linux |
|---|---|---|
| 打开仓库 | `⌘ O` | `Ctrl O` |
| 命令面板 | `⌘ P` | `Ctrl P` |
| 搜索 | `⌘ F` | `Ctrl F` |
| 偏好设置 | `⌘ ,` | `Ctrl ,` |
| 刷新 | `F5` | `F5` |

可在「偏好设置」中修改快捷键或恢复默认值。更多操作见[功能指南](docs/features.md)，包括仓库信任、冲突处理和推送保护。

## 许可与致谢

GitRill 自有代码和资源采用 [Apache License 2.0](LICENSE-APACHE)。版权信息见 [NOTICE](NOTICE)。

GitRill 使用 Rust 和 CPUI 实现，功能、部分 Git 命令和状态处理参考 [SourceGit](https://github.com/sourcegit-org/sourcegit)（MIT），界面与交互设计参考 [Winc](https://github.com/DEEIX-AI/Winc)。第三方内容保留各自的许可，详见[来源与版权声明](THIRD-PARTY-LICENSES.md)和[依赖许可清单](LICENSE-THIRD-PARTY.txt)。
