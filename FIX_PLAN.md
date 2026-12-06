# Sweep 修复计划

> 依据：2026-12-05 代码审查（`src-tauri/src/*`、`src/renderer/src/*`、内置 Mole CLI）。
> 目标：先出一个可安全发布的 `0.1.1` 热修复包，再用 4–6 周做到 `1.0` 功能闭环。
> 估算为单人节奏，`S ≤ 1 天`、`M 1–3 天`、`L 3–7 天`，可按工作流并行。

---

## 0. 策略与边界

### 0.1 两条线

1. **0.1.1 热修复**：只解决“会伤数据、会误导用户、会卡死”的问题，不做大功能。目标是敢让用户装。
2. **1.0 完整路线**：补齐分析页、设置、历史、更新升级、卸载残留、purge/installer、状态采样与发布工程。

### 0.2 原则

- **安全优先**：所有删除走回收站或 CLI 预览；任何新删除入口必须先过统一路径守卫。
- **先让数据可信**：统计、扫描结果、成功/失败状态必须来自真实结果，不猜、不吞错。
- **不改内置 CLI 是默认选项**：需要新能力时先评估“原生实现”与“给 CLI 加非交互输出”，不轻易改 GPL 代码。
- **每个 Phase 有独立验收门槛**，不靠“看起来能用”。

### 0.3 已确认的 CLI 限制（影响方案）

- `mo purge`、`mo installer`、`mo uninstall` 都是**交互式 TUI**，不能直接当无头命令调用；GUI 要接它们，必须二选一：
  - 原生 Rust 实现同等扫描/清理逻辑；或
  - 给内置 CLI 增加 `--json` + `--yes` 非交互模式（需维护补丁、遵守 GPL）。
- `mo history --json --limit N` 可用，输出 `sessions` / `operations`，适合做历史页。
- 白名单文件：`~/.config/mole/whitelist.txt`（Windows 为 `%USERPROFILE%\.config\mole\whitelist.txt`），可直接由设置页读写。
- 清理只支持 `--system`、`--game-media`、`--gpu-shaders` 等开关，**没有按分类勾选**；UI 不要承诺分类级选择。
- `resources_dir` 支持 `MOLE_RESOURCES` 环境变量（`cli.rs:309`），可用假 CLI 做超时/取消测试。

---

## 1. 0.1.1 热修复（发布阻断，约 6–8 天）

| ID | 问题 | 改动范围 | 规模 | 验收 |
| --- | --- | --- | --- | --- |
| H1 | 路径守卫在 Windows 失效，macOS 只挡根目录 | `src-tauri/src/paths.rs`（新）、`cli.rs`、`commands.rs` | S | 受保护路径及其子路径无法移入回收站；查看不受影响 |
| H2 | 启动项禁用后消失、无法恢复 | `cli.rs`、`state.rs`、`SoftwareScreen.tsx` | M | 禁用后仍显示为关闭；可重新启用；重启后保持 |
| H3 | 软件列表刷新不重扫 | `cli.rs`、`commands.rs` | S | 刷新能反映刚安装/卸载的软件 |
| H4 | 卸载统计失真、Store 应用选中后才报错 | `cli.rs`、`commands.rs`、`SoftwareScreen.tsx` | M | 取消卸载不计入统计；不支持的条目提前禁用 |
| H5 | 更新页把“检测失败”显示成“全部最新” | `cli.rs`、`SoftwareScreen.tsx` | S | 缺 winget/brew、解析失败、无更新三种状态分开显示 |
| H6 | 清理/优化无超时、无输出、错误被吞 | `task.rs`（新）、`cli.rs`、`commands.rs`、`CleanScreen.tsx`、`OptimizeScreen.tsx` | L | 假 CLI 卡住会超时；取消能杀进程树；界面显示输出与结果 |
| H7 | 托盘统计永远停在启动值、macOS 面板位置错误 | `tray.rs`、`TrayPanel.tsx` | S | 每次打开托盘刷新统计；macOS 面板出现在右上 |
| H8 | 多任务并发、任务中退出无确认 | `task.rs`、`tray.rs`、`lib.rs` | S | 同时只能跑一个重任务；退出前确认并优雅取消 |

