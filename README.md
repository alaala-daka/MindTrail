# MindTrail

MindTrail 是面向编码 Agent 的本地任务观测工具。它把 Agent 上报的任务、能力、接口、文件变更和调用关系组织成可交互的任务地图，帮助开发者跟踪进度和回查证据。当前版本为 **0.1.0 Alpha**。

## MindTrail 想解决的问题

编码 Agent 执行任务时，任务意图、文件改动和完成情况往往散落在对话、工具输出和代码差异中。开发者需要来回查阅这些材料，才能判断任务进展到哪一步、某个文件为什么改动，以及 Agent 报告了哪些调用关系。

MindTrail 提供两种视图。**层级视图**按任务和能力组织接口与文件，便于查看工作范围和完成状态。**调用视图**展示已上报的调用与引用关系，便于沿相关节点追查。选中节点后，可以查看关联事件、上报原文（如有）和元信息。

地图的完整性和准确性取决于 Agent 的上报。当前版本记录已提交的事件，尚不自动扫描仓库或核验代码变更。内置样例中的代码差异是随应用提供的演示材料。

## 如何使用当前版本

### 在浏览器中体验内置演示

安装 Node.js 和 npm，在仓库根目录执行以下命令。Node.js 可使用 20.19 及以上的 20.x 版本，或 22.12 及以上版本。

```powershell
npm ci
npm run dev
```

打开 `http://localhost:1420`，从左侧选择一个内置样例。点击“继续播放”或“从头演示”观察节点随事件出现，切换“层级视图”和“调用视图”，也可以选中节点并展开“事实详情”。浏览器模式使用内置样例，无需启动桌面网关或配置 AI 服务。

### 在 Windows 桌面端连接 Coding Agent

桌面安装候选面向 Windows 11 x64，需要预先安装 Microsoft Edge WebView2 Runtime。如果已取得 MindTrail 的 `MindTrail-setup.exe` 候选包，请在可回退的测试环境试用。已有发布记录将该候选包标为未签名，安装、升级和卸载仍待完整验收。

1. 启动 MindTrail，在首页的“连接 Agent”选择客户端，然后点击“连接并打开”。MindTrail 将 `mindtrail` MCP 条目写入当前 Windows 用户的客户端配置，并尝试通过开始菜单或 CLI 打开客户端。界面会显示实际写入的路径。若已有同名但内容不同的条目，请在客户端核对该条目，或使用“复制配置”手动处理。
2. 打开目标项目，在客户端的 MCP 页面或 `/mcp` 中确认 `mindtrail` 工具可用。若旧会话未加载配置，可新建会话或重开客户端。Qoder CLI 可以用 `/mcp reload`。同一客户端的多个进程共享一个上报队列，切换会话时请先关闭占用该队列的旧进程。
3. 保持 MindTrail 运行，并明确要求 Agent 使用 MindTrail 工具上报。用 `trace_task_start` 开始任务，用 `trace_workspace` 上报项目根目录，然后按任务进展上报能力、接口、文件和调用关系，用 `trace_task_done` 结束。
4. 在 MindTrail 的“真实任务”中确认任务出现。`queued` 表示事件已进入本地队列，`committed` 表示网关已确认写入。“本机自检”检查连接程序和本地网关，任务出现在列表中才表示实际完成了上报。

| 客户端 | 默认用户级配置 |
| --- | --- |
| Codex 桌面端、CLI、IDE 扩展 | `%USERPROFILE%\.codex\config.toml` |
| Claude Code CLI | `%USERPROFILE%\.claude.json` |
| Qoder IDE | `%APPDATA%\Qoder\SharedClientCache\mcp.json` |
| Qoder CLI | `%USERPROFILE%\.qoder\settings.json` |
| Qoder CN IDE / CLI | `%USERPROFILE%\.qoder-cn\mcp.json` / `%USERPROFILE%\.qoder-cn\settings.json` |
| WorkBuddy 桌面端 | `%USERPROFILE%\.workbuddy\mcp.json` |
| WorkBuddy Code IDE / CLI | `%USERPROFILE%\.codebuddy\mcp.json` / `%USERPROFILE%\.codebuddy\.mcp.json` |

