<h1 align="center">
  <img src="assets/readme/hero.svg" width="100%" alt="MindTrail">
</h1>

<p align="center"><strong>让理解跟上 AI 的开发速度。</strong></p>
<p align="center">在一张任务地图上跟进 Coding Agent 的进度，从功能追到接口，从接口找到源码。</p>

<p align="center">
  <a href="https://github.com/alaala-daka/MindTrail/releases">Windows 发行版</a> &nbsp;·&nbsp;
  <a href="#快速开始">快速开始</a> &nbsp;·&nbsp;
  <a href="#第一个任务">示例提示词</a> &nbsp;·&nbsp;
  <a href="sdk/README.md">接入文档</a> &nbsp;·&nbsp;
  <a href="https://github.com/alaala-daka/MindTrail/issues">反馈问题</a>
</p>

https://github.com/user-attachments/assets/b3f926dd-3b38-422c-b937-77271d68144d

<p align="center">
  给个人站加上草稿功能，追踪一次保存请求 &nbsp;·&nbsp;
  <a href="https://github.com/alaala-daka/MindTrail/raw/refs/heads/master/assets/readme/MindTrail-Wide-Natural.mp4">下载原画视频（1440p · 47 秒）</a>
</p>

<p align="center">
  <a href="assets/readme/MindTrail-Tutorial-Wide.mp4"><img src="assets/readme/tutorial-cover.jpg" width="100%" alt="观看 MindTrail 使用教程，从零接入 Codex（73 秒）"></a>
</p>

<p align="center">
  <a href="assets/readme/MindTrail-Tutorial-Wide.mp4"><strong>观看使用教程（73 秒）</strong></a> &nbsp;·&nbsp;
  配置 Skill、连接 MCP、设置模型密钥并启用后台检查
</p>

## MindTrail 想解决的问题

让 Agent 给个人站加上文章搜索，几分钟后你就能搜到文章。可当一篇未发布的草稿出现在结果里，你该从哪个文件查起？

聊天记录里也许有答案，但每次追问都要重新拼起上下文。随着代码越写越多，你越来越难说清一次改动会影响哪些功能。这就是 **理解债**。

MindTrail 通过 MCP 接收 Agent 上报的开发事件，把进度、调用关系和实现位置放在同一张可交互的地图上。开发时可以跟着看，遇到问题也能回到当时的任务，沿着具体的接口和文件往下查。

| 你想知道什么 | 在 MindTrail 中怎么查 |
| --- | --- |
| 文章搜索做到了哪一步？ | 在层级视图中展开任务，查看功能状态以及关联的接口和文件。 |
| 搜索请求经过了哪些模块？ | 切换到调用视图，沿 Agent 上报的调用和导入关系追踪上下游。 |
| 过滤草稿的逻辑写在哪里？ | 选中接口，在「节点解读」中查看事件和实现位置。存在可用的源码引用时，点击路径和行号核对实现。 |

> [!NOTE]
> 地图只展示 Agent 上报的关系。任务标为完成，表示 Agent 已提交完成事件。测试是否通过，请核对实际测试结果。

## 快速开始

**想先看效果？** 在浏览器里回放内置样例。**想跟进自己的项目？** 用 Windows 桌面端连接 Agent。两种方式查看地图和事件都无需配置模型。

### 浏览器演示

安装 Node.js 和 npm（Node.js 20.19+ 的 20.x 版本，或 22.12 及以上版本），在仓库根目录运行：

```sh
npm ci
npm run dev
```