### H1 路径安全（先做，独立可发）

- 新建 `src-tauri/src/paths.rs`：
  - `strip_verbatim`（从 `cli.rs` 迁入，同时处理 `\\?\UNC\`）。
  - `classify_path(canonical, home, system_root) -> Safe | Protected(reason)`，**纯函数**，便于单测。
  - Windows 用 `Path::starts_with`（按路径组件）判断，禁止裸字符串前缀。
  - macOS 同样按组件前缀判断。
- 受保护集合：
  - Windows：盘根、`%SystemRoot%`、`%ProgramFiles%`、`%ProgramFiles(x86)%`、`%ProgramData%`、用户主目录本身、`%SystemDrive%\Recovery`、`$Recycle.Bin`。
  - macOS：`/`、`/System`、`/Library`、`/usr`、`/bin`、`/sbin`、`/private`、`/etc`、`/var`、`/Applications`（分析页禁止整棵子树；卸载走专用命令）。
- 拆分两个入口：
  - `is_viewable_path`：只校验存在，用于打开/定位。
  - `is_trashable_path`：完整守卫，用于分析页回收、删除。
- 错误返回结构化原因（`protected` / `missing` / `not_found`），前端展示具体原因。
- 必测：
  - Windows `\\?\C:\Windows`、`C:\Windows\System32`、`C:\Users\<user>`、`C:\WindowsOld`。
  - macOS `/System/Library/...`、`/private/etc/...`、`/Applications/Foo.app`。
  - 尾斜杠、大小写、符号链接/junction（canonicalize 后仍应拦截）。
- 验收：在 VM 里对上述路径执行“移到回收站”，全部被拒绝；打开/定位仍可用。

### H2 启动项闭环

- 定义稳定 ID：`registry:<hive>:<name>`、`folder:<path>`，前端所有更新按 ID，不再按名称。
- 备份格式升级为 v2（含 id、name、hive、value、disabled_at），保留对 v1 文件的读取。
- `list_startups`：
  - 读取注册表 Run、启动文件夹；
  - **同时扫描** `%APPDATA%\sweep-desktop\` 下的备份，合并为 `enabled=false`、`source='disabled'`；
  - 已恢复的条目去重。
- 启动文件夹支持：
  - 禁用：移动 `.lnk` 到 `%APPDATA%\sweep-desktop\startup-folder\` 并记录原路径；
  - 启用：移回原路径；原路径被占用时给出明确错误。
- HKLM 写入失败返回 `needs_admin`，前端显示“需要管理员权限”并给出操作指引，不再只弹一个笼统错误。
- 前端：
  - 已禁用项显示为关闭状态，可重新启用；
  - 列表按 ID 更新，避免同名条目互相覆盖；
  - 错误提示区分“需要管理员 / 文件被占用 / 其他”。
- 验收：禁用 → 刷新仍显示且为关；重启后仍在；重新启用后注册表值/文件恢复原样。

### H3 软件列表强制重扫

- `list_apps(cli, force)` 真正使用 `force`：为 true 时追加 `--rescan`。
- 首次进入页面仍走缓存；点击刷新、卸载后刷新走 `--rescan`。
- 刷新时保留旧列表并显示加载状态，不闪空。
- 验收：安装/卸载测试应用后点刷新，列表立即反映。

### H4 卸载语义与统计

- `UninstallApp` 增加 `unsupported_reason`（Store 应用、缺少卸载命令等），前端提前禁用并展示原因。
- 移除“启动卸载器即 `add_uninstalled`”。
- 后端维护 `pending_uninstalls: Mutex<HashSet<String>>`：
  - 启动卸载时加入 pending；
  - 下一次 `software_list` 时，pending 中已消失的条目才计入统计并移出 pending；
  - 用户取消卸载 → 条目仍在 → 不计入。
- 批量卸载：
  - 每个应用单独返回结果；
  - 汇总“已启动 / 失败 / 不支持”；
  - 结束后自动 `--rescan` 一次；
  - 卸载器可能 fork 后立即返回，文案明确写“已启动，完成后请刷新确认”。
- 验收：取消卸载统计不变；成功卸载并刷新后 +1；Store 应用无法被选中；批量失败有明细。

### H5 更新状态可信

- `software_updates` 返回 `{ items, tool: 'winget' | 'brew' | 'missing', error?: string }`。
- 不再用空数组表示失败；前端四态：工具缺失 / 检测失败 / 无更新 / N 个更新。
- winget 解析：
  - 先确认是否有稳定机器可读输出；没有就按表头定位列，而不是固定“两个空格”；
  - 在 `zh-CN` 与 `en-US` 下各跑一次；解析失败保留原始输出到日志并在 UI 提示。
- 本阶段不做升级动作（1.0 Phase C 补），但“全部最新”的假象必须消除。
- 验收：临时把 winget 改名/删 PATH，页面显示“未检测到 winget”，不再显示“全部最新”。

### H6 清理/优化任务基础设施

- 新建 `src-tauri/src/task.rs`：
  - `TaskManager`：同一时间只允许一个重任务（`clean`、`optimize`、`uninstall` 批次）；
  - `TaskId`、`TaskKind`、`TaskStatus`（running / completed / cancelled / timeout / failed）；
  - 取消令牌 + 超时（预览 10 分钟、清理 30 分钟、优化 60 分钟，集中配置）；
  - 广播 `task:state`，前端显示全局任务状态。
- 进程树终止：
  - Windows 使用 Job Object，或至少 `taskkill /T /F /PID`；
  - macOS 让子进程独立进程组，`kill -TERM -<pgid>`，超时后 `-KILL`。
- 结构化结果：`{ ok, status, code, freedBytes, summary, error }`。
- 清理量优先解析 CLI 总结（`Removed: X | Items: N` / `Potential space`），解析不到再用磁盘差值；差值为 0 时不覆盖真实总结。
- 预览：
  - `CleanPreview` 增加 `run_id`；
  - 前端只接受当前 `run_id` 的事件，取消/重扫不会互相覆盖；
  - `partial` 拆成 `scanning` 与 `permission_limited`，权限跳过从输出中检测。
- 清理 UI：
  - 订阅 `clean:output`，提供可展开的实时输出；
  - 扫描阶段可取消；
  - 失败展示结构化错误和最后 N 行输出；
  - 完成后展示释放空间、清理项数、前后可用空间。
- 优化 UI：
  - 执行前确认弹窗，列出将执行的项；
  - 完成后**不关闭**日志，展示总结与“完成”按钮；
  - SFC 自动回答保持默认“跳过”，但在界面明示“已跳过 SFC 扫描”；提示匹配失败时超时退出，不无限等待。
- 退出保护：任务运行中从托盘退出 → 确认弹窗 → 取消任务 → 等待子进程退出再退出应用。
- 测试：
  - 用 `MOLE_RESOURCES` 指向假 CLI（sleep / 输出固定文本 / 提示输入），验证超时、取消、进程树清理、错误回传。
- 验收：假 CLI 卡住 60 秒后超时并提示；取消后无残留进程；并发启动第二个任务被拒绝；清理结果与 CLI 总结一致。

### H7 托盘刷新与位置

- Rust 在显示托盘时发出 `tray:shown`；TrayPanel 监听并重新拉取 `tray.stats()`。
- 清理/卸载/优化完成后广播 `stats:updated`，托盘若可见立即刷新。
- macOS 面板位置改为工作区右上（菜单栏下方），Windows 保持右下。
- 验收：完成一次清理后打开托盘，数字已更新；macOS 面板不再从右下弹出。

### H8 并发与退出

- 统一由 `TaskManager` 拦截：清理、优化、批量卸载不能同时启动。
- 导航栏/按钮显示“另一项任务进行中”，而不是静默失败。
- 托盘“退出”在任务中弹出确认；确认后走 H6 的取消流程。
- 验收：清理中启动优化被拒绝且有提示；退出确认能真正结束子进程。

---

## 2. 1.0 完整路线

### Phase A — 分析页（L，约 4–6 天）

- 前端新增 `src/renderer/src/lib/path.ts`：
  - `buildCrumbs(path, platform)`；
  - 平台分隔符、盘符、根路径统一处理；
  - 单测覆盖 Windows `C:\Users\a` 与 macOS `/Users/a`。
- 后端新增 `app_platform` 命令，前端不再靠 `navigator` 猜。
- 扫描请求加 `scan_id`：快速切换目录时只接受最后一次请求的结果；失败时清空旧结果，避免“面包屑已变、内容还是旧目录”。
- 新增 `analyze_cancel` 与取消令牌；扫描可取消，保留 15 分钟兜底超时。
- 展示 `scan_status`：部分目录无权限时明确提示，而不是静默少数据。
- 大数据：
  - 使用已有 `large_files` 字段做“大文件”视图；
  - 支持名称筛选、大小排序、批量选择、批量移入回收站；
  - 保持单项右键菜单。
- 增加“返回上一级”按钮与键盘操作；多选时显示总大小。
- 验收：macOS 面包屑可逐级点击；快速切换目录不串数据；大文件可批量回收；取消扫描立即停止。

### Phase B — 设置、历史、权限、关于（L，约 6–8 天）

**设置（标题栏齿轮，不新增主导航页）**

- `state.json` 增加 `settings` 与 `version`，带默认值与迁移：
  - 清理选项：`system`、`gameMedia`、`gpuShaders`；
  - 采样频率：1s / 2s / 5s / 关闭；
  - 开机自启；
  - 完成/失败通知；
  - 优化 SFC 策略（跳过/询问）；
  - 语言（先保留 zh，预留 en）；
  - 首次引导完成标记。
- 白名单编辑器：
  - 直接读写 `~/.config/mole/whitelist.txt`；
  - 保留注释与空行；
  - 添加路径时校验绝对路径、去重；
  - 使用 `tauri-plugin-dialog` 选择文件夹。
- 清理页读取设置，只传用户开启的 CLI 开关。

**历史**

- 新命令 `app_history(limit)` 调用 `mo history --json --limit N`，解析 `sessions` / `operations`。
- UI 先放在“设置 → 历史”，列表展示时间、命令、动作计数；展开看操作明细；支持导出 JSON。
- 统计口径：应用统计保留为总览，历史作为明细来源；页面标注“本机记录”，避免两者对不上时误导。

**首次运行与权限**

- 首次启动引导：
  - 检查 CLI 是否存在、版本是否可读；
  - macOS 尝试读取一个 TCC 保护路径（如 `~/Library/Safari/History.db`）判断完全磁盘访问权限；无权限时给步骤说明和打开系统设置的按钮；
  - Windows 检测是否管理员，涉及系统清理/HKLM 启动项时提示“以管理员身份运行”。
- “关于”面板：应用版本、CLI 版本与路径、许可证、打开数据目录、导出诊断。

**系统集成**

- `tauri-plugin-autostart`：开机自启。
- `tauri-plugin-window-state`：记住窗口尺寸/位置。
- `tauri-plugin-notification`：任务完成/失败通知（仅应用隐藏时）。
- `tauri-plugin-log`：应用日志写入数据目录，错误页附“导出诊断”。

### Phase C — 更新升级与卸载残留（M/L，约 5–7 天）

**更新升级**

- 新命令 `software_upgrade(id)`、`software_upgrade_all(ids)`：
  - Windows：`winget upgrade --id <id> --silent --accept-package-agreements --accept-source-agreements --disable-interactivity`；
  - macOS：`brew upgrade <name>`；
  - 流式输出 `software:upgrade`，支持取消与超时；
  - 逐项结果：成功 / 失败 / 需要重启 / 无权限。
- UI：单行“升级”、顶部“全部升级”；确认弹窗列出数量与体积（有则显示）；升级中显示日志；完成后刷新列表。
- 升级命令可能触发 UAC，前端明确提示“可能弹出系统授权窗口”。

**卸载残留（原生实现）**

- macOS：
  - 从 `Info.plist` 读取 bundle id；
  - 候选路径：`~/Library/Application Support/<id|name>`、`~/Library/Caches/<id>`、`~/Library/Preferences/<id>.plist`、`~/Library/Saved Application State/<id>.savedState`、`~/Library/Logs/<name>`、`~/Library/WebKit/<id>`；
  - 先预览、默认不勾选高风险项，用户确认后移入回收站。
- Windows：
  - 文件候选：`%LOCALAPPDATA%\<name|compact|publisher>`、`%APPDATA%\...`、`%PROGRAMDATA%\...`；
  - 注册表候选（高级、默认关闭）：仅 `HKCU|HKLM\Software\<name|publisher>\<name>`、`WOW6432Node` 对应位置，以及 `Uninstall` 下 `DisplayName` 完全匹配的子键；
  - 拒绝 `Classes`、`Policies`、裸 `Microsoft`/`Windows`、非 `Software` 根与含 shell 元字符的键；
  - 删除前必须 `reg export` 备份成功；HKLM 项在非管理员下不可选。
- 所有文件残留删除必须过 H1 的 `is_trashable_path`；注册表项不走回收站，但走独立白名单校验与备份。
- 验收：卸载一个测试应用后能列出并清理其缓存；误匹配可取消；路径守卫生效；备份文件可在应用数据目录的 `registry-backups/` 找到。

### Phase D — purge / installer（L，5–8 天，先做 2 天 R&D）

- **R&D 决策（2 天）**：
  - 方案 A：给内置 CLI 增加 `--json` + `--yes`（读取其现有扫描/选择逻辑，保持行为一致；需要维护补丁并遵守 GPL）。
  - 方案 B：Rust 原生实现（安装包：Downloads 下 14 天以上的 `.msi`，校验 OLE 头；项目产物：在用户配置的根目录下按已知目录名扫描）。
  - 评估维度：实现量、误删风险、与 CLI 行为一致性、后续升级成本。
- 默认建议：**先做 installer（范围小、规则明确），purge 仅做“扫描 + 预览 + 用户勾选”，不做全自动**。
- 硬性要求：
  - 只读扫描、先预览、再回收站；
  - 不跟随符号链接；
  - 根目录必须来自白名单/用户配置，且过路径守卫；
  - 单次扫描有深度与数量上限。
- 若 R&D 结论是风险不可控，1.0 暂缓 purge，仅保留 installer，并在发布说明中写清楚。

### Phase E — 状态与托盘（M，约 3–4 天）

- 采样生命周期：
  - 后端引用计数：状态页可见 + 托盘面板可见时 `acquire`，隐藏时 `release`；
  - 计数归零后延迟 20 秒停止；重新打开立即恢复；
  - 采样频率读取设置。
- GPU：
  - 启动时探测一次 `nvidia-smi`，不存在则不再每 2 秒重试；
  - 不支持时卡片显示“未检测到受支持的 GPU”，不显示 0%；
  - 可选：Windows 用性能计数器补 AMD/Intel，macOS 暂不承诺。
- 进程结束保护：
  - 阻止 PID ≤ 4、System/Idle/csrss/wininit/winlogon/services/lsass/smss 等关键进程；
  - 阻止结束 Sweep 自身及其子进程；
  - 其他进程保留二次确认。
- 展示 `smart_status`（磁盘健康）与 `cpu.per_core_estimated` 说明。
- 托盘：
  - “清洁”改名“清洁屏幕”，与磁盘清理区分；
  - 增加“打开清理”快捷入口（只跳转，不直接执行破坏性操作）。
- 验收：关闭状态页/托盘后采样停止；无 NVIDIA 的机器不再反复起进程；关键进程无法结束。

### Phase F — 发布工程（M/L，约 5–7 天）

- 测试：
  - Rust 单测：`classify_path`、`parse_clean_preview`、winget 表解析、history 解析、大小解析；
  - 前端单测：`path.ts`、`format.ts`、任务状态 reducer；
  - 假 CLI 集成测试：超时、取消、错误、乱码输出；
  - 手工破坏性矩阵在 VM 快照中执行。
- Lint/格式：ESLint + Prettier；CI 跑 `cargo test`、`npm run build`、`npm run lint`。
- macOS 签名/公证：
  - 先做一次 spike：对 `mole`、`status-go`、`analyze-go` 单独 `codesign --options runtime`，再签外层 app；
  - `codesign --verify --deep --strict`、`spctl -a -vv`、`notarytool submit` 全过；
  - 真机冷启动验证，不只看构建成功。
- 资源裁剪：
  - 用 `tauri.windows.conf.json` / `tauri.macos.conf.json` 按平台覆盖 `bundle.resources`，不再双平台 CLI 互相打包；
  - 行星贴图评估压缩（WebP/更小分辨率）。
- CSP：生产 CSP 去掉 `ws:` 与 `http://localhost:*`，仅 devCsp 保留。
- GPL：`THIRD_PARTY_NOTICES.md` 写清 Mole 版本、来源、许可证；安装包内保留 LICENSE；若打补丁则公开对应源码。
- 无障碍：`:focus-visible`、可键盘操作的列表/开关、`aria-pressed`、对比度检查。
- 安装包：Windows NSIS 未签名提示、SmartScreen 说明；macOS 未签名/已签名两条安装路径写入发布说明。