其他接入方式、工具参数及重试约定见 [生产者接入说明](sdk/README.md)。

### 迁移 Windows 上的旧版数据

如果 MindTrail 提示“发现旧版 MindTrail 数据”，请运行 `mindtrail-producer.exe migrate-state`。该命令将 `%USERPROFILE%\.path-tracker` 中的任务数据库和待提交事件队列迁移到 `%LOCALAPPDATA%\MindTrailData\state`，并将原始数据目录保留在 `%LOCALAPPDATA%\MindTrailData\legacy-backup`。迁移完成前，本地网关会暂停启动。

1. 在“连接帮助”的“本机路径”中记下 `mindtrail-producer.exe` 的完整路径，然后关闭 MindTrail 和 Codex CLI。如果使用 `npm run tauri dev` 启动，请先结束该命令。
2. 在 PowerShell 中运行以下命令，将示例路径替换为实际路径。

   ```powershell
   & 'C:\实际路径\mindtrail-producer.exe' migrate-state
   ```

3. 看到 `MindTrail state is ready.` 后，重新启动 MindTrail，并运行“本机自检”确认本地网关可用。

如果命令返回 `invalid_arguments`，请确认只传入了 `migrate-state`。如果参数正确，当前的 `mindtrail-producer.exe` 可能是尚未支持该子命令的旧构建。从源码开发时，可在仓库根目录编译并运行当前版本。

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --locked --features producer --bin mindtrail-producer --target-dir src-tauri/target/producer-current
if ($LASTEXITCODE -eq 0) {
    & '.\src-tauri\target\producer-current\debug\mindtrail-producer.exe' migrate-state
}
```

### 生成 AI 解读（可选）

在 Windows 桌面应用的工作台左下角打开“设置”，在“模型”中填写 API 地址、模型名称和 API 密钥。配置保存在当前 Windows 用户的凭据管理器中，重新启动应用时自动加载；更改 API 地址时需重新输入密钥。也可以在启动进程前设置 `MINDTRAIL_AI_BASE_URL`、`MINDTRAIL_AI_MODEL` 和 `MINDTRAIL_AI_API_KEY`；已保存的配置优先。API 地址使用 HTTPS，服务须支持非流式 OpenAI 兼容 Chat Completions 和 `json_object` 响应格式。浏览器预览不支持配置或调用模型。

打开真实任务，选中能力或 API 节点并点击“打开解读”。在“AI 解读”中输入本地项目目录的绝对路径，也可写下要了解的问题。点击“准备解读”后，应用会收集关联的 MCP 事件，并按上报的行范围只读打开工作区内的源码。

检查“发送预览”，确认事件和源码片段后点击“发送并生成”。结果中的引用可展开查看具体代码行或定位事件原话。省略工作区路径时，仍可解读已上报的摘要、签名和调用关系。浏览地图和“事实详情”无需配置 AI 服务。

## 技术架构

| 组件 | 技术与职责 |
| --- | --- |
| 桌面工作台 | Tauri 2 提供桌面容器和原生调用接口。React、TypeScript 和 Vite 构建界面，React Flow 和 Dagre 分别负责图形渲染和布局。前端按事件序号将已提交的事件转换为任务状态、节点与连线。 |
| 事件接入 | 独立的 Rust 进程 `mindtrail-producer` 通过 MCP stdio 接收工具调用，也提供供 TypeScript 和 Python SDK 使用的命令行接口。生产者将待提交事件写入本地队列，再通过本机 HTTP 网关提交。 |
| 本机网关与存储 | 桌面端启动基于 Rust、Axum 和 Tokio 的网关。网关监听 `127.0.0.1`，使用 Bearer token 校验 HTTP 请求，按 v1 事件协议校验写入并在 SQLite 中保存任务和事件。桌面界面通过 Tauri 命令读取，提交后接收通知，并按事件序号补读。 |
| AI 解读 | Rust 后端以所选节点及其已提交事件为起点，沿调用关系收集摘要和源码位置，再按需只读打开本地工作区中的行范围。用户确认后，适配器调用配置的模型服务，并校验回答引用属于该次预览。 |

事件格式、写入顺序和重复提交规则见 [v1 事件协议](protocol/v1.md)。
