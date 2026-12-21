# WeChat Runtime 用户测试手册 (`USER_TEST.md`)

用于对**已经部署并扫码登录微信的 `weixin-runtime` 实例**执行完整用户测试（重点覆盖 MCP `/mcp` 接口与 [SKILL.md](skills/weixin-runtime/SKILL.md) 中的全部日常操作）。

---

## 前置条件

1. 容器已启动且处于 `healthy` 状态（默认监听 `http://127.0.0.1:3000` 和 `https://127.0.0.1:3001`）。
2. 已在浏览器打开桌面端完成微信扫码登录。
3. 宿主机数据目录位于 `$HOME/.config/weixin-runtime`：
   - 自动生成的强密码：`$HOME/.config/weixin-runtime/token`（权限 `0600`）
   - 互传文件目录：`$HOME/.config/weixin-runtime/files`（对应容器 `/config/files` 及 `/config/Desktop/files`）

```bash
export BASE_URL="http://127.0.0.1:3000"
export HTTPS_URL="https://127.0.0.1:3001"
export TOKEN="$(cat "$HOME/.config/weixin-runtime/token")"
```

> 切勿将 `$TOKEN` 打印到公开日志或提交到仓库。

---

## 测试矩阵

| 编号 | 测试项 | 覆盖接口 / MCP 工具 | 预期结果 |
| --- | --- | --- | --- |
| T1 | `/skill` 公开获取与防泄漏 | `GET /skill`（HTTP & HTTPS） | 无需鉴权 200，返回最新 SKILL.md，正文不含 `$TOKEN` |
| T2 | 鉴权隔离 | `GET /`、`POST /mcp` | `/` 仅接受 Basic Auth（任意用户名 + 密码=TOKEN）；`/mcp` 仅接受 Bearer Token（拒绝无鉴权与 Basic） |
| T3 | MCP 协议握手、自解释与资源读取 | `initialize`、`notifications/initialized`、`ping`、`tools/list`、`get_skill`、`resources/read(weixin://skill)` | 返回 30 个工具（`get_skill` + `upload_files`/`list_files`/`download_file` + 20 `wx_*` + 6 `ui_*`），`get_skill` 与 resource 不含 `$TOKEN` |
| T4 | `wx` 健康检查与密钥覆盖 | `wx_doctor`、`wx_key_list`（必要时 `wx_init`） | 识别运行中微信 PID，`critical_missing == 0`，SQLCipher 在线打开 `session.db OK` |
| T5 | 搜索联系人「安娜」+ 读历史 | `wx_contacts(query="安娜")`、`wx_history(chat=<username>)` | 返回 `display` + `username`，`wx_history` 返回最新聊天记录与 `meta.status="ok"` |
| T6 | 获取全部未读消息 | `wx_unread(limit=100)`、`wx_unread(limit=100, filter=["private","group"])`、`wx_history` | 全部未读可按 `chat_type` 分流；过滤后精准聚焦真人/群聊未读并可拉取正文 |
| T7 | 查看朋友圈 & UI 刷新同步 | `wx_sns_feed`、`wx_sns_feed(user=...)`、`wx_sns_search`、`wx_sns_notifications`、`ui_tool` | 可查本地缓存帖子与通知；点击侧栏「朋友圈」可触发同步刷新 `sns.db`，并用 `ui_window_action(close)` 关闭独立朋友圈窗口 |
| T8 | 群聊成员与统计 | `wx_sessions`、`wx_members`、`wx_stats` | 准确解析群成员（含 `group_nickname` / `display` / `is_owner`）与发言统计 |
| T9 | 公众号文章、收藏、跨会话时间线 | `wx_biz_articles(unread=True)`、`wx_favorites`、`wx_timeline`、`wx_new_messages` | 全部 `isError=false`，结构化字段完整 |
| T10 | 图片附件列表与 Linux V2 说明 | `wx_attachments(chat="安娜")`、`wx_extract_attachment` | `wx_attachments` 正常列出图片附件；V2 `.dat` 在 Linux 下返回清晰提示（需用 `ui_tool(screenshot)` 查看） |
| T11 | 向「文件传输助手」发消息 + DB 回读闭环 | `ui_desktop`、`ui_window_tree`、`ui_tool(click/type/key)`、`wx_history`、`wx_search` | 使用 HiDPI scale 补偿坐标点击会话与输入框，发送后 UI 与 `wx_history` / `wx_search` 双重验证通过 |
| T12 | 文件互传目录与 MCP 上传/下载 | `upload_files`、`list_files`、`download_file`、`$HOME/.config/weixin-runtime/files` | MCP 可上传文本/二进制文件到 `/config/files`（拒绝 `..` 越权），`list_files`/`download_file` 可列举并下载共享目录及 `wechat_received` 文件，宿主机实时可见 |