**进展（2026-12-05）**：已完成 Rust 单测（预览解析、ANSI、大小解析、路径守卫、启动项备份、任务摘要）、前端 Vitest（`format.ts`、`path.ts`）、假 CLI 取消测试、CI（`.github/workflows/ci.yml`）、按平台拆分 `bundle.resources`（`tauri.windows.conf.json` / `tauri.macos.conf.json`）、生产 CSP 去除 `ws:` 与 localhost、`THIRD_PARTY_NOTICES.md`、`:focus-visible` 与 `aria-current`/`aria-pressed`、发布与签名说明（`docs/release.md`）。未完成：ESLint/Prettier（当前环境的 config-protection 钩子阻止新增配置）、真机 codesign/notarytool spike、VM 破坏性矩阵、行星贴图压缩。

---

## 3. 测试矩阵（发布前必须全过）

| 场景 | Windows | macOS |
| --- | --- | --- |
| 受保护路径回收（根、子路径、符号链接） | 拒绝 | 拒绝 |
| 启动项禁用 → 重启 → 恢复 | 通过 | 通过（launchd） |
| 软件列表安装/卸载后刷新 | 反映 | 反映 |
| 卸载取消 / 成功 / Store 应用 | 状态正确 | 状态正确 |
| winget/brew 缺失、解析失败、无更新 | 三态正确 | 三态正确 |
| 清理扫描取消 / 执行超时 / 执行取消 | 无残留进程 | 无残留进程 |
| 优化完成日志保留、SFC 提示 | 通过 | 通过 |
| 分析页快速切目录 / 失败回退 | 不串数据 | 不串数据 |
| 面包屑与路径拼接 | 通过 | 通过 |
| 大文件批量回收 | 通过 | 通过 |
| 状态采样按需启停 | 通过 | 通过 |
| 关键进程结束被拒 | 通过 | 通过 |
| 托盘统计刷新 / 位置 | 通过 | 通过 |
| 任务中退出确认 | 通过 | 通过 |
| 非管理员执行系统级操作 | 明确提示 | 明确提示 |
| 无电池 / 无 NVIDIA / 无网络 | 降级正确 | 降级正确 |
| 签名/公证后冷启动 | 通过 | 通过 |

