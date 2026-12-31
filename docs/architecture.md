# GitRill 架构

[首页](../README.md) / [功能指南](features.md)

GitRill 用 Rust 和 CPUI 构建原生桌面界面。仓库数据由本机 Git 读写，应用保存偏好、仓库快照和当前会话的视图状态。用户在界面选择操作后，应用层负责调度后台任务，检查返回结果是否仍属于当前请求，再更新对应的仓库页面。

## 模块边界

| 模块 | 职责 | 仓库内依赖 |
|---|---|---|
| [gitrill-model](../crates/gitrill-model/src) | 提交、引用和文件变更模型，文本差异与选区变换 | 无 |
| [gitrill-git](../crates/gitrill-git/src) | Git 发现与执行、输出解析、仓库读写、进度和取消 | model |
| [gitrill-state](../crates/gitrill-state/src) | 仓库快照、文件系统监听、刷新范围和偏好文件 | git、model |
| [gitrill-ui](../crates/gitrill-ui/src) | 主题、提交图、差异和文件预览组件 | model |
| [gitrill-app](../crates/gitrill-app/src) | 应用入口、页面交互、仓库会话、后台任务与写入调度 | ui、state、git、model |

只有 app 和 ui 依赖 CPUI。界面组件通过参数接收数据，仓库操作由应用层发起。显示与写入共享 model 的行边界和选区变换规则。

## 启动与配置

[应用入口](../crates/gitrill-app/src/lib.rs)先解析命令行。Git 发起的认证、提交消息编辑和变基编辑由[回调入口](../crates/gitrill-app/src/hidden.rs)独立处理，避免被主窗口的单实例机制转发。普通启动加载 Fluent 语言资源与偏好，随后创建窗口或把打开请求转交给已有实例。

[偏好存储](../crates/gitrill-state/src/preferences.rs)管理配置目录和 JSON 文件。显式设置的 `GITRILL_CONFIG_DIR` 优先。Windows 便携版通过可执行文件旁的 `gitrill.portable` 标志使用同目录下的 `data` 保存偏好，安装版继续使用系统配置目录。[应用层](../crates/gitrill-app/src/app/persistence.rs)合并连续修改，串行写入临时文件并替换原文件，正常退出时完成待保存的修改。读取失败时保护原文件。三种语言的界面文案位于 [locales](../crates/gitrill-app/locales)。

## 从打开仓库到显示页面

1. [刷新调度](../crates/gitrill-app/src/app/refresh.rs)在后台发现 Git、解析工作树和 Git 目录，建立监听并读取[仓库快照](../crates/gitrill-state/src/repo.rs)。快照包含 HEAD、工作区变更、首页提交、引用、远端、贮藏、工作树、子模块和进行中的操作。
2. 后台任务通过消息通道返回结果并唤醒界面。应用按仓库、会话和请求编号判断结果是否有效。同一路径关闭后重开会创建新会话，旧请求不能覆盖新页面的选择和草稿。
3. [仓库页面](../crates/gitrill-app/src/app/repository.rs)组合历史、本地更改和文件预览。每个标签页分别维护筛选、选中项、滚动位置和进行中的读取。切换文件或对比版本时取消旧请求，并丢弃迟到的结果。

### 读取与监听

[读取队列](../crates/gitrill-app/src/app/read_budget.rs)为 Git 只读任务分配 4 个工作线程，为文件预览建模分配 2 个。每组最多等待 64 个任务，预览队列额外限制输入总量为 64 MiB。队列饱和时返回繁忙状态。写入、子进程取消与管道读取独立于这两组队列。

[文件监听](../crates/gitrill-state/src/watch.rs)覆盖工作树、Git 目录和公共目录。各仓库独立注册监听，共享[计时线程](../crates/gitrill-state/src/watch/debounce.rs)。事件按刷新范围合并，默认安静期为 120 毫秒。

普通工作区变化在核对检出状态后局部更新文件列表和预览，保留历史与提交图。如果局部刷新期间收到全量请求，调度器保留该请求。仓库写入结束后执行全量刷新。

## 历史、搜索与提交图

[分页逻辑](../crates/gitrill-app/src/app/pages.rs)分别维护主历史和查询结果。主历史默认每页 1,000 条。搜索游标记录 Git 已扫描的记录数，因此即使某段历史没有命中，下一页也能从正确位置继续。换词或更改范围时清除旧结果，追加失败时保留已加载的页面。

[历史缓存](../crates/gitrill-git/src/repo/search/cache.rs)按内存额度保存提交顺序和搜索数据。主历史追加时核对交叠记录，慢仓库可以预读后续顺序。引用、检出状态或相关配置发生变化时，旧索引失效。无法保留完整索引时仍可从 Git 流式读取。

[提交图](../crates/gitrill-ui/src/graph.rs)根据父关系分配泳道和颜色。追加历史时复用稳定前缀，无法安全复用时重新布局。筛选隐藏中间提交后，根据父链计算可见祖先，并以虚线区分跨越隐藏提交的连接。

## 文件预览与局部写入

[差异模型](../crates/gitrill-model/src/diff.rs)提供文本行号、变更块和行内变化区间。[差异视图](../crates/gitrill-ui/src/diff.rs)按可见行绘制，支持单栏和双栏布局。文本建模限制输入字节和行数，二进制预览最多保留 64 KiB。图片解码和合成单独限制资源消耗。

[行级操作](../crates/gitrill-git/src/lines.rs)绑定预览时的工作树、路径、索引项、文件模式和原始内容。更改筛选或折叠目录导致目标隐藏时，应用清除失效预览。写回前再次检查文件与索引，版本变化时要求重新选择。

[冲突处理](../crates/gitrill-git/src/conflict.rs)读取索引中的共同基线及双方版本，分别记录阶段是否存在和可用文本。因此空文件、已删除文件和无法文本预览的文件可以分别处理。

## 写入与保护

[Git 执行器](../crates/gitrill-git/src/runner.rs)按参数数组启动 Git，指定工作目录，处理标准输入、输出、进度和取消。路径与引用分开传递，文件列表优先使用 NUL 分隔的机器可读输出。用户配置的自定义动作由命令解释器执行。

[写入调度](../crates/gitrill-app/src/app/writes.rs)按规范化的工作树根路径串行执行，收到写后刷新结果后解除占用。写入成功但刷新失败时单独提示，避免用户误以为需要重复执行。关闭标签页后仍可接收操作结果。

| 操作 | 执行前的约束 |
|---|---|
| [历史操作与删除](../crates/gitrill-app/src/app/guard.rs) | 对照确认时的分支、HEAD、操作状态及目标引用或贮藏对象，发生变化时停止 |
| [合并提交的摘取与还原](../crates/gitrill-git/src/mainline.rs) | 按原始父顺序核对主线序号和对象，检查工作区与计划后向 Git 传入显式 `-m` |
| [推送](../crates/gitrill-git/src/sync.rs) | 绑定来源、目标引用及推送地址。强推使用预览时的预期旧值构造 `--force-with-lease` |
| [仓库信任](../crates/gitrill-git/src/safe.rs) | 默认仅在当前会话向对应仓库的 Git 命令传入信任路径，明确选择后才持久化 |

应用内的串行调度仅覆盖 GitRill 发起的操作。其他 Git 进程仍可修改仓库，因此确认时的预览、执行前的复核和写后刷新各有独立作用。
