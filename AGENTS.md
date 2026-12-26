# AGENTS.md — Agent Disk Inspector

本文件是本仓库的 Agent 入口与强制约束，对当前目录及所有子目录生效，修改前必须先阅读。

项目：macOS 优先的桌面空间检查工具，只读扫描 AI Coding Agent 产生的缓存、构建产物与临时目录，由用户决定是否清理。

## 安全不变量（不可违反）

1. **扫描只读。** `agent-disk-core` 的扫描路径不得创建、修改、移动、重命名或删除被扫描文件，只允许读取元数据、目录项与有限文件头。
2. **扫描后不自动清理。** 扫描完成只展示报告，不得提供自动勾选、默认确认或跳过确认的清理入口。
3. **清理只移入废纸篓。** 必须经过“预览计划 → 明确勾选 → 二次确认 → 执行”；只允许移入系统废纸篓，不实现永久删除，也不允许绕过废纸篓直接删除。
4. **后端拥有最终裁决权。** 清理命令只接受当前有效扫描报告中的 target id、rule id、保留项 id 或 plan id，不得接受前端传入的任意路径。后端按当前内置应用数据根与内置启发式分类器重新发现可清理目标与保留项，校验路径规范化、仍位于对应可清理目录或应用数据根内、保护边界、符号链接与文件状态，并在执行前再次复检；过期、已取消、不再分类为可清理或不在当前报告中的目标不得用于清理。
5. **前端没有任意删除能力。** Tauri capability 保持最小权限；React 只调用语义化命令，不能获得通用 shell、文件系统或任意路径删除权限。
6. **分层识别、启发式分类与受限扫描。** 识别阶段只读扫描本地磁盘（启动盘与 `/Volumes` 下的本地卷挂载点，跳过系统、隐藏、库与构建目录，不跟随符号链接），读取 `.app` 的 `Info.plist` 与图标：以 `config/default-scope.toml` 内置目录为高置信种子；未收录应用按应用包元数据与数据痕迹打分，分为 `detected` 与 `candidate`，排除系统应用与安装器/辅助程序；新识别应用只在标准用户目录（含主目录与 `~/Documents` 下按应用身份精确命名或强身份令牌匹配、具备结构证据的直接子目录）推导实际存在、规范化后仍位于用户主目录内且不是符号链接的数据根，不得把 `~`、`~/Library`、`~/Library/Caches`、`~/Documents`、`/` 或系统目录作为扫描根。所有应用只套用仓库内置的启发式分类器（按名称语义、结构线索、文件魔数与父路径上下文分类），分类器仅在应用数据根及其可遍历容器内生效；根内递归发现受深度（最多 12 层）与条目预算（每个应用根 5 万条）限制，不跟随符号链接，不进入会话、项目、插件、运行时依赖等高置信保留目录内部。只有整根缓存应用根或分类为建议清理项的目录/文件才生成可勾选目标，删除方式固定为移入废纸篓；会话、项目、记忆、凭据、配置、插件、扩展、运行时依赖（含 `node_modules`、`packages`、`binaries`、`local-models`）、数据库、用户浏览器数据、应用程序包与未识别内容进入“建议保留项”，默认不选中，显式勾选后也只按废纸篓流程清理并复检。每个可清理目标记录 id、用途、风险（`safe`、`regenerable`、`review`、`protected`）、启用状态、默认选中状态与删除方式。
7. **识别与扫描范围由后端裁决。** 前端只提供语义化操作，不暴露分类规则、规则编辑、任意路径输入或用户规则文件；后端只加载仓库内置应用目录与内置启发式分类器。`curated`/`detected` 默认勾选，`candidate` 默认不选，仅在用户勾选并显式确认后参与扫描；确认结果只保存应用 id。`start_scan(appIds)` 只接受本次实时识别到的应用 id，拒绝未知、空选择或本次未识别的应用；清理、执行清理与访达定位同样按当前整盘识别结果重新发现与复检；不引入远程规则、未审核应用数据根、用户规则或动态清理规则。
8. **本地与离线优先。** 不接入遥测、统计、崩溃上报、远程字体、远程脚本或远程图片；生产 CSP 不得放开任意外部网络。

## 仓库与操作约束

- 不修改项目目录之外的文件。
- 修复缺陷时不要修改 README；仅当整体架构，或 README 已描述的功能、行为或约束确实发生变化时，才同步更新 README。
- 不得删除、移动、重命名或清空 `.agents/`；`.agents/skills/project-ui-design/`、`.agents/skills/ui-design/` 与根目录 `skills-lock.json` 必须保留并纳入版本控制。这两个 skill 为项目自有内容，可直接维护；`skills-lock.json` 仅保留上游来源记录，不要用 `skills update` 覆盖本地版本，也不要改为全局或用户目录安装。
- 不把 `node_modules/`、`dist/`、`target/` 或本地配置提交进仓库。
- 提交信息遵循 Conventional Commits，由 Commitlint 校验；不得绕过 Husky 钩子（`pre-commit` 运行 lint-staged，`commit-msg` 运行 Commitlint）。

## 架构边界