---

## 4. 里程碑与排期（单人估算）

| 里程碑 | 内容 | 工期 | 出口 |
| --- | --- | --- | --- |
| M0 | 安全网 + 签名 spike | 2 天 | 单测框架、假 CLI、签名结论 |
| M1 | 0.1.1 热修复 | 6–8 天 | H1–H8 全过，内部安装包 |
| M2 | 分析页 + 设置/历史/权限 | 10–14 天 | Phase A/B 验收 |
| M3 | 更新升级 + 卸载残留 + 状态/托盘 | 8–11 天 | Phase C/E 验收 |
| M4 | purge/installer R&D 与实现 | 5–8 天 | go/no-go + 可选上线 |
| M5 | 发布工程 | 5–7 天 | RC 包、签名/公证、矩阵全过 |
| M6 | RC soak | 3–5 天 | 无 P0/P1 回归，发布 |

两人并行时，M2/M3 可压缩到 3–4 周；单人约 5–6 周。

---

## 5. 风险、回滚与范围裁剪

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| CLI 输出格式变化 | 预览/更新解析失效 | 固定版本 + fixture 测试 + 解析失败明确报错，不静默返回空 |
| 进程树杀不干净 | 清理/优化残留进程 | Job Object / 进程组 + 超时后强杀 + 测试验证 |
| 误删残留文件 | 用户数据损失 | 只回收站、先预览、高置信匹配、统一路径守卫 |
| 误删注册表键 | 应用配置丢失 | 默认关闭、精确匹配、系统/共享根键黑名单、删除前 `.reg` 备份、HKLM 需管理员 |
| 签名字节 | macOS 无法安装 | 提前 spike，嵌套二进制逐个签，真机冷启动 |
| PowerShell 首次扫描慢 | 用户以为卡死 | 加载进度、超时、可取消、缓存 |
| 安装包过大 | 下载转化低 | 按平台裁剪资源、压缩贴图 |
| 改动 CLI 带来维护负担 | 后续升级困难 | 默认不改；必须改时记录补丁并同步上游 |