---

## 一键运行完整 MCP 用户测试脚本

对已部署并登录微信的本地实例执行（只向「文件传输助手」发送 1 条测试消息，对其他联系人仅做只读查询）：

```bash
python3 - <<'PY'
import base64, json, os, time, urllib.error, urllib.request, ssl

BASE = os.environ.get("BASE_URL", "http://127.0.0.1:3000")
HTTPS = os.environ.get("HTTPS_URL", "https://127.0.0.1:3001")
TOKEN = open(os.path.expanduser("~/.config/weixin-runtime/token")).read().strip()
NO_VERIFY = ssl._create_unverified_context()

def http_req(url, method="GET", headers=None, data=None):
    req = urllib.request.Request(url, data=data, headers=headers or {}, method=method)
    ctx = NO_VERIFY if url.startswith("https://") else None
    try:
        with urllib.request.urlopen(req, timeout=120, context=ctx) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", errors="replace")

def mcp(method, params=None, req_id=1, base=BASE):
    payload = {"jsonrpc": "2.0", "method": method}
    if req_id is not None:
        payload["id"] = req_id
    if params is not None:
        payload["params"] = params
    st, raw = http_req(
        f"{base}/mcp",
        method="POST",
        headers={"Authorization": f"Bearer {TOKEN}", "Content-Type": "application/json"},
        data=json.dumps(payload).encode(),
    )
    return st, (json.loads(raw) if raw else None)

def call_tool(name, arguments=None, req_id=1):
    st, r = mcp("tools/call", {"name": name, "arguments": arguments or {}}, req_id)
    assert st == 200, f"{name} HTTP {st}"
    res = r["result"]
    txt = res["content"][0]["text"] if res.get("content") else ""
    return res.get("isError", False), txt

def find_nodes(node, pred, out=None):
    out = [] if out is None else out
    if pred(node):
        out.append(node)
    for c in node.get("children") or []:
        find_nodes(c, pred, out)
    return out

def scaled_center(tree_resp, node, scale):
    rect, root, b = tree_resp["rect"], tree_resp["tree"]["bounds"], node["bounds"]
    cx = (max(b["x"], root["x"]) + min(b["x"] + b["w"], root["x"] + root["w"])) / 2.0
    cy = (max(b["y"], root["y"]) + min(b["y"] + b["h"], root["y"] + root["h"])) / 2.0
    return [int(round(rect["x"] + (cx - root["x"]) * scale)), int(round(rect["y"] + (cy - root["y"]) * scale))]

# T1: /skill
st, skill_body = http_req(f"{BASE}/skill")
assert st == 200 and TOKEN not in skill_body and "/mcp" in skill_body
st_s, skill_https = http_req(f"{HTTPS}/skill")
assert st_s == 200 and TOKEN not in skill_https
print("[PASS] T1 /skill (HTTP & HTTPS, unauthenticated, no token leak)")

# T2: Auth isolation
assert http_req(f"{BASE}/")[0] == 401
assert http_req(f"{BASE}/", headers={"Authorization": "Basic " + base64.b64encode(f"user:{TOKEN}".encode()).decode()})[0] == 200
assert http_req(f"{BASE}/", headers={"Authorization": "Basic " + base64.b64encode(f":{TOKEN}".encode()).decode()})[0] == 200
assert http_req(f"{HTTPS}/", headers={"Authorization": "Basic " + base64.b64encode(f"any:{TOKEN}".encode()).decode()})[0] == 200
assert http_req(f"{BASE}/mcp", method="POST", headers={"Content-Type": "application/json"}, data=b'{"jsonrpc":"2.0","id":1,"method":"ping"}')[0] == 401
assert http_req(f"{BASE}/mcp", method="POST", headers={"Authorization": "Basic " + base64.b64encode(f"any:{TOKEN}".encode()).decode(), "Content-Type": "application/json"}, data=b'{"jsonrpc":"2.0","id":1,"method":"ping"}')[0] == 401
print("[PASS] T2 Auth isolation (Basic any-user on Web, Bearer-only on /mcp)")

# T3: MCP protocol
st, init_r = mcp("initialize", {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "user-test", "version": "1"}}, 1)
assert st == 200 and init_r["result"]["serverInfo"]["name"] == "weixin-runtime"
assert mcp("notifications/initialized", {}, None)[0] == 202
assert mcp("ping", {}, 2, base=HTTPS)[0] == 200
_, tools_r = mcp("tools/list", {}, 3)
assert len(tools_r["result"]["tools"]) == 30
err, sk_txt = call_tool("get_skill", {}, 4)
assert not err and TOKEN not in sk_txt and "upload_files" in sk_txt and "download_file" in sk_txt
_, res_r = mcp("resources/read", {"uri": "weixin://skill"}, 5)
assert TOKEN not in res_r["result"]["contents"][0]["text"]
print("[PASS] T3 MCP lifecycle, 30 tools, get_skill, resources/read")

# T4: wx_doctor + wx_key_list
err, txt = call_tool("wx_doctor", {}, 10)
assert not err, txt
checks = {c["name"]: c["ok"] for c in json.loads(txt)["checks"]}
assert checks.get("WeChat 进程") and checks.get("关键分片密钥") and checks.get("SQLCipher 在线打开"), checks
err, txt = call_tool("wx_key_list", {}, 11)
assert not err and json.loads(txt)["critical_missing"] == 0
print(f"[PASS] T4 wx_doctor & wx_key_list (keys={json.loads(txt)['count']}, critical_missing=0)")

# T5: 搜索联系人「安娜」+ 历史记录
err, txt = call_tool("wx_contacts", {"query": "安娜", "limit": 10}, 12)
assert not err, txt
contacts = json.loads(txt)
assert len(contacts) >= 1 and contacts[0].get("username")
anna_id = contacts[0]["username"]
err, txt = call_tool("wx_history", {"chat": anna_id, "limit": 5}, 13)
assert not err, txt
anna_hist = json.loads(txt)
assert anna_hist["meta"]["status"] == "ok"
print(f"[PASS] T5 contact search '安娜' (matches={len(contacts)}) & history (returned={len(anna_hist['messages'])})")

# T6: 获取全部未读消息（全量 + 真人/群聊过滤）
err, txt_all = call_tool("wx_unread", {"limit": 100}, 14)
assert not err, txt_all
u_all = json.loads(txt_all)
err, txt_human = call_tool("wx_unread", {"limit": 100, "filter": ["private", "group"]}, 15)
assert not err, txt_human
u_human = json.loads(txt_human)
print(f"[PASS] T6 wx_unread (all={u_all.get('total')}, private+group={u_human.get('total')})")

# T7: 朋友圈（本地缓存查询 + 搜索 + 通知）
err, txt = call_tool("wx_sns_feed", {"limit": 20}, 16)
assert not err, txt
posts = json.loads(txt)
if posts:
    author = posts[0]["author"]
    err2, txt2 = call_tool("wx_sns_feed", {"user": author, "limit": 5}, 17)
    assert not err2 and len(json.loads(txt2)) >= 1
err, txt = call_tool("wx_sns_notifications", {"include_read": True, "limit": 10}, 18)
assert not err, txt
print(f"[PASS] T7 Moments sns_feed (cached={len(posts)}) & sns_notifications")

# T8-T10: 群成员、群统计、公众号、收藏、时间线、附件
err, txt = call_tool("wx_sessions", {"limit": 30}, 19)
assert not err
groups = [s for s in json.loads(txt)["sessions"] if s.get("chat_type") == "group"]
if groups:
    gid = groups[0]["username"]
    err_m, txt_m = call_tool("wx_members", {"chat": gid}, 20)
    assert not err_m and len(json.loads(txt_m)) >= 1
    err_s, txt_s = call_tool("wx_stats", {"chat": gid}, 21)
    assert not err_s
for idx, (tn, ta) in enumerate([
    ("wx_biz_articles", {"unread": True, "limit": 10}),
    ("wx_favorites", {"limit": 10}),
    ("wx_timeline", {"limit": 10}),
    ("wx_new_messages", {"limit": 10}),
    ("wx_attachments", {"chat": anna_id, "limit": 5}),
    ("wx_export", {"chat": "文件传输助手", "limit": 5, "format": "markdown"}),
], start=22):
    err, txt = call_tool(tn, ta, idx)
    assert not err, f"{tn} failed: {txt}"
print("[PASS] T8-T10 group members/stats, biz_articles, favorites, timeline, attachments, export")

# T11: 向「文件传输助手」发消息 + UI & wx_history 双重回读
err, txt = call_tool("ui_desktop", {}, 30)
assert not err
wx_wins = [w for w in json.loads(txt)["windows"] if w.get("app_id") == "wechat" and w.get("title") == "微信"]
if not wx_wins:
    call_tool("ui_tool", {"name": "launch", "arguments": {"app": "wechat"}}, 31)
    time.sleep(2.5)
    _, txt = call_tool("ui_desktop", {}, 32)
    wx_wins = [w for w in json.loads(txt)["windows"] if w.get("app_id") == "wechat" and w.get("title") == "微信"]
assert wx_wins, "WeChat window not found"
wid, scale = wx_wins[0]["id"], float(wx_wins[0].get("scale", 1.0))

_, txt = call_tool("ui_window_tree", {"id": wid}, 33)
tr = json.loads(txt)
if not find_nodes(tr["tree"], lambda n: n.get("role") == "label" and n.get("name") == "文件传输助手"):
    item = find_nodes(tr["tree"], lambda n: n.get("role") == "list item" and (n.get("name") or "").startswith("文件传输助手"))[0]
    call_tool("ui_tool", {"name": "click", "arguments": {"at": scaled_center(tr, item, scale)}}, 34)
    time.sleep(0.6)
    _, txt = call_tool("ui_window_tree", {"id": wid}, 35)
    tr = json.loads(txt)
assert find_nodes(tr["tree"], lambda n: n.get("role") == "label" and n.get("name") == "文件传输助手")

inp = find_nodes(tr["tree"], lambda n: n.get("role") == "text" and n.get("name") == "文件传输助手")[0]
assert not (inp.get("value") or inp.get("text") or "").strip(), "输入框已有草稿，停止发送"
call_tool("ui_tool", {"name": "click", "arguments": {"at": scaled_center(tr, inp, scale)}}, 36)
msg = f"weixin-runtime USER_TEST ({time.strftime('%Y-%m-%d %H:%M:%S')})"
call_tool("ui_tool", {"name": "type", "arguments": {"text": msg}}, 37)
time.sleep(0.4)
call_tool("ui_tool", {"name": "key", "arguments": {"keys": "Return"}}, 38)
time.sleep(1.5)

_, txt = call_tool("ui_window_tree", {"id": wid}, 39)
assert find_nodes(json.loads(txt)["tree"], lambda n: n.get("role") == "list item" and msg in (n.get("name") or ""))

_, txt = call_tool("wx_history", {"chat": "文件传输助手", "limit": 5}, 40)
assert any(msg in (m.get("content") or "") for m in json.loads(txt).get("messages", []))
_, txt = call_tool("wx_search", {"keyword": "weixin-runtime USER_TEST", "chats": ["文件传输助手"], "limit": 5}, 41)
assert len(json.loads(txt).get("results", json.loads(txt).get("messages", []))) >= 1
print(f"[PASS] T11 File Transfer Assistant round-trip send & DB read-back: {msg}")
PY
```