打开 [localhost:1420](http://localhost:1420)，选择左侧的内置样例，点击「从头演示」。试着在「层级视图」里找到一个接口，切换到「调用视图」看谁调用了它，再打开「节点解读」查看对应事件。

### Windows 桌面端

从 [GitHub Releases](https://github.com/alaala-daka/MindTrail/releases) 查看 Windows 11 x64 的 Alpha 版本及安装说明。桌面端需要 Microsoft Edge WebView2 Runtime。当前候选安装包未签名，建议在可回退的环境中试用。

1. **连接客户端。** 在「连接 Agent」中选择正在使用的客户端，点击「连接并打开」。MindTrail 会写入当前用户的 MCP 配置并尝试启动客户端。若客户端已在运行，请按页面提示重新加载配置或重启。
2. **确认工具可用。** 在目标项目中打开客户端的 MCP 页面或执行 `/mcp`，确认当前会话能调用 `mindtrail` 的工具。
3. **发送任务。** 保持桌面端运行，把下面的提示词发给 Agent。打开「真实任务」，确认新任务出现。

## 第一个任务

把第一行换成自己的开发需求，保留后面的上报要求。

```text
为个人站增加文章搜索，按标题和摘要匹配，只返回已发布的文章，并测试草稿不会出现在结果中。

请在开发过程中使用 mindtrail 的 MCP 工具同步进度。
1. 用 trace_task_start 开始任务，用 trace_workspace 上报项目根目录的绝对路径。
2. 用 trace_intent 登记功能，用 trace_api 和 trace_file 关联实际接口和文件变更。
3. 用 trace_call 记录已核实的调用或导入关系，尽量提供实现位置。
4. 每项功能完成后调用 trace_done。最后用 trace_task_done 总结改动、测试结果和未验证项。
```

### 追问一次具体的改动

选中搜索接口，在「节点解读」里提问：

> 草稿在哪一步被过滤？请指出对应文件和判断条件。

首次提问前，在「设置 → 模型」填写 API 地址、模型名称和密钥。核对工作区绝对路径，确认授权范围后再提问。点击回答中的引用，回到事件或源码行核对判断条件。若文件已更新，以当前源码为准。

> [!IMPORTANT]
> 任务事件保存在本机。使用模型问答时，相关事件、提问和授权范围内的源码片段可能发送至配置的模型服务。授权前请核对项目目录和服务地址。

## 接入与排查

<details>
<summary><strong>各客户端的 MCP 配置写在哪里？</strong></summary>

| 客户端 | 默认用户级配置 |
| --- | --- |
| Codex 桌面端、CLI、IDE 扩展 | `%USERPROFILE%\.codex\config.toml` |
| Claude Code CLI | `%USERPROFILE%\.claude.json` |
| DeepSeek Harness | `%USERPROFILE%\.dsh\cordis.patch.yml`，可用 `DSH_HOME` 指定目录。此补丁对共用该目录的配置生效 |
| Oh My Pi (omp) | `%USERPROFILE%\.omp\agent\mcp.json` |
| Cursor | `%USERPROFILE%\.cursor\mcp.json` |
| Gemini CLI | `%USERPROFILE%\.gemini\settings.json` |
| Google Antigravity IDE | `%USERPROFILE%\.gemini\config\mcp_config.json`，与 Antigravity App 和 CLI 共用。连接后在 Manage MCP Servers 中刷新 |
| VS Code (GitHub Copilot，默认配置文件) | `%APPDATA%\Code\User\mcp.json` |
| OpenCode | `%USERPROFILE%\.config\opencode\opencode.json`，已有 `opencode.jsonc` 时沿用该文件 |
| Qoder IDE | `%APPDATA%\Qoder\SharedClientCache\mcp.json` |
| Qoder CLI | `%USERPROFILE%\.qoder\settings.json` |
| Qoder CN IDE / CLI | `%USERPROFILE%\.qoder-cn\mcp.json` / `%USERPROFILE%\.qoder-cn\settings.json` |
| WorkBuddy 桌面端 | `%USERPROFILE%\.workbuddy\mcp.json` |
| WorkBuddy Code IDE / CLI | `%USERPROFILE%\.codebuddy\mcp.json` / `%USERPROFILE%\.codebuddy\.mcp.json` |

连接页面会显示实际写入的路径。如果已有同名但内容不同的条目，请先在客户端核对，也可以用「复制配置」手动处理。

</details>

<details>
<summary><strong>已连接，为什么看不到任务或连线？</strong></summary>

| 现象 | 检查方法 |
| --- | --- |
| 找不到工具 | 新建会话或重启客户端。Qoder CLI 也可以运行 `/mcp reload`。同一客户端的多个进程共享上报队列，切换会话时先关闭占用队列的旧进程。 |
| 「本机自检」通过，但任务列表为空 | 自检只检查连接程序和网关。确认 Agent 实际调用了 `trace_task_start`。`queued` 表示事件进入本地队列，`committed` 表示网关已确认写入。 |
| 有节点，缺少连线 | 确认 Agent 用已有节点的 ID 调用了 `trace_call`，并上报了对应的调用或导入关系。 |

</details>

<details>
<summary><strong>如何通过环境变量配置模型？</strong></summary>

启动前设置 `MINDTRAIL_AI_BASE_URL`、`MINDTRAIL_AI_MODEL` 和 `MINDTRAIL_AI_API_KEY`。桌面端通过 Windows 凭据管理器保存的配置优先于环境变量。

</details>

<details>
<summary><strong>如何迁移 Windows 上的旧版数据？</strong></summary>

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

</details>

## 开发与架构

MindTrail 由本地事件接入程序、桌面网关和工作台组成。一次上报从 Agent 的工具调用开始，经过本地队列写入 SQLite，工作台按事件序号更新任务地图。

| 组件 | 职责 |
| --- | --- |
| **事件接入** | Rust 进程 `mindtrail-producer` 通过 MCP stdio 接收工具调用，也为 TypeScript 和 Python SDK 提供命令行接口。 |
| **网关与存储** | Axum 和 Tokio 驱动的网关监听 `127.0.0.1`，校验 Bearer token 和事件格式，将任务与事件写入 SQLite。 |
| **桌面工作台** | Tauri 2 提供桌面容器与原生接口。React 和 TypeScript 处理状态更新，React Flow 和 Dagre 负责图形渲染与布局。 |
| **节点解读** | Rust 后端结合当前节点、任务事件和授权工作区检索源码，为模型问答提供可回查的上下文。 |

[生产者接入说明](sdk/README.md) · [事件协议 v1](protocol/v1.md) · [本机网关](protocol/local-gateway.md)

<details>
<summary><strong>本地开发与验证命令</strong></summary>

在仓库根目录执行 `npm ci` 后，可使用以下命令。

| 命令 | 用途 |
| --- | --- |
| `npm run dev` | 启动浏览器演示 |
| `npm run tauri dev` | 启动桌面开发环境，需要 Rust、Cargo、MSVC 构建工具及 WebView2 |
| `npm test` | 运行前端测试 |
| `npm run build` | 检查 TypeScript 类型并构建前端 |

前端和 README 共用 [SVG 标志](public/mindtrail.svg)。桌面图标由 Tauri CLI 基于同一份 SVG 生成，存放在 `src-tauri/icons`。

</details>