**回滚策略：**

- 所有破坏性操作保留“预览 → 确认”两段式。
- 新流程用设置开关控制，出问题可关闭回退旧路径。
- 保留上一版安装包与发布说明；统计/设置写入前做 schema 迁移备份。
- 每个 Phase 单独可发布，0.1.1 不依赖 1.0 的任何新功能。

**1.0 暂缓项（明确不做，避免范围膨胀）：**

- 重复文件查找；
- 定时自动清理（先做手动 + 提醒）；
- 完整中英双语（先预留接口）；
- AMD/Intel GPU 使用率（先保证不空转）；
- 清理分类级勾选（CLI 无此能力）；
- 若手动分发，则应用自更新可只做“检查更新 + 打开下载页”。

---

## 6. 任务板上手顺序

- [x] H1 路径守卫 + 单测（最高优先，独立提交）
- [x] H3 `--rescan` + H5 更新三态（小改动，快速消除误导）
- [x] H2 启动项备份合并与恢复（注册表/启动文件夹均已完成往返测试）
- [x] H4 卸载 pending 统计 + 不支持项前置提示
- [x] H6 任务管理器 + 超时/取消/输出/结果（假 CLI 取消与总结解析已测）
- [x] H7 托盘统计刷新与位置
- [x] H8 并发锁与退出确认
- [ ] 0.1.1 内部构建 + 破坏性矩阵
- [x] Phase A 分析页
- [x] Phase B 设置/历史/权限
- [x] Phase C 升级 + 残留（含注册表残留：高级、默认关闭、删除前备份）
- [x] GitHub Releases 自动更新（签名密钥、`tauri-action` 发布、启动检查与手动检查）
- [x] Phase E 状态/托盘
- [ ] Phase D purge/installer R&D
- [ ] Phase F 发布工程

---

## 7. 待确认的产品决策（不阻塞 0.1.1）

1. **发布渠道**：~~只手动分发，还是接 GitHub Releases + 自动更新？~~ 已实现：`tauri-plugin-updater` + GitHub Releases `latest.json`，启动自动检查、手动检查、签名校验与一键安装；可在设置中关闭自动检查。
2. **语言**：首发只做中文，还是中英双语？决定 Phase B 是否现在抽 i18n。
3. **purge/installer**：接受“原生实现 + 预览勾选”，还是允许给 CLI 打非交互补丁？R&D 后定。
4. **卸载残留**：~~只清缓存/配置目录，还是也做注册表清理（高级、默认关闭）？~~ 已实现：注册表清理为高级选项、默认关闭，只匹配软件名相关键，删除前自动导出 `.reg` 备份。

以上四项在进入对应 Phase 前拍板即可。
