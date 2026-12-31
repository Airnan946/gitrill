# AI 编码协作规范

本文件适用于 GitRill 整个仓库。GitRill 使用 Rust、CPUI 和 Git CLI 开发，面向 macOS、Windows 和 Linux。

## 开始工作前

- 先检查 `git status --short --branch`、`git diff` 和 `git diff --cached`，了解已有改动，再阅读与任务相关的文档、代码和测试，理清调用链。
- 以当前代码和可复现的验证结果判断问题。区分已实现行为、历史验证记录和规划，发现文档与实现不一致时核对相关源码。
- 遵守用户指定的范围、阶段顺序和暂停要求。关键需求有歧义时及时沟通，同时推进不依赖答案的工作。避免无关重构、依赖升级和功能扩展。
- 按[功能指南](docs/features.md)核对当前功能范围，需要时对照 SourceGit 的参考行为。Winc 仅供视觉、交互与工程设计参考，不复制代码或主题资产。引入依赖或复用第三方内容时核对许可，按需更新 [第三方许可清单](THIRD-PARTY-LICENSES.md) 并保留原有声明。

## 模块职责

| Crate | 职责 | 可依赖的仓库内模块 |
| --- | --- | --- |
| `crates/gitrill-model` | 领域模型、差异计算和行级变换，供显示和写入共用 | 无 |
| `crates/gitrill-git` | Git CLI 发现与执行、输出解析、仓库读写、进度与取消 | model |
| `crates/gitrill-state` | 偏好持久化、仓库快照、文件系统监听与刷新范围 | git、model |
| `crates/gitrill-ui` | CPUI 主题、提交图布局与绘制、差异和文件预览组件 | model |
| `crates/gitrill-app` | 应用入口、单实例、编辑器与认证回调、页面交互、仓库会话和后台任务调度 | ui、state、git、model |

- 保持依赖方向，`model`、`git`、`state` 不引入 CPUI。组件通过入参获取数据，仓库操作由应用层调度。
- Git 命令、文件读取和大规模差异计算放到后台执行。返回结果时核对仓库、会话和请求，避免切换标签、关闭重开或连续选择后显示过期结果。大列表保留虚拟化，避免逐帧重算。
- 界面文案使用 Fluent，修改时同步维护 `crates/gitrill-app/locales/` 下的 `en-US`、`zh-CN`、`zh-TW`，保持键名和占位参数一致。

## Git 客户端行为与数据保护

- 复用 [Git 执行器](crates/gitrill-git/src/runner.rs)，通过参数数组传参并指定工作目录。优先使用 Git 的机器可读格式和 NUL 分隔输出，区分引用与路径参数，二进制内容保留原始字节。
- 仓库写操作复用 [写入调度](crates/gitrill-app/src/app/writes.rs)，按规范化的工作树根路径串行执行，收到写后刷新结果再解除占用。失败、取消和部分完成时都要让用户了解仓库的实际状态。
- 丢弃、重置、删除引用、改写历史等操作沿用[确认与复核流程](crates/gitrill-app/src/app/guard.rs)。执行前按操作核对 HEAD、目标引用、贮藏对象或进行中的操作。目标已变化时停止并重新确认。
- 拉取和推送明确展示远端及分支。强推使用[预览时记录的目标引用和预期旧值](crates/gitrill-git/src/sync.rs)构造显式 `--force-with-lease`。切换目标后重新预览，禁止静默改用 `--force`。
- 仓库信任默认限于当前会话，仅在用户明确选择后写入全局 `safe.directory`。保留 askpass 和 Git 编辑器在单实例转发前处理的顺序。日志、截图和错误报告不得暴露密码、令牌、私钥或含凭据的远端地址。

## 架构文档与大型变更

- 每次变更检查模块边界、数据流、并发模型和关键约束。有影响时同步更新 [架构说明](docs/architecture.md)，明确哪些行为已实现，哪些仍在规划。
- 公开文档保留[中文 README](README.md)、[英文 README](docs/README.en.md)、[功能指南](docs/features.md)和[架构说明](docs/architecture.md)。功能变化时同步更新相关说明。过程方案、计划、评审、待办和测试记录统一保存在 Git 忽略的 `docs/local/`，按实际需要创建目录。
- 大型变更实施前在 `docs/local/` 编写独立方案与计划，说明目标、现状、涉及的模块、设计取舍、实施阶段、验证方法、风险和兼容性。实施中按实际进度更新关键决策和验证结果。