---

## 实测记录与经验沉淀（2026-12-21）

针对本机已部署容器 `weixin-runtime`（挂载 `~/.config/weixin-runtime:/config` 与 `~/.config/weixin-runtime/files:/config/files`，已登录微信，Retina `scale=2.0`）：

| 编号 | 结果 | 关键观测 |
| --- | --- | --- |
| T1 `/skill` | PASS | HTTP `:3000` 与 HTTPS `:3001` 均无需鉴权返回 200，无 `TOKEN` 泄漏 |
| T2 鉴权隔离 | PASS | Web Basic Auth 任意用户名（含空）+ 密码=TOKEN 通过；`/mcp` 仅接受 Bearer Token |
| T3 MCP 协议 | PASS | `initialize`、`notifications/initialized` (202)、`ping`、`tools/list` (26)、`resources/read` 全部通过 |
| T4 `wx` 诊断与密钥 | PASS | 免 `sudo` 一次性匹配 **20/20** 数据库密钥，`critical_missing=0`，SQLCipher 在线打开正常 |
| T5 搜索联系人「安娜」 | PASS | `wx_contacts(query="安娜")` 命中 1 条（返回 `display` + `username`）；`wx_history` 返回最新记录（`meta.status="ok"`） |
| T6 全部未读消息 | PASS | `wx_unread(limit=100)` 返回 43 条（含 41 公众号 + 1 折叠 + 1 群聊）；加 `filter=["private","group"]` 精准收敛到 1 条群聊未读 |
| T7 朋友圈 | PASS | 初始 `sns.db` 缓存 2 条；通过 `ui_*` 点击侧栏「朋友圈」后同步至 **12 条（11 位作者）**；`wx_sns_feed(user=...)`、`wx_sns_search`、`wx_sns_notifications` 及 `ui_window_action(close)` 均通过 |
| T8 群聊成员与统计 | PASS | 群成员 13 人（含 `group_nickname` / `display` / `is_owner`）、群统计 94 条消息均正常 |
| T9 公众号 / 收藏 / 时间线 | PASS | `wx_biz_articles(unread=True)` (10)、`wx_favorites` (10)、`wx_timeline`、`wx_new_messages` 全部 `isError=false` |
| T10 图片附件 | PASS | `wx_attachments` 正常列出 4 条图片附件；Linux 微信 4.1 V2 `.dat` 图暂不支持离线解码，已写入 `SKILL.md` 说明改用 `ui_tool(screenshot)` |
| T11 文件传输助手闭环 | PASS | HiDPI 2x 缩放补偿点击 -> 输入 -> `Return` 发送 -> UI 与 `wx_history` / `wx_search` 双重读回一致 |
| T12 文件互传 | PASS | 宿主机 `~/.config/weixin-runtime/files` <-> 容器 `/config/files` <-> `/config/Desktop/files` 双向读写即时同步 |

### 由实测反哺到 `SKILL.md` 的改进项

1. **HiDPI 缩放偏移**：`scale != 1.0` 时需按 `ui_window_tree` 的 `rect`、`root.bounds` 和 `scale` 计算 `click(at)` 物理坐标。
2. **未读消息分流**：默认先用 `filter=["private","group"]` 过滤公众号噪音，再按 `username` 查 `wx_history`。
3. **朋友圈按需同步**：`sns.db` 仅含本地刷过的帖子，可通过 `ui_*` 点击侧栏「朋友圈」触发同步，遇瞬时 WAL 写入竞争等 1–2 秒重试即可。
4. **窗口隐藏恢复**：避免在微信主窗口重复按 `Escape`（会隐藏到托盘）；若隐藏，调用 `ui_tool(name="launch", arguments={"app": "wechat"})` 即可无损恢复主窗口。
5. **`ui_window_action` 动词**：明确为 `close` / `minimize` / `maximize` / `restore`（置前用 `ui_tool(look)`）。
6. **Linux V2 图片限制**：在 `SKILL.md` 标明 Linux 下 V2 `.dat` 暂不支持 `wx_extract_attachment`，需要看图时用 `ui_tool(screenshot)`。
