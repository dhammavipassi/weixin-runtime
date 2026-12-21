use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::pelorus_client::PelorusClient;
use super::wx_runner::WxRunner;

/// Return the MCP `tools/list` definitions for all wx (history/DB) + ui (Pelorus) tools.
pub fn tool_definitions() -> Vec<Value> {
    vec![
        // ── wx_* : Local WeChat SQLCipher DB & History tools ───────────────────
        tool(
            "wx_doctor",
            "Check WeChat process, local DB directory, extracted key coverage, SQLCipher online access, and wx-daemon status.",
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_init",
            "Scan running WeChat process memory to extract SQLCipher DB keys and initialize/refresh wx config (hot-reloads wx-daemon if running). Pass force=true to re-scan and merge keys for newly created message shards.",
            json!({
                "type": "object",
                "properties": {
                    "force": {
                        "type": "boolean",
                        "description": "Re-scan memory and merge with existing valid keys (default false)."
                    }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_key_list",
            "List extracted DB keys (redacted previews only, never full secrets) and missing encrypted DB shards.",
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_sessions",
            "List recent WeChat chat sessions with chat_type (private, group, official_account, folded), last message preview, and freshness metadata.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Number of sessions to return (default 20)." },
                    "with_meta": { "type": "boolean", "description": "Include detailed per-shard freshness metadata." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_unread",
            "List WeChat sessions with unread messages. Use filter=[\"private\",\"group\"] to focus on real human chats.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Number of unread sessions to return (default 20)." },
                    "filter": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["all", "private", "group", "official", "folded"]
                        },
                        "description": "Session type filter (e.g. [\"private\", \"group\"])."
                    },
                    "with_meta": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_new_messages",
            "Fetch incremental new messages received since the previous check.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of messages to return (default 200)." },
                    "with_meta": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_history",
            "Read chat message history for a specific contact or group chat (fuzzy matches nickname, remark, group name, or wxid).",
            json!({
                "type": "object",
                "required": ["chat"],
                "properties": {
                    "chat": { "type": "string", "description": "Contact remark/nickname, group name, or wxid." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Number of messages (default 50)." },
                    "offset": { "type": "integer", "minimum": 0, "description": "Pagination offset (prefer 'after' cursor for deep paging)." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "after": { "type": "string", "description": "Cursor: return only messages older than this Unix timestamp or date." },
                    "before": { "type": "string", "description": "Cursor: return only messages newer than this Unix timestamp or date." },
                    "msg_type": { "type": "string", "description": "Filter by message type: text|image|voice|video|card|sticker|location|link|file|appmsg|call|system|revoke or numeric code." },
                    "with_meta": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_search",
            "Search messages by keyword across all chats or specific chats.",
            json!({
                "type": "object",
                "required": ["keyword"],
                "properties": {
                    "keyword": { "type": "string", "description": "Search keyword." },
                    "chats": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of chat names/wxids to restrict search to."
                    },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum results (default 20)." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "msg_type": { "type": "string", "description": "Message type filter." },
                    "with_meta": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_timeline",
            "Cross-chat merged message timeline ordered by time.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Number of messages (default 50)." },
                    "offset": { "type": "integer", "minimum": 0 },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "after": { "type": "string", "description": "Cursor: return only messages older than this timestamp/date." },
                    "msg_type": { "type": "string", "description": "Message type filter." },
                    "with_meta": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_contacts",
            "List or search WeChat contacts by nickname, remark, or wxid.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional name/remark filter." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum contacts (default 50)." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_members",
            "List members of a WeChat group chat, including group nickname, contact display name, wxid, and owner flag.",
            json!({
                "type": "object",
                "required": ["chat"],
                "properties": {
                    "chat": { "type": "string", "description": "Group name or @chatroom id." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_stats",
            "Get chat statistics for a conversation (message counts, top senders, message types, active hours).",
            json!({
                "type": "object",
                "required": ["chat"],
                "properties": {
                    "chat": { "type": "string", "description": "Contact or group name." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_favorites",
            "List or search WeChat favorites.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum entries (default 50)." },
                    "fav_type": {
                        "type": "string",
                        "enum": ["text", "image", "article", "card", "video"],
                        "description": "Filter by favorite type."
                    },
                    "query": { "type": "string", "description": "Keyword search." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_sns_notifications",
            "Read WeChat Moments (朋友圈) interaction notifications (likes and comments).",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum entries (default 50)." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "include_read": { "type": "boolean", "description": "Include already-read notifications (default false)." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_sns_feed",
            "Browse locally cached WeChat Moments (朋友圈) posts.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum posts (default 20)." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "user": { "type": "string", "description": "Filter by author nickname/remark/wxid." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_sns_search",
            "Full-text search locally cached WeChat Moments (朋友圈) posts.",
            json!({
                "type": "object",
                "required": ["keyword"],
                "properties": {
                    "keyword": { "type": "string", "description": "Search keyword." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum posts (default 20)." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "user": { "type": "string", "description": "Filter by author." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_biz_articles",
            "Query locally cached Official Account (公众号) articles pushed to WeChat.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum articles (default 50)." },
                    "account": { "type": "string", "description": "Filter by official account name or gh_* id." },
                    "since": { "type": "string", "description": "Start publish date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End publish date YYYY-MM-DD." },
                    "unread": { "type": "boolean", "description": "Only official accounts with unread messages (latest 1 article each)." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_attachments",
            "List image attachments in a chat, returning opaque attachment_id values for wx_extract_attachment.",
            json!({
                "type": "object",
                "required": ["chat"],
                "properties": {
                    "chat": { "type": "string", "description": "Contact or group name / wxid." },
                    "kind": { "type": "string", "enum": ["image", "img"], "description": "Attachment kind (currently image)." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum items (default 50)." },
                    "offset": { "type": "integer", "minimum": 0 },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_extract_attachment",
            "Decrypt a single image attachment by attachment_id (from wx_attachments) and return both metadata and decoded image content.",
            json!({
                "type": "object",
                "required": ["attachment_id"],
                "properties": {
                    "attachment_id": { "type": "string", "description": "Opaque attachment_id from wx_attachments." },
                    "save_path": { "type": "string", "description": "Optional path inside the container to save the decoded image." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "wx_export",
            "Export chat history for a conversation as markdown, txt, json, or yaml.",
            json!({
                "type": "object",
                "required": ["chat"],
                "properties": {
                    "chat": { "type": "string", "description": "Contact or group name." },
                    "since": { "type": "string", "description": "Start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "End date YYYY-MM-DD." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum messages (default 500)." },
                    "format": { "type": "string", "enum": ["markdown", "txt", "json", "yaml"], "description": "Output format (default markdown)." }
                },
                "additionalProperties": false
            }),
        ),
        // ── ui_* : Selkies Pelorus Desktop Automation tools ────────────────────
        tool(
            "ui_desktop",
            "List desktop windows via Pelorus (GET /api/pelorus/desktop) to find the WeChat window numeric id and state.",
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        ),
        tool(
            "ui_window_tree",
            "Read the AT-SPI accessibility tree of a desktop window (GET /api/pelorus/window/{id}/tree).",
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "integer", "minimum": 0, "description": "Numeric window ID from ui_desktop." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "ui_window_outline",
            "Read a compact outline of a desktop window (GET /api/pelorus/window/{id}/outline).",
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "integer", "minimum": 0, "description": "Numeric window ID from ui_desktop." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "ui_window_action",
            "Execute a window manager verb on a window (POST /api/pelorus/window/{id}/{verb}: close, minimize, maximize, restore). To bring a window to the front, use ui_tool with name=\"look\" and arguments={\"window\": id}.",
            json!({
                "type": "object",
                "required": ["id", "verb"],
                "properties": {
                    "id": { "type": "integer", "minimum": 0, "description": "Numeric window ID from ui_desktop." },
                    "verb": {
                        "type": "string",
                        "enum": ["close", "minimize", "maximize", "restore"],
                        "description": "Window action verb (close, minimize, maximize, restore)."
                    }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "ui_tools",
            "List available Pelorus desktop automation tools and their argument schemas (GET /api/pelorus/tools).",
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        ),
        tool(
            "ui_tool",
            "Invoke a Pelorus desktop tool (POST /api/pelorus/tool), such as look, click, type, key, scroll, or screenshot.",
            json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "Pelorus tool name from ui_tools (e.g. look, click, type, key, screenshot)." },
                    "arguments": { "type": "object", "description": "Tool arguments object." }
                },
                "additionalProperties": false
            }),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

/// Dispatch an MCP `tools/call` invocation and return `{ content: [...], isError: bool }`.
pub async fn dispatch_tool(
    name: &str,
    args: &Value,
    wx: &WxRunner,
    pelorus: &PelorusClient,
) -> Value {
    match dispatch_tool_inner(name, args, wx, pelorus).await {
        Ok(content) => json!({
            "content": content,
            "isError": false
        }),
        Err(err) => json!({
            "content": [{
                "type": "text",
                "text": format!("{err:#}")
            }],
            "isError": true
        }),
    }
}

async fn dispatch_tool_inner(
    name: &str,
    args: &Value,
    wx: &WxRunner,
    pelorus: &PelorusClient,
) -> Result<Vec<Value>> {
    match name {
        "wx_doctor" => {
            let v = wx.run_json(&vec_str(&["doctor", "--json"])).await?;
            Ok(text_json(&v))
        }
        "wx_init" => {
            let mut cmd = vec!["init".to_string()];
            if opt_bool(args, "force").unwrap_or(false) {
                cmd.push("--force".to_string());
            }
            let out = wx.run(&cmd, Some(180)).await?;
            Ok(text_json(&json!({
                "ok": true,
                "stdout": out.stdout,
                "stderr": out.stderr,
            })))
        }
        "wx_key_list" => {
            let v = wx.run_json(&vec_str(&["key", "list", "--json"])).await?;
            Ok(text_json(&v))
        }
        "wx_sessions" => {
            let mut cmd = global_meta_args(args);
            cmd.push("sessions".into());
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_unread" => {
            let mut cmd = global_meta_args(args);
            cmd.push("unread".into());
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            if let Some(filters) = opt_str_list(args, "filter") {
                if !filters.is_empty() {
                    cmd.push("--filter".into());
                    cmd.push(filters.join(","));
                }
            }
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_new_messages" => {
            let mut cmd = global_meta_args(args);
            cmd.push("new-messages".into());
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_history" => {
            let chat = req_str(args, "chat")?;
            let mut cmd = global_meta_args(args);
            cmd.push("history".into());
            cmd.push(chat);
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_u64(&mut cmd, "--offset", opt_u64(args, "offset"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_str(&mut cmd, "--after", opt_str(args, "after"));
            push_opt_str(&mut cmd, "--before", opt_str(args, "before"));
            push_opt_str(&mut cmd, "--type", opt_str(args, "msg_type"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_search" => {
            let keyword = req_str(args, "keyword")?;
            let mut cmd = global_meta_args(args);
            cmd.push("search".into());
            cmd.push(keyword);
            if let Some(chats) = opt_str_list(args, "chats") {
                for c in chats {
                    cmd.push("--in".into());
                    cmd.push(c);
                }
            }
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_str(&mut cmd, "--type", opt_str(args, "msg_type"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_timeline" => {
            let mut cmd = global_meta_args(args);
            cmd.push("timeline".into());
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_u64(&mut cmd, "--offset", opt_u64(args, "offset"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_str(&mut cmd, "--after", opt_str(args, "after"));
            push_opt_str(&mut cmd, "--type", opt_str(args, "msg_type"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_contacts" => {
            let mut cmd = vec!["contacts".to_string()];
            push_opt_str(&mut cmd, "--query", opt_str(args, "query"));
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_members" => {
            let chat = req_str(args, "chat")?;
            let cmd = vec!["members".into(), chat, "--json".into()];
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_stats" => {
            let chat = req_str(args, "chat")?;
            let mut cmd = vec!["stats".into(), chat];
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_favorites" => {
            let mut cmd = vec!["favorites".to_string()];
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--type", opt_str(args, "fav_type"));
            push_opt_str(&mut cmd, "--query", opt_str(args, "query"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_sns_notifications" => {
            let mut cmd = vec!["sns-notifications".to_string()];
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            if opt_bool(args, "include_read").unwrap_or(false) {
                cmd.push("--include-read".into());
            }
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_sns_feed" => {
            let mut cmd = vec!["sns-feed".to_string()];
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_str(&mut cmd, "--user", opt_str(args, "user"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_sns_search" => {
            let keyword = req_str(args, "keyword")?;
            let mut cmd = vec!["sns-search".into(), keyword];
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_str(&mut cmd, "--user", opt_str(args, "user"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_biz_articles" => {
            let mut cmd = vec!["biz-articles".to_string()];
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--account", opt_str(args, "account"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            if opt_bool(args, "unread").unwrap_or(false) {
                cmd.push("--unread".into());
            }
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_attachments" => {
            let chat = req_str(args, "chat")?;
            let mut cmd = vec!["attachments".into(), chat];
            push_opt_str(&mut cmd, "--kind", opt_str(args, "kind"));
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_u64(&mut cmd, "--offset", opt_u64(args, "offset"));
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            cmd.push("--json".into());
            let v = wx.run_json(&cmd).await?;
            Ok(text_json(&v))
        }
        "wx_extract_attachment" => {
            let attachment_id = req_str(args, "attachment_id")?;
            let save_path = opt_str(args, "save_path");
            let (meta, b64, mime) = wx
                .extract_attachment(&attachment_id, save_path.as_deref())
                .await?;
            let mut items = text_json(&meta);
            if mime.starts_with("image/") {
                items.push(json!({
                    "type": "image",
                    "data": b64,
                    "mimeType": mime
                }));
            }
            Ok(items)
        }
        "wx_export" => {
            let chat = req_str(args, "chat")?;
            let mut cmd = vec!["export".into(), chat];
            push_opt_str(&mut cmd, "--since", opt_str(args, "since"));
            push_opt_str(&mut cmd, "--until", opt_str(args, "until"));
            push_opt_u64(&mut cmd, "-n", opt_u64(args, "limit"));
            push_opt_str(&mut cmd, "--format", opt_str(args, "format"));
            let out = wx.run(&cmd, None).await?;
            Ok(vec![json!({
                "type": "text",
                "text": out.stdout
            })])
        }
        // ── ui_* : Selkies Pelorus ─────────────────────────────────────────────
        "ui_desktop" => {
            let v = pelorus.get_desktop().await?;
            Ok(text_json(&v))
        }
        "ui_window_tree" => {
            let id = req_u64(args, "id")?;
            let v = pelorus.get_window_tree(id).await?;
            Ok(text_json(&v))
        }
        "ui_window_outline" => {
            let id = req_u64(args, "id")?;
            let v = pelorus.get_window_outline(id).await?;
            Ok(text_json(&v))
        }
        "ui_window_action" => {
            let id = req_u64(args, "id")?;
            let verb = req_str(args, "verb")?;
            let v = pelorus.window_action(id, &verb).await?;
            Ok(text_json(&v))
        }
        "ui_tools" => {
            let v = pelorus.get_tools().await?;
            Ok(text_json(&v))
        }
        "ui_tool" => {
            let tool_name = req_str(args, "name")?;
            let tool_args = args
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let v = pelorus.call_tool(&tool_name, tool_args).await?;
            Ok(pelorus_tool_to_mcp_content(&v))
        }
        _ => bail!("Unknown tool: {name}"),
    }
}

fn pelorus_tool_to_mcp_content(v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    // If Pelorus returned a base64 screenshot image field, surface it as MCP image content
    // and avoid duplicating a huge raw base64 blob inside the text block.
    if let Some(obj) = v.as_object() {
        let img_b64 = obj
            .get("image")
            .and_then(|x| x.as_str())
            .or_else(|| obj.get("image_base64").and_then(|x| x.as_str()));
        if let Some(data) = img_b64 {
            let mime = obj
                .get("media_type")
                .or_else(|| obj.get("mime_type"))
                .and_then(|x| x.as_str())
                .unwrap_or("image/png");
            let mut stripped = obj.clone();
            stripped.remove("image");
            stripped.remove("image_base64");
            if !stripped.is_empty() {
                out.push(json!({
                    "type": "text",
                    "text": serde_json::to_string_pretty(&Value::Object(stripped)).unwrap_or_default()
                }));
            }
            out.push(json!({
                "type": "image",
                "data": data,
                "mimeType": mime
            }));
            return out;
        }
    }
    text_json(v)
}

fn text_json(v: &Value) -> Vec<Value> {
    vec![json!({
        "type": "text",
        "text": serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
    })]
}

fn vec_str(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn global_meta_args(args: &Value) -> Vec<String> {
    let mut cmd = Vec::new();
    if opt_bool(args, "with_meta").unwrap_or(false) {
        cmd.push("--with-meta".into());
    }
    cmd
}

fn req_str(args: &Value, key: &str) -> Result<String> {
    let val = args
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match val {
        Some(s) => Ok(s.to_string()),
        None => bail!("Missing required string parameter `{key}`"),
    }
}

fn req_u64(args: &Value, key: &str) -> Result<u64> {
    match args.get(key).and_then(|v| v.as_u64()) {
        Some(n) => Ok(n),
        None => bail!("Missing required integer parameter `{key}`"),
    }
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn opt_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(|v| v.as_u64())
}

fn opt_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn opt_str_list(args: &Value, key: &str) -> Option<Vec<String>> {
    args.get(key).and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect()
    })
}

fn push_opt_str(cmd: &mut Vec<String>, flag: &str, val: Option<String>) {
    if let Some(v) = val {
        cmd.push(flag.to_string());
        cmd.push(v);
    }
}

fn push_opt_u64(cmd: &mut Vec<String>, flag: &str, val: Option<u64>) {
    if let Some(v) = val {
        cmd.push(flag.to_string());
        cmd.push(v.to_string());
    }
}