## 测试与验证

开发基线为 Rust 1.89+（Edition 2024）和 Git 2.25.1+。代码改动先运行相关测试，交付前对照 [桌面端 CI](.github/workflows/desktop.yml) 完成工作区检查。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo build --workspace --locked
cargo test --workspace --locked --no-fail-fast
```

- 新增或修复行为时补充相应测试。纯逻辑在所属模块测试，仓库读写用 [Git 集成测试](crates/gitrill-git/tests/integration.rs) 核对实际的 HEAD、索引和工作区，快照与监听分别参考 [快照测试](crates/gitrill-state/tests/snapshot.rs) 和 [监听测试](crates/gitrill-state/src/watch.rs)，页面交互参考 [CPUI 离屏测试](crates/gitrill-app/tests/ui.rs)。
- 使用临时仓库、CloudNotes 示例、本地裸仓库或回环服务验证写入和同步。用 `GITRILL_CONFIG_DIR` 隔离应用偏好。不拿用户的工作副本、真实远端或凭据做破坏性测试。
- 测试身份优先用 `git -C <临时仓库> config --local` 设置。需要隔离 Git 全局配置时，将 `GIT_CONFIG_GLOBAL` 指向临时文件。用命令前缀、子进程环境或独立子 shell 限定测试变量的作用域，包括 `GIT_AUTHOR_*` 和 `GIT_COMMITTER_*`。禁止在测试环境中提交项目改动。
- 涉及性能、安装或分发时，参考[桌面端 CI](.github/workflows/desktop.yml) 和 [scripts](scripts/)，本地已有验证记录时可一并参考。性能样本需单独运行 `cargo test --locked -p gitrill-app --test performance -- --ignored --nocapture`。macOS 本地打包默认使用 ad hoc 签名，正式签名和公证按用户授权执行。
- 仅修改文档时检查内容、路径、命令和差异即可。验证受阻时记录具体原因、已完成的替代检查及剩余风险。

## 人机协作测试模式

- 智能体尽量完成构建、自动化测试、仓库状态核对和可观测的原生交互。视觉偏好、操作手感和当前环境无法覆盖的设备或辅助技术体验，列出具体场景供用户验收。
- 原生测试前检查已有 GitRill 进程，注意单实例可能把请求转发给用户正在使用的窗口。确认环境隔离后用 `cargo run --locked -p gitrill-app -- <临时仓库路径>` 启动。只退出本轮启动的测试进程，清理本轮临时数据。
- 界面改动按受影响场景检查 900×600、1280×800、浅色与深色主题，关注长路径、中文、缩放、键盘焦点和空状态。截图只保留必要区域，避免采集无关内容。
- 分别说明离屏测试、原生窗口、交叉编译和各平台实测结果。回环传输不能证明真实托管服务认证可用。遇到系统权限限制时说明影响，不绕过授权或修改应用安全配置。

## Git 与工作区

- 保护用户已有的工作区和暂存区改动。此前修改的内容若被调整，以当前内容为起点。涉及行为或设计冲突、归属不清时先核对，继续处理不受影响的部分。
- 每次提交或改写历史前，在执行操作的同一环境中运行 `git var GIT_AUTHOR_IDENT` 和 `git var GIT_COMMITTER_IDENT`，核对姓名和邮箱。若有测试配置残留或身份与预期不符，先恢复正常环境并复核。提交后用 `git log -1 --format='%h %an <%ae> / %cn <%ce>'` 验证实际作者和提交者，批量改写时逐条检查。
- 已完成并适当验证的改动及时按任务或阶段分批提交，提交前核对暂存差异，只包含本次相关文件。用户明确要求暂不提交或分阶段确认时遵守该要求。
- 提交信息采用 `类型(范围): 中文描述`，例如 `fix(git): 修复重命名文件的路径解析`、`feat(ui): 支持提交图悬停追踪`。不提交 `target/`、临时仓库、凭据或本机配置。
- 推送、合并和发布需用户明确授权。本地提交不代表授权推送。整理历史仅限本任务尚未推送的提交，改写已推送或他人的提交前须获得明确授权并确认影响。

## 沟通与交付

- 长任务及时同步进展、关键发现和影响方向的问题。交付时说明改动及原因、验证依据、未完成事项和剩余风险，区分通过、失败、环境受阻与未验证。
