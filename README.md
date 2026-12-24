<p align="center">
  <img src="public/mindtrail.svg" width="84" height="84" alt="">
</p>
<h1 align="center">MindTrail</h1>
<p align="center"><strong>跟着 Agent 的开发进度，看懂每一次代码改动。</strong></p>
<p align="center">0.1.0 Alpha · Windows 桌面端 · 浏览器演示</p>

MindTrail 是面向 Coding Agent 的本地任务观测工具。它通过 MCP 接收 Agent 上报的事件，把任务、功能、接口和文件组织成一张可交互的任务地图。你可以在开发过程中跟进进度，也可以在任务结束后回查实现依据。

## MindTrail 想解决的问题

让 Agent 给个人站加上文章搜索，几分钟后你可能已经能搜到文章，却说不清搜索入口在哪里、哪些文件参与了查询、草稿为什么也出现在结果里。MindTrail 把这些问题放回具体的开发任务中。

| 你想知道什么 | 在 MindTrail 中怎么查 |
| --- | --- |
| 文章搜索做到了哪一步？ | 在层级视图中展开任务，查看功能状态以及关联的接口和文件。 |
| 搜索请求经过了哪些模块？ | 切换到调用视图，沿 Agent 上报的调用和导入关系追踪上下游。 |
| 过滤草稿的逻辑写在哪里？ | 选中接口，在「节点解读」中查看事件和实现位置。存在可用的源码引用时，点击路径和行号核对实现。 |

**地图的范围取决于 Agent 的上报。** 未上报的调用不会自动出现在图中。任务完成表示 Agent 已提交完成事件，测试结果仍需单独核对。

## 如何使用当前版本

想先看任务地图，可以直接运行浏览器演示。要接收自己项目的事件，请使用 Windows 桌面端。查看任务地图和事件无需配置模型。

### 在浏览器中体验内置演示

安装 Node.js 和 npm，在仓库根目录执行以下命令。Node.js 可使用 20.19 及以上的 20.x 版本，或 22.12 及以上版本。

```powershell
npm ci
npm run dev
```

打开 `http://localhost:1420`，从左侧选择一个内置样例。点击“继续播放”或“从头演示”观察节点随事件出现，切换“层级视图”和“调用视图”，也可以选中节点并展开“节点解读”。浏览器模式使用内置样例，无需启动桌面网关或配置 AI 服务。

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

### 让 Agent 上报第一个任务

以个人站的文章搜索为例，在已连接的 Agent 会话中发送下面的任务。可将第一行替换成自己的开发需求。

```text
为个人站增加文章搜索，按标题和摘要匹配，只返回已发布的文章，并测试草稿不会出现在结果中。

请在开发过程中使用 mindtrail 的 MCP 工具同步进度。
1. 用 trace_task_start 开始任务，用 trace_workspace 上报项目根目录的绝对路径。
2. 用 trace_intent 登记功能，用 trace_api 和 trace_file 关联实际接口和文件变更。
3. 用 trace_call 记录已核实的调用或导入关系，尽量提供实现位置。
4. 每项功能完成后调用 trace_done。最后用 trace_task_done 总结改动、测试结果和未验证项。
```

如果任务列表为空，先检查当前会话能否调用 `trace_task_start`，再检查事件是否已从 `queued` 变为 `committed`。如果已有节点却没有连线，检查 Agent 是否使用已有节点的 ID 调用了 `trace_call`。

### 结合源码追问（可选）

1. 在桌面工作台左下角打开「设置」中的「模型」，填写 API 地址、模型名称和密钥。Windows 凭据管理器保存配置。也可在启动前设置 `MINDTRAIL_AI_BASE_URL`、`MINDTRAIL_AI_MODEL` 和 `MINDTRAIL_AI_API_KEY`，已保存的配置优先。
2. 打开真实任务的「节点解读」，核对 Agent 上报的工作区目录，或手动输入项目绝对路径。确认目录并授权源码后再提问。
3. 选中搜索接口，询问「草稿在哪一步被过滤？请指出对应文件和判断条件」。展开回答中的证据引用，核对事件或源码行。若提示源码已更新，以当前文件为准。

**数据边界**　任务事件保存在本机。使用模型问答时，相关事件、提问和授权范围内的源码片段可能发送至配置的模型服务。授权前请核对项目目录和服务地址。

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

## 技术架构

| 组件 | 技术与职责 |
| --- | --- |
| 桌面工作台 | Tauri 2 提供桌面容器和原生调用接口。React、TypeScript 和 Vite 构建界面，React Flow 和 Dagre 分别负责图形渲染和布局。前端按事件序号将已提交的事件转换为任务状态、节点与连线。 |
| 事件接入 | 独立的 Rust 进程 `mindtrail-producer` 通过 MCP stdio 接收工具调用，也提供供 TypeScript 和 Python SDK 使用的命令行接口。生产者将待提交事件写入本地队列，再通过本机 HTTP 网关提交。 |
| 本机网关与存储 | 桌面端启动基于 Rust、Axum 和 Tokio 的网关。网关监听 `127.0.0.1`，使用 Bearer token 校验 HTTP 请求，按 v1 事件协议校验写入并在 SQLite 中保存任务和事件。桌面界面通过 Tauri 命令读取，提交后接收通知，并按事件序号补读。 |
| 节点解读 | Rust 后端结合任务事件、当前节点和已授权工作区检索相关源码，为模型问答提供上下文。工作台支持回查事件和源码引用。 |

事件格式、写入顺序和重复提交规则见 [v1 事件协议](protocol/v1.md)。

### 本地开发与验证

在仓库根目录执行 `npm ci` 后，可使用以下命令。

| 命令 | 用途 |
| --- | --- |
| `npm run dev` | 启动浏览器演示 |
| `npm run tauri dev` | 启动桌面开发环境，需要 Rust、Cargo、MSVC 构建工具及 WebView2 |
| `npm test` | 运行前端测试 |
| `npm run build` | 检查 TypeScript 类型并构建前端 |

前端和 README 共用 [SVG 标志](public/mindtrail.svg)。桌面图标由 Tauri CLI 基于同一份 SVG 生成，存放在 `src-tauri/icons`。
