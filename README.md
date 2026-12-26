# Agent Disk Inspector

一个 macOS 优先的桌面空间检查工具，用于查看 AI Coding Agent 产生的缓存、日志和临时文件占用。它只做**只读扫描**并展示报告，不会在扫描后自动删除任何东西；清理必须由用户预览计划、明确勾选、二次确认，且只把目标**移入系统废纸篓**。

- **桌面端**：Rust + Tauri 2（macOS 优先，离线本地运行）
- **前端**：React 19 + TypeScript + Vite + Tailwind CSS 4
- **扫描范围**：仓库内置 TOML 应用数据根 + 内置启发式分类器
- **许可证**：[MIT](LICENSE)

## 目录

- [Agent Disk Inspector](#agent-disk-inspector)
  - [目录](#目录)
  - [功能特性](#功能特性)
  - [界面预览](#界面预览)
  - [安装](#安装)
    - [环境要求](#环境要求)
    - [macOS 首次打开与 Gatekeeper 放行](#macos-首次打开与-gatekeeper-放行)
    - [可选：完全磁盘访问权限](#可选完全磁盘访问权限)
  - [快速开始（从源码运行）](#快速开始从源码运行)
  - [使用流程](#使用流程)
  - [架构](#架构)
    - [分层原则](#分层原则)
    - [关键契约](#关键契约)
  - [扫描范围与安全](#扫描范围与安全)
  - [开发](#开发)
    - [检查](#检查)
    - [提交规范与 UI 设计规范](#提交规范与-ui-设计规范)
  - [贡献](#贡献)
  - [许可证](#许可证)

## 功能特性

- **应用识别**：启动时只读扫描本地磁盘（启动盘与 `/Volumes` 下的本地卷挂载点，跳过系统、隐藏、库与构建目录，不跟随符号链接），读取 `.app` 的 `Info.plist` 与图标。内置目录作为高置信身份种子（`curated`），标准用户目录（`Library/Caches`、`Library/Application Support`、`Library/Containers`）中按 bundle id / 应用名精确命名的缓存与数据目录，以及主目录与文稿目录下按应用名（含连字符形式）命名的数据目录（如 `~/Qianwen`、`~/Documents/Codex`、`~/Documents/Trae-CN`）由后端自动推导并合并，不逐条枚举；未收录应用按应用包元数据与数据痕迹打分，分为自动识别（`detected`）与疑似候选（`candidate`），排除系统应用与安装器/辅助程序；无应用包的 CLI 工具、主目录与文稿目录下的数据目录按强身份令牌与结构证据给出候选（`candidate`）。
  - 新识别应用只在标准用户目录中推导实际存在、规范化后仍位于用户主目录内且不是符号链接的数据根；除 bundle id 与应用名模板外，还会用高区分度身份令牌匹配 `Application Support`（含一层 `@vendor/<package>` 作用域目录）、主目录 `~/.*` 点目录、主目录与文稿目录下按应用身份命名或令牌匹配的直接子目录，并要求目录具备 Electron/Chromium 配置或会话等结构证据。识别不产生新规则。
- **应用确认**：以应用图标卡片展示识别结果，`curated` 与 `detected` 默认勾选，`candidate` 默认不选、需用户确认；只记住应用 id，不保存路径或规则。
- **只读扫描**：点击「开始扫描」只提交所选应用 id，由后端重新识别并过滤；只加载内置应用数据根与内置启发式分类器，不维护名称白名单，不读取外部规则文件，也不接受任意路径。扫描在后台线程执行，支持进度事件、状态对账、取消与补取报告。
- **扫描明细**：完整展示全部目录、文件、隐藏文件与符号链接（不跟随，不可选中），不截断、不聚合；顶层与各级子项按占用从大到小排序，支持多选、目录级联与折叠；显示风险标签、扫描问题与逻辑/实际占用。
- **建议保留项**：会话、项目、记忆、凭据、配置、插件、扩展、运行时依赖（含 `node_modules`、`packages`、`binaries`、`local-models`）、数据库、用户浏览器数据、应用程序包、隐藏文件、符号链接（不跟随）与未识别内容默认保留，以树状列表展示用途、占用与文件数；默认不选，可显式勾选后按废纸篓流程清理。
- **空间可视化**：圆环图按 Agent 应用展示占用与占比；「占用排行」页合并可清理项与建议保留项，支持筛选、占比条与定位到明细。
- **空间地图**：当前报告提供「地图 / 列表」两种等价视图。地图按实际占用面积绘制矩形树图：可清理目标支持目录树下钻与面包屑路径，按风险着色并配文字图例与详情面板（名称、占用、占比、路径、风险标签），悬停或聚焦可查看信息，右键色块可在访达中显示或复制路径；点击「在空间检查中查看」可定位到对应明细；列表视图复用「占用排行」。
- **扫描趋势**：每次已完成且未取消的扫描结束后，向应用配置目录的 `scan-trends.jsonl` 追加摘要（时间、总占用、可清理/建议保留字节数与各应用 id 的字节数，不保存路径或文件名；写入失败只记日志，不影响扫描结果）。只读查询最近最多 100 条，页面展示最近 12 次扫描的总占用变化、各应用增减与迷你趋势、扫描记录与等价数值表；已取消的扫描不计入。
- **清理**：勾选后通过「清理所选」生成计划，经二次确认执行；后端重新发现与复检目标，只把目标移入系统废纸篓，不提供永久删除。清空废纸篓后空间才会真正释放。
- **清理记录**：每次清理成功后以 JSONL 追加写入应用配置目录的 `cleanup-history.jsonl`（不保存路径），只读查询，按日期分组展示批次与每项明细；记录只追加，不提供删除或修改入口。
- **访达定位**：扫描明细、建议保留项与空间地图色块支持「在访达中显示」和「复制路径」，由后端重新校验路径与文件状态后执行。

## 界面预览

### 应用识别与扫描

**确认应用**：启动时只读识别本地 Agent 应用，以图标卡片展示；`curated` 与 `detected` 默认勾选，`candidate` 需手动确认。

![应用识别与确认](docs/screenshots/app-discovery.png)

**扫描报告**：圆环图展示各应用可清理项的占用与占比，下方是完整扫描明细（名称、占用、文件数、风险标签，支持展开与访达定位）。

![扫描报告与空间分布](docs/screenshots/scan-report.png)

**建议保留项**：会话、项目、凭据、配置、插件、运行时依赖等默认保留，以树状列表展示用途、占用与文件数，默认不选中。

![建议保留项](docs/screenshots/retained-items.png)

### 空间分析

**占用排行**：合并可清理项与建议保留项，按占用从大到小排列，支持筛选、占比条与定位到明细。

![占用排行](docs/screenshots/usage-ranking.png)

**空间地图**：按实际占用面积绘制矩形树图，支持目录树下钻、按风险着色与详情面板。

![空间地图](docs/screenshots/space-map.png)

### 历史记录

**扫描趋势**：展示最近 12 次扫描的总占用变化、各应用增减与迷你趋势。

![扫描趋势](docs/screenshots/scan-trends.png)

**清理记录**：按批次只读展示已移入废纸篓的条目与大小，不保存路径。

![清理记录](docs/screenshots/cleanup-history.png)

## 安装

### 环境要求

- macOS（推荐 macOS 13 及以上；macOS 15 Sequoia 及以上请按下方 Gatekeeper 步骤放行）
- 从本仓库的 Releases 下载 `.dmg` / `.app`，或按[快速开始](#快速开始从源码运行)自行构建
- 安装方式：打开 `.dmg`，将 `Agent Disk Inspector.app` 拖入「应用程序」文件夹

> **当前发布状态**：本项目尚未加入 Apple Developer Program，因此没有 `Developer ID Application` 签名证书，也没有进行 Apple **公证（notarization）**。Tauri 2 默认使用 ad-hoc 临时签名（仅满足 Apple Silicon 的基本签名结构，不含可验证的开发者身份）。从网络下载的 App 会被 macOS 的 **Gatekeeper（门禁）** 标记为隔离并拦截首次打开，这是系统的正常安全行为，并非 App 损坏。

### macOS 首次打开与 Gatekeeper 放行

首次双击时可能看到类似提示：

> 「无法打开『Agent Disk Inspector』，因为 Apple 无法检查其是否包含恶意软件」
> 或「未打开『Agent Disk Inspector』，因为 Apple 无法验证其是否包含可能危害 Mac 安全或泄漏隐私的恶意软件」

按 Apple 官方推荐方式，针对**这一个 App** 单独放行（不会关闭系统全局保护）：

1. 先双击一次被拦截的 App，让系统记录这次拦截，然后在警告弹窗中点「完成」或「好」。
2. 打开苹果菜单 >「系统设置」> 边栏中的「隐私与安全」> 向下滚动到「安全性」区域。
3. 此时会看到「已阻止『Agent Disk Inspector』以保护 Mac」之类的提示，点按「打开」或「仍要打开」。
4. 在二次确认弹窗中再次点按「仍要打开」，输入 Mac 登录密码（或使用触控 ID）确认。

**注意**：

- 「仍要打开」按钮通常只在首次拦截后的**约 1 小时**内出现；如果没有看到，先再双击一次 App，然后立刻回到「隐私与安全」查看。
- 在 **macOS 15 Sequoia 及以上**，右键/Control + 点按 App 选「打开」已无法绕过 Gatekeeper，必须使用上面的「隐私与安全」路径；较旧版本（macOS 14 及以下）可尝试右键「打开」作为快捷方式。
- 放行一次后，macOS 会把该 App 记为安全设置例外，之后可正常双击打开。更换新版本构建时可能需要重新放行。
- **不推荐**使用 `sudo spctl --master-disable` 全局关闭 Gatekeeper（macOS 15 起该做法已失效，且会降低系统对其他未知程序的防护）。

如果系统设置里始终找不到「仍要打开」，可改用终端仅移除该 App 的**隔离属性**（`com.apple.quarantine`），不修改 App 文件内容：

```bash
xattr -dr com.apple.quarantine "/Applications/Agent Disk Inspector.app"
```

输入命令后重新双击打开即可。请只在确认 App 来自本仓库 Releases 或由自己构建时执行上述放行操作；如需核对签名信息，可在终端运行 `codesign -dvv "/Applications/Agent Disk Inspector.app"`。

### 可选：完全磁盘访问权限

上面的 Gatekeeper 拦截发生在「系统设置 → 隐私与安全 → **安全性**」，和「**完全磁盘访问**」不是同一项权限，通常不需要额外授权：本工具只扫描已知 AI Agent 的应用数据目录，不扫描桌面、下载、图片等个人目录；文稿目录下也只扫描按应用身份推导出的 Agent 数据目录，不把整个文稿目录作为扫描根。

如果扫描报告中出现目录读取失败，且涉及外接卷或受 macOS 隐私保护的目录，可手动添加：

1. 「系统设置」>「隐私与安全」>「完全磁盘访问」。
2. 点击「+」，选中「应用程序」中的 `Agent Disk Inspector.app` 并打开。
3. 重启应用后重新扫描。

> 出于安全考虑，本工具不提供绕过系统权限的能力；若某些目录不可读，报告中会如实列出扫描问题。

## 快速开始（从源码运行）

环境要求：macOS、Node.js 22+、Rust stable、pnpm 12+。

```bash
pnpm install
pnpm tauri dev
```

仅预览前端界面（没有 Tauri 扫描能力）：

```bash
pnpm dev
```

构建 macOS 安装包（产物位于 `target/release/bundle/`；调试构建位于 `target/debug/bundle/`）：

```bash
pnpm tauri build
```

## 使用流程

1. **确认应用**：查看识别到的 Agent 应用卡片，`candidate` 需手动勾选确认。
2. **开始扫描**：后端按所选应用 id 重新识别并只读扫描，实时展示进度，可随时取消。
3. **查看报告**：在「空间检查」查看完整明细与「建议保留项」，在「占用排行」「空间地图」按占用分析，在「扫描趋势」查看历史变化。
4. **清理所选**：勾选目标后生成计划，预览将移入废纸篓的条目，再二次确认执行；也可在「清理记录」只读查看历史结果。

## 架构

项目采用 **monorepo + 分层架构**：桌面端的 React 展示层与 Tauri IPC 放在 `apps/desktop/`，Rust 业务能力按 `domain / application / infrastructure` 三层放在 `crates/`，构建配置、文档、脚本与应用数据根配置留在仓库根目录。

### 分层原则

```text
apps/desktop/                        桌面端应用
├── src/                             React 展示层
│   ├── app/                         应用启动、App 壳、布局（Sidebar / Toolbar）与全局样式
│   ├── pages/                       页面级视图（空间检查、排行、地图、趋势、记录、设置）
│   ├── features/                    业务功能模块（scan / cleanup / visualization）
│   ├── entities/                    共享领域类型（DTO / 风险等级 / 页面类型）
│   └── shared/                      跨层复用（api / lib / ui）
└── src-tauri/                       Tauri 2 IPC 适配层

crates/
├── domain/                          领域层：纯逻辑、端口与分类规则
│   ├── policy/                      路径安全策略（词法规范化、受保护根路径）
│   ├── rules/                       应用数据根解析与内置启发式分类器
│   └── core/                        只读发现与扫描引擎（通过 FsPort）
├── application/                     应用服务层
│   ├── app/                         应用识别、扫描/清理编排、记录、趋势与访达定位校验
│   └── cleanup/                     清理计划生成、执行前复检与废纸篓策略
└── infrastructure/                  基础设施层
    └── platform/                    LocalFs / LocalTrash / LocalReveal / 配置目录

config/default-scope.toml            内置应用数据根配置
scripts/                             图标生成等仓库脚本
```

依赖方向：

- **前端**：`app → pages → features → entities → shared`；上层可以依赖下层，下层不得反向依赖上层，`shared` 不依赖业务层。
- **Rust**：`apps/desktop/src-tauri`（IPC）→ `crates/application` → `crates/domain`；`crates/infrastructure` 负责实现领域/应用层使用的端口，领域层不依赖 Tauri 或平台实现。
- **数据流**：React 通过 Tauri IPC 调用语义化命令，后端完成发现、扫描、分类、清理计划与执行，前端不直接访问文件系统。

### 关键契约

- **扫描**：`get_app_overview` 只读扫描本地磁盘，返回识别到的应用（`id`、`name`、`iconDataUrl`、`confidence`）；`start_scan(appIds)` 只接受本次识别到的应用 id 并立即返回 `scanId`，后端通过 `scan-progress`、`scan-finished`、`scan-failed` 事件驱动前端，前端只接受当前 `scanId` 的事件。扫描进行中可通过 `get_scan_status(scanId)` 对账状态，事件丢失时用 `get_scan_report(scanId)` 补取报告。命令统一返回 `Result<T, AppError>`（`code` / `message` / `detail`）。
- **清理**：`plan_cleanup(scanId, targetIds)` 与 `execute_cleanup(planId)`；计划只保存在后端，执行只接受 plan id，必须经 `crates/application/cleanup` 与 `crates/application/app`。计划与执行前都按内置应用数据根与启发式分类重新发现并复检，拒绝失效、不在当前报告、不再分类为可清理或路径/符号链接状态已变化的目标。
- **清理记录**：`get_cleanup_history()` 只读返回本地记录（按完成时间倒序，跳过损坏行），只追加不修改，不提供删除或修改入口；前端只读展示，不能从记录触发清理。DTO 字段名由 `crates/application/app` 契约测试与 `apps/desktop/src/entities/types.ts` 锁定。
- **扫描趋势**：每次已完成且未取消的扫描结束后，后端向应用配置目录的 `scan-trends.jsonl` 追加摘要（时间、总占用、可清理/建议保留字节数与各应用 id 的字节数，不保存路径或文件名；写入失败只记日志，不影响扫描结果）。`get_scan_trends()` 只读返回最近最多 100 条（按时间顺序，跳过损坏行）；DTO 字段名由 `crates/application/app` 契约测试与 `apps/desktop/src/entities/types.ts` 锁定。
- **访达定位**：`reveal_scan_node(scanId, nodeId)` 与 `reveal_retained_node(scanId, path)` 分别只接受当前扫描报告的节点 ID 与当前报告保留项树中的显示路径；两者都重新发现可清理目标与保留项，解析真实路径并校验后由 `crates/infrastructure/platform` 执行。前端不传入任意路径，capability 不新增 shell 或文件系统权限。
- **扫描报告**：`retained` 保留项展示用途、保留原因、占用与文件数并携带报告内唯一 `id`，在「建议保留项」区域按报告内 ID 显式勾选后进入清理流程（默认不选、只移入废纸篓）；DTO 字段名由 `crates/application/app` 契约测试锁定。

## 扫描范围与安全

内置应用身份种子与少量显式数据根配置是 `config/default-scope.toml`，由后端只读加载；标准用户目录中的精确身份目录由后端推导，数据根内的清理/保留分类由 `crates/domain/rules` 的内置启发式分类器完成，不维护名称白名单。前端提供「空间检查」「占用排行」「空间地图」「扫描趋势」「清理记录」「关于与安全」六个页面；导航按「检查」（空间检查、占用排行、空间地图）与「记录」（扫描趋势、清理记录）分组，关于与安全固定在底部。不展示规则列表，也不提供规则编辑或任意路径输入。

- 识别与扫描范围由内置应用目录、标准用户目录模板与人工审核的应用数据根限定，不把 `~`、`~/Library`、`~/Library/Caches`、`~/Documents`、`/` 或系统目录作为扫描根；文稿目录下只允许按应用身份推导出的 Agent 数据目录。数据根内按名称语义、结构线索（如 Chromium/Electron 配置容器）、文件魔数与父路径上下文递归分类，高置信保留信号（会话、项目、凭据、配置、运行时依赖等）优先于缓存/日志等可清理词；整根缓存下出现 `Default`、`User` 等配置容器时自动降级为递归分类，避免整根默认勾选。最多 12 层、每个应用根最多检查 5 万个条目，不跟随符号链接，不进入会话、项目、插件、运行时依赖等高置信保留目录内部。
- 分类为建议清理项的主要是缓存、日志、临时目录、崩溃报告、更新/下载缓存、Service Worker/GPU/代码缓存等可再生产物；会话、项目、编辑历史、记忆、凭据、配置、插件、扩展、运行时依赖（含 `node_modules`、`packages`、`binaries`、`local-models`）、数据库、用户浏览器数据、应用程序包与未识别内容默认归入「建议保留项」。保留项默认不选中，仅在用户显式勾选并经计划预览与二次确认后才移入系统废纸篓。
- 清理与访达定位前，后端按当前整盘识别结果重新构建应用范围，并用当前文件系统重新分类发现目标；目标必须仍位于对应可清理目录或应用数据根内、仍被分类为可清理、未被替换为符号链接、规范化路径与扫描时一致，否则拒绝执行。
- 扫描趋势摘要与清理记录都只保存在应用配置目录（`scan-trends.jsonl`、`cleanup-history.jsonl`），不位于任何扫描范围、不保存路径，只通过只读命令查询，不提供删除或修改入口；扫描趋势同样不上传、不参与清理判断。
- 本地与离线优先：不接入遥测、统计、崩溃上报、远程字体、远程脚本或远程图片，生产 CSP 不放开任意外部网络。

## 开发

### 检查

每次修改后运行全量检查：

```bash
pnpm check
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
```

`pnpm check` 覆盖 TypeScript 类型检查、oxlint、oxfmt 格式检查、Cspell 拼写检查、Vitest 与前端构建。也可单独运行 `pnpm lint`、`pnpm format:check`、`pnpm spellcheck`。涉及 Tauri 配置、权限、构建或发布时，追加 `pnpm tauri build --debug`。

仓库采用 pnpm workspace：根目录脚本负责统一调度，前端应用位于 `apps/desktop`（包名 `@agent-disk-inspector/desktop`），Rust 工作区由根目录 `Cargo.toml` 管理；也可以直接进入 `apps/desktop` 执行 `pnpm dev`、`pnpm typecheck`、`pnpm test` 或 `pnpm tauri dev`。

### 提交规范与 UI 设计规范

- 提交信息遵循 [Conventional Commits](https://www.conventionalcommits.org/)，由 Commitlint 校验；`pnpm install` 通过 `prepare` 启用 Husky 钩子（`pre-commit` 运行 lint-staged，`commit-msg` 运行 Commitlint），请勿绕过钩子。
- UI 采用 macOS 优先的桌面设计原则，使用 Tailwind CSS utility 与 `apps/desktop/src/app/styles/index.css` 主题变量，通用组件基于 shadcn/ui（Radix UI 原语 + CVA）维护在 `apps/desktop/src/shared/ui/`，只跟随系统外观，不引入远程资源。实现与评审前阅读 `.agents/skills/ui-design/SKILL.md`（通用 UI 设计原则）与 `.agents/skills/project-ui-design/SKILL.md`（项目专属约束与令牌）。
- 仓库与操作约束详见 [AGENTS.md](AGENTS.md)。

## 贡献

欢迎通过 Issue 反馈识别遗漏、扫描问题或界面建议，也欢迎提交 Pull Request：

1. 先阅读 [AGENTS.md](AGENTS.md) 中的安全不变量与架构边界。
2. 为新增 Rust 逻辑补单元测试，跨模块流程补 `crates/application/app/tests/` 集成测试，新增前端状态或格式化逻辑补 Vitest 测试。
3. 提交前运行上面的全量检查，并确保文档与实际行为一致。
4. 遵循 Conventional Commits 编写提交信息。

## 许可证

本项目采用 [MIT License](LICENSE)。
