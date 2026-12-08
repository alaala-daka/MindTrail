# MindTrail MCP 字段与示例

## 字段速查

所有工具要求非空的 `session`、`operation_id`，可选 `quote`、`context`。可选字段缺失时省略。未知字段和 `null` 会被拒绝。客户端展示的实际工具 schema 决定可用参数。旧服务器未公布源码定位字段时，把已知位置简写进受支持的 `summary`、`purpose` 或 `context`。

| 工具 | 专用必填字段 | 专用可选字段 |
| --- | --- | --- |
| `trace_task_start` | `title`、`goal`、`project` | — |
| `trace_workspace` | `workspace_root` | — |
| `trace_intent` | `id`、`title` | `summary`、`path`、`start_line`、`end_line` |
| `trace_api` | `id`、`signature`、`kind` | `capability`、`summary`、`path`、`start_line`、`end_line` |
| `trace_file` | `id`、`path`、`action` | `capability`、`purpose`、`add`、`del`、`start_line`、`end_line` |
| `trace_call` | `from`、`to` | `kind` |
| `trace_done` | `id` | `summary`、`path`、`start_line`、`end_line` |
| `trace_task_done` | — | `summary` |

- `trace_api.kind` 为 `http`、`cli`、`fn`。`trace_file.action` 为 `create`、`modify`、`delete`。`trace_call.kind` 为 `calls`、`imports`，缺省为 `calls`。
- `workspace_root` 填本机项目根目录的绝对路径，最多 4096 个 UTF-8 字节。网关按原文记录，桌面确认后才读取源码。`trace_task_start.project` 仍填项目短名。运行中可补报，已结束的旧任务可在桌面手动绑定。
- `id` 使用任务内稳定且跨节点类型唯一的短标识，避开保留值 `root`、`unassigned`。`capability` 和 `trace_done.id` 引用已声明的能力。`from` 和 `to` 引用已登记的 API 或文件节点。能力缺失或引用写错时，API 或文件会放到“未归属”。确有新事实需要刷新节点时可保留节点 ID 并使用新的 `operation_id`，例如最终实现的签名有变化。提交前核对最终签名和行号。
- 文件增删行数是非负整数，缺省时工作台显示为 0。统计未知且有解读价值时，在 `purpose` 或 `context` 写明未统计。删除文件可报告路径和影响，省略源码行范围。接口移除可在能力、变更文件或仍存在的替代接口的摘要中说明迁移影响。
- 源码位置优先使用工作区相对路径，例如 `src/orders/routes.ts`，范围从 1 开始且包含结束行。仅提供起始行表示单行。AI 解读从选中节点沿已提交的下游关系取证，因此应把关键依赖从入口指向实现。
- 结果以客户端可见的结构化回执和工具错误为准。出现 `operation_conflict` 时核对是否误用旧 `operation_id`。出现 `invalid_reference`、`session_blocked`、`task_closed` 等确定性错误时，停止追加依赖事实。需要恢复时先查清已提交事件和队列状态，再决定如何继续。避免通过改用新操作 ID 反复提交同一事实。

## 新增订单查询接口示例

以下数据展示同一任务的时间线。开工时发送前三条，关键代码变更落地后依次报告文件、API 和调用关系。完成事件中的测试命令、统计和位置都属于该示例场景。复用结构时依据手头代码与实际结果填写。

数组仅用于展示顺序。逐项用 `name` 选择 MCP 工具，将 `arguments` 传给该工具。

```json
[
  {
    "name": "trace_task_start",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/start",
      "project": "order-service",
      "title": "新增订单详情查询",
      "goal": "让订单页按 ID 读取当前用户的订单，覆盖参数非法、订单不可见和正常响应。"
    }
  },
  {
    "name": "trace_workspace",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/workspace",
      "workspace_root": "C:\\开发\\订单 服务"
    }
  },
  {
    "name": "trace_intent",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/intent",
      "id": "cap-order-detail",
      "title": "按 ID 查询自己的订单",
      "summary": "为已登录调用方提供订单详情。验收覆盖有效请求、非法 ID、订单不存在和访问他人订单。"
    }
  },
  {
    "name": "trace_file",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/routing-file",
      "id": "file-order-routes",
      "capability": "cap-order-detail",
      "path": "src/orders/routes.ts",
      "action": "modify",
      "purpose": "在订单路由注册详情入口，校验 ID 并将查询结果映射成 HTTP 响应。",
      "add": 19,
      "del": 0,
      "start_line": 24,
      "end_line": 41
    }
  },
  {
    "name": "trace_api",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/http-api",
      "id": "api-order-detail",
      "capability": "cap-order-detail",
      "kind": "http",
      "signature": "GET /api/orders/:id",
      "summary": "订单页使用已登录身份读取订单。路径参数 id 必须是 UUID。成功返回 200 和 {id, status, totalCents}。无会话返回 401，非法 ID 返回 400，订单不存在或不属于当前用户时均返回 404。此路由为新增，现有订单列表接口契约保持不变。",
      "path": "src/orders/routes.ts",
      "start_line": 24,
      "end_line": 41
    }
  },
  {
    "name": "trace_file",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/service-file",
      "id": "file-order-service",
      "capability": "cap-order-detail",
      "path": "src/orders/service.ts",
      "action": "modify",
      "purpose": "在订单查询服务增加按用户归属过滤的详情查询，并映射详情页需要的字段。",
      "add": 14,
      "del": 0,
      "start_line": 12,
      "end_line": 25
    }
  },
  {
    "name": "trace_api",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/service-api",
      "id": "api-find-owned-order",
      "capability": "cap-order-detail",
      "kind": "fn",
      "signature": "findOwnedOrder(orderId: string, ownerId: string): Promise<OrderDetail | null>",
      "summary": "供订单详情路由调用，按订单 ID 和当前用户 ID 联合查询，只返回详情展示字段。找不到符合两个条件的记录时返回 null，存储错误交给调用方处理。",
      "path": "src/orders/service.ts",
      "start_line": 12,
      "end_line": 25
    }
  },
  {
    "name": "trace_call",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/route-calls-service",
      "from": "api-order-detail",
      "to": "api-find-owned-order",
      "kind": "calls",
      "context": "路由通过会话和 UUID 校验后，将路径参数与会话用户 ID 传给查询函数。"
    }
  },
  {
    "name": "trace_file",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/test-file",
      "id": "file-order-detail-tests",
      "capability": "cap-order-detail",
      "path": "tests/order-detail.test.ts",
      "action": "create",
      "purpose": "覆盖详情入口的响应、身份校验和订单归属处理。"
    }
  },
  {
    "name": "trace_done",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/capability-done",
      "id": "cap-order-detail",
      "summary": "订单详情返回展示字段，并对会话、ID 和归属进行检查。定向测试通过，覆盖 200、400、401 及不存在和跨账号的两类 404。",
      "quote": "Tests  5 passed (5)",
      "context": "命令 npm test -- tests/order-detail.test.ts 的测试结果。"
    }
  },
  {
    "name": "trace_task_done",
    "arguments": {
      "session": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0",
      "operation_id": "7fa6b845-d195-4aa5-9ae1-5b93dcb31ce0/done",
      "summary": "已交付订单详情接口，5 个定向用例通过。全量回归未运行。"
    }
  }
]
```