- `crates/domain/policy`：路径安全策略（词法规范化、受保护根路径判断），由解析、扫描与清理计划共享。
- `crates/domain/rules`：解析 `config/default-scope.toml` 的应用数据根，展开 `~`/环境变量并经 `policy` 拦截受保护根路径；提供内置启发式分类器（名称语义、结构线索、文件魔数与父路径上下文），把应用数据根内条目分为建议清理项与建议保留项；不合并用户规则。
- `crates/domain/core`：只读发现与扫描引擎（按应用数据根递归分类发现可清理目录与保留项、并行只读遍历、大小与硬链接统计、符号链接不跟随、深度与条目预算、取消、进度、报告与完整树结构）；仅通过只读且线程安全的 `FsPort` 访问文件系统。
- `crates/infrastructure/platform`：平台能力；实现 `FsPort` 的 `LocalFs`、只允许移入废纸篓的 `LocalTrash`（`TrashPort`）与在访达中定位路径的 `LocalReveal`（`RevealPort`）。
- `crates/application/app`：应用服务层（内置范围加载、整盘应用识别、数据根推导与图标提取、统一 `AppError`、`ScanService` / `CleanupService`、本地清理记录 `CleanupHistoryStore`、扫描趋势摘要 `ScanTrendStore`、访达定位路径校验），不依赖 Tauri。
- `crates/application/cleanup`：基于当前报告节点与保留项 id 生成清理计划，按当前应用根与启发式分类重新发现结果复检，执行前再次复检并移入废纸篓；只允许 `trash`。
- `apps/desktop/src-tauri`：薄 IPC 适配层，只做参数校验、DTO 映射与事件转发，不承载业务逻辑。
- `apps/desktop/src`：React 展示层，按分层组织为 `app/`（启动、壳、布局与主题）、`pages/`（页面级视图）、`features/`（`scan`、`cleanup`、`visualization` 业务模块）、`entities/`（共享领域类型）、`shared/`（`api`、`lib`、`ui` 跨层复用），不直接访问文件系统；依赖方向只允许上层依赖下层，`shared` 不依赖业务层。

### 关键契约

- 扫描：`get_app_overview` 只读扫描本地磁盘，返回识别到的应用（`id`、`name`、`iconDataUrl`、`confidence`）；`start_scan(appIds)` 只接受本次识别到的应用 id 并立即返回 `scanId`，后端通过 `scan-progress`、`scan-finished`、`scan-failed` 事件驱动前端，前端只接受当前 `scanId` 的事件。扫描进行中可通过 `get_scan_status(scanId)` 对账状态，事件丢失时用 `get_scan_report(scanId)` 补取报告。命令统一返回 `Result<T, AppError>`（`code` / `message` / `detail`）。
- 清理：`plan_cleanup(scanId, targetIds)` 与 `execute_cleanup(planId)`；计划只保存在后端，执行只接受 plan id，必须经 `crates/application/cleanup` 与 `crates/application/app`，不得把清理逻辑放入其他模块或前端。计划与执行前都按内置应用数据根与启发式分类重新发现并复检，拒绝失效、不在当前报告、不再分类为可清理或路径/符号链接状态已变化的目标。执行成功后向应用配置目录的 `cleanup-history.jsonl` 追加记录（计划 id、完成时间、项数、移入字节数及每项名称/大小/结果/失败原因，不保存路径；写入失败只记日志，不影响已完成的移入结果）。
- 清理记录：`get_cleanup_history()` 只读返回本地记录（按完成时间倒序，跳过损坏行），只追加不修改，不提供删除或修改入口；前端只读展示，不能从记录触发清理。DTO 字段名由 `crates/application/app` 契约测试与 `apps/desktop/src/entities/types.ts` 锁定。
- 扫描趋势：每次已完成且未取消的扫描结束后，后端向应用配置目录的 `scan-trends.jsonl` 追加摘要（时间、总占用、可清理/建议保留字节数与各应用 id 的字节数，不保存路径或文件名；写入失败只记日志，不影响扫描结果）。`get_scan_trends()` 只读返回最近最多 100 条（按时间顺序，跳过损坏行）；扫描趋势只用于只读展示，不提供删除或修改入口，也不能触发清理。DTO 字段名由 `crates/application/app` 契约测试与 `apps/desktop/src/entities/types.ts` 锁定。
- 访达定位：`reveal_scan_node(scanId, nodeId)` 与 `reveal_retained_node(scanId, path)` 分别只接受当前扫描报告的节点 ID 与当前报告保留项树中的显示路径；两者都重新发现可清理目标与保留项，解析真实路径并校验仍位于对应可清理目录或应用数据根内、文件状态未变化后，由 `crates/infrastructure/platform` 执行。前端不传入任意路径，capability 不新增 shell 或文件系统权限。
- 扫描报告：`retained` 保留项展示用途、保留原因、占用与文件数并携带报告内唯一 `id`，在“建议保留项”区域按报告内 ID 显式勾选后进入清理流程（默认不选、只移入废纸篓）；DTO 字段名由 `crates/application/app` 的契约测试锁定，变更 DTO 时同步契约测试与 `apps/desktop/src/entities/types.ts`。

## UI 任务

任何 UI 相关工作开始前，必须阅读 `.agents/skills/ui-design/SKILL.md`（通用 UI 设计原则）与 `.agents/skills/project-ui-design/SKILL.md`（本项目专属约束与令牌），以及 `apps/desktop/src/app/styles/index.css`，遵循两份 skill 的设计原则，使用 Tailwind utility 与该文件主题变量，并运行 `pnpm check`。

## 测试与交付检查

必须同时维护 Rust 单元测试、集成测试（`crates/application/app/tests/`）与前端 Vitest 测试；每次修改后运行全量检查，不得只跑单个测试或跳过失败用例：

```bash
pnpm check
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
```

- `pnpm check` 覆盖类型检查、oxlint、oxfmt 格式检查、Cspell 拼写检查、Vitest 与前端构建；`cargo test --workspace` 覆盖全部 Rust 单元测试与集成测试。
- 新增 Rust 逻辑补单元测试，跨模块流程补集成测试，新增前端状态或格式化逻辑补 Vitest 测试。
- 涉及 Tauri 配置、权限、构建或发布时，追加 `pnpm tauri build --debug`。
- 交付前确认文档描述与实际行为一致，`.agents/` 与 `skills-lock.json` 未被删除。
