use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use hyper::HeaderMap;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

use super::McpState;
use crate::skill;

const MAX_UPLOAD_FILE_BYTES: usize = 64 * 1024 * 1024; // 64 MiB per file

/// Return the MCP `tools/list` definitions for all wx (history/DB) + ui (Pelorus) tools.
pub fn tool_definitions() -> Vec<Value> {
    vec![
        // ── Self-documentation & file transfer tools ───────────────────────────
        tool(
            "get_skill",
            "Return the complete WeChat Runtime usage guide (SKILL.md) explaining all wx_*, ui_*, and upload_files tools, HiDPI coordinate handling, unread filters, Moments syncing, and safe messaging workflows (never contains credentials).",
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        ),
        tool(
            "upload_files",
            "Upload one or more files into the container's shared files directory (/config/files, also accessible at /config/Desktop/files and in the browser Files panel) so they can be sent via WeChat.",
            json!({
                "type": "object",
                "required": ["files"],
                "properties": {
                    "files": {
                        "type": "array",
                        "minItems": 1,
                        "description": "Files to write into the container's shared files directory.",
                        "items": {
                            "type": "object",
                            "required": ["filename"],
                            "properties": {
                                "filename": {
                                    "type": "string",
                                    "description": "Relative filename or safe subpath inside the files directory (e.g. 'report.pdf' or 'exports/photo.png'). Absolute paths and '..' are rejected."
                                },
                                "content_base64": {
                                    "type": "string",
                                    "description": "Base64-encoded binary content (recommended for images, PDFs, Office docs, archives, etc.). Mutually exclusive with content_text."
                                },
                                "content_text": {
                                    "type": "string",
                                    "description": "UTF-8 plain text content (convenience alternative to content_base64 for text/markdown/json/code files). Mutually exclusive with content_base64."
                                },
                                "overwrite": {
                                    "type": "boolean",
                                    "description": "Whether to overwrite an existing file with the same name (default true)."
                                }
                            },
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "list_files",
            "List files available for download from either the container's shared files directory (source='files', i.e. /config/files) or WeChat's received files directory (source='wechat_received', i.e. xwechat_files/<wxid>/msg/file). Sorted newest-modified first.",
            json!({
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "enum": ["files", "wechat_received"],
                        "description": "Directory to list: 'files' (/config/files, default) or 'wechat_received' (WeChat auto-downloaded received files under msg/file)."
                    },
                    "subdir": {
                        "type": "string",
                        "description": "Optional relative subdirectory inside the source root (e.g. '2026-12')."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring filter on relative file path."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "Recurse into subdirectories (default true)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum number of files to return (default 100)."
                    }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "download_file",
            "Download a file from the container's shared files directory (source='files') or WeChat's received files directory (source='wechat_received'). Images return native MCP image content in auto mode; text returns UTF-8 text; binary returns base64.",
            json!({
                "type": "object",
                "required": ["filename"],
                "properties": {
                    "filename": {
                        "type": "string",
                        "description": "Relative file path returned by list_files (e.g. 'report.pdf' or '2026-12/invoice.pdf'). Path traversal and symlinks outside the root are rejected."
                    },
                    "source": {
                        "type": "string",
                        "enum": ["files", "wechat_received"],
                        "description": "Directory root: 'files' (/config/files, default) or 'wechat_received' (WeChat received files under msg/file)."
                    },
                    "encoding": {
                        "type": "string",
                        "enum": ["auto", "base64", "text"],
                        "description": "Response encoding: 'auto' (images as MCP image, UTF-8 text as text, binary as base64), 'base64' (always base64), or 'text' (UTF-8 text)."
                    }
                },
                "additionalProperties": false
            }),
        ),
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
    headers: &HeaderMap,
    is_tls: bool,
    state: &McpState,
) -> Value {
    match dispatch_tool_inner(name, args, headers, is_tls, state).await {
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
    headers: &HeaderMap,
    is_tls: bool,
    state: &McpState,
) -> Result<Vec<Value>> {
    let wx = &state.wx;
    let pelorus = &state.pelorus;
    match name {
        "get_skill" => {
            let text = skill::render_skill(
                &state.skill_file,
                headers,
                is_tls,
                &state.subfolder,
                &state.token,
            );
            Ok(vec![json!({
                "type": "text",
                "text": text
            })])
        }
        "upload_files" => {
            let result = handle_upload_files(args, &state.files_dir).await?;
            Ok(text_json(&result))
        }
        "list_files" => {
            let result = handle_list_files(args, &state.files_dir).await?;
            Ok(text_json(&result))
        }
        "download_file" => handle_download_file(args, &state.files_dir).await,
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

// ── File transfer helpers (upload_files / list_files / download_file) ────────

const MAX_DOWNLOAD_FILE_BYTES: usize = 32 * 1024 * 1024; // 32 MiB per MCP download

fn sanitize_relative_path(raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("filename must not be empty");
    }
    if trimmed.contains('\0') {
        bail!("filename must not contain NUL bytes");
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/') {
        bail!("filename must be a relative path (got {raw:?})");
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("invalid path component in filename {raw:?}");
            }
        }
    }
    if clean.as_os_str().is_empty() {
        bail!("filename resolves to empty path: {raw:?}");
    }
    Ok(clean)
}

fn decode_upload_base64(raw: &str) -> Result<Vec<u8>> {
    let trimmed = raw.trim();
    // Strip optional data URI prefix like "data:image/png;base64,..."
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        match rest.find(";base64,") {
            Some(idx) => &rest[idx + ";base64,".len()..],
            None => trimmed,
        }
    } else {
        trimmed
    };
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    BASE64
        .decode(compact.as_bytes())
        .context("Invalid base64 in content_base64")
}

async fn handle_upload_files(args: &Value, files_dir: &Path) -> Result<Value> {
    let Some(items) = args.get("files").and_then(|v| v.as_array()) else {
        bail!("Missing required array parameter `files`");
    };
    if items.is_empty() {
        bail!("`files` array must contain at least one file");
    }

    tokio::fs::create_dir_all(files_dir)
        .await
        .with_context(|| format!("Failed to create files directory {}", files_dir.display()))?;
    let canonical_root = tokio::fs::canonicalize(files_dir)
        .await
        .with_context(|| format!("Failed to canonicalize {}", files_dir.display()))?;

    let mut uploaded = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let filename_raw = item
            .get("filename")
            .and_then(|v| v.as_str())
            .with_context(|| format!("files[{idx}]: missing required string `filename`"))?;
        let rel_path = sanitize_relative_path(filename_raw)
            .with_context(|| format!("files[{idx}]"))?;

        let b64 = item.get("content_base64").and_then(|v| v.as_str());
        let txt = item.get("content_text").and_then(|v| v.as_str());
        let bytes = match (b64, txt) {
            (Some(encoded), None) => decode_upload_base64(encoded)
                .with_context(|| format!("files[{idx}] ({filename_raw})"))?,
            (None, Some(text)) => text.as_bytes().to_vec(),
            (Some(_), Some(_)) => {
                bail!("files[{idx}] ({filename_raw}): provide either content_base64 or content_text, not both")
            }
            (None, None) => {
                bail!("files[{idx}] ({filename_raw}): must provide either content_base64 or content_text")
            }
        };

        if bytes.len() > MAX_UPLOAD_FILE_BYTES {
            bail!(
                "files[{idx}] ({filename_raw}) exceeds max upload size ({} bytes > {} bytes)",
                bytes.len(),
                MAX_UPLOAD_FILE_BYTES
            );
        }

        let overwrite = item
            .get("overwrite")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        let target = canonical_root.join(&rel_path);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await.with_context(|| {
                format!("Failed to create parent directory {}", parent.display())
            })?;
            let canonical_parent = tokio::fs::canonicalize(parent).await?;
            if !canonical_parent.starts_with(&canonical_root) {
                bail!(
                    "files[{idx}] ({filename_raw}): target escapes files directory via symlink"
                );
            }
        }

        if let Ok(meta) = tokio::fs::symlink_metadata(&target).await {
            if meta.file_type().is_symlink() {
                bail!("files[{idx}] ({filename_raw}): refusing to write through symlink");
            }
            if meta.is_dir() {
                bail!("files[{idx}] ({filename_raw}): target path is a directory");
            }
            if !overwrite {
                bail!(
                    "files[{idx}] ({filename_raw}): file already exists and overwrite=false"
                );
            }
        }

        // Write via sibling temp file and rename for atomicity.
        let parent = target.parent().unwrap_or(&canonical_root);
        let tmp = parent.join(format!(".upload-{}.tmp", uuid::Uuid::new_v4()));
        tokio::fs::write(&tmp, &bytes)
            .await
            .with_context(|| format!("Failed to write temp file for {filename_raw}"))?;
        if let Err(err) = tokio::fs::rename(&tmp, &target).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(err)
                .with_context(|| format!("Failed to finalize upload for {filename_raw}"));
        }

        let rel_display = rel_path.to_string_lossy().replace('\\', "/");
        let logical_path = files_dir.join(&rel_path);
        uploaded.push(json!({
            "filename": rel_display,
            "path": logical_path.to_string_lossy(),
            "desktop_path": format!("/config/Desktop/files/{rel_display}"),
            "size": bytes.len(),
        }));
    }

    Ok(json!({
        "files_dir": files_dir.to_string_lossy(),
        "count": uploaded.len(),
        "uploaded": uploaded,
    }))
}

fn resolve_source_root(source: &str, files_dir: &Path) -> Result<PathBuf> {
    match source {
        "files" => Ok(files_dir.to_path_buf()),
        "wechat_received" => resolve_wechat_received_dir(),
        other => bail!("Unsupported source {other:?} (expected 'files' or 'wechat_received')"),
    }
}

fn resolve_wechat_received_dir() -> Result<PathBuf> {
    // 1. Prefer active account from ~/.wx-cli/config.json (db_dir = .../xwechat_files/<wxid>/db_storage).
    let home = std::env::var("HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/config"));

    let wx_cfg = home.join(".wx-cli").join("config.json");
    if let Ok(raw) = std::fs::read_to_string(&wx_cfg) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(db_dir) = v.get("db_dir").and_then(|x| x.as_str()) {
                if let Some(account_dir) = Path::new(db_dir).parent() {
                    let msg_file = account_dir.join("msg").join("file");
                    if msg_file.is_dir() {
                        return Ok(msg_file);
                    }
                }
            }
        }
    }

    // 2. Fallback: scan $HOME/xwechat_files/*/msg/file and $HOME/Documents/xwechat_files/*/msg/file.
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for sub in ["xwechat_files", "Documents/xwechat_files"] {
        let base = home.join(sub);
        if let Ok(entries) = std::fs::read_dir(&base) {
            for entry in entries.flatten() {
                let msg_file = entry.path().join("msg").join("file");
                if msg_file.is_dir() {
                    let mtime = std::fs::metadata(&msg_file)
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    candidates.push((mtime, msg_file));
                }
            }
        }
    }
    candidates.sort_by_key(|(t, _)| *t);
    candidates
        .into_iter()
        .next_back()
        .map(|(_, p)| p)
        .context("WeChat received files directory (xwechat_files/<wxid>/msg/file) not found; ensure WeChat is logged in")
}

async fn handle_list_files(args: &Value, files_dir: &Path) -> Result<Value> {
    let source = opt_str(args, "source").unwrap_or_else(|| "files".to_string());
    let root = resolve_source_root(&source, files_dir)?;
    if source == "files" {
        let _ = tokio::fs::create_dir_all(&root).await;
    }
    let canonical_root = tokio::fs::canonicalize(&root)
        .await
        .with_context(|| format!("Cannot access source directory {}", root.display()))?;

    let scan_root = if let Some(subdir) = opt_str(args, "subdir") {
        let rel = sanitize_relative_path(&subdir)?;
        let candidate = canonical_root.join(&rel);
        let canonical = tokio::fs::canonicalize(&candidate)
            .await
            .with_context(|| format!("Subdirectory not found: {subdir}"))?;
        if !canonical.starts_with(&canonical_root) {
            bail!("Subdirectory escapes root: {subdir}");
        }
        canonical
    } else {
        canonical_root.clone()
    };

    let recursive = opt_bool(args, "recursive").unwrap_or(true);
    let limit = opt_u64(args, "limit").unwrap_or(100) as usize;
    let query_lower = opt_str(args, "query").map(|q| q.to_lowercase());

    let mut entries: Vec<(u64, Value)> = Vec::new();
    let mut stack = vec![scan_root];
    while let Some(dir) = stack.pop() {
        let mut rd = match tokio::fs::read_dir(&dir).await {
            Ok(r) => r,
            Err(_) => continue,
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if recursive {
                    stack.push(path);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let Ok(rel) = path.strip_prefix(&canonical_root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if let Some(ref q) = query_lower {
                if !rel_str.to_lowercase().contains(q) {
                    continue;
                }
            }
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mime = guess_mime_type(&path);
            entries.push((
                modified_unix,
                json!({
                    "filename": rel_str,
                    "size": meta.len(),
                    "mime_type": mime,
                    "modified_unix": modified_unix,
                }),
            ));
        }
    }

    entries.sort_by(|a, b| b.0.cmp(&a.0));
    let total = entries.len();
    let files: Vec<Value> = entries.into_iter().take(limit).map(|(_, v)| v).collect();

    Ok(json!({
        "source": source,
        "root": root.to_string_lossy(),
        "total": total,
        "returned": files.len(),
        "files": files,
    }))
}

async fn handle_download_file(args: &Value, files_dir: &Path) -> Result<Vec<Value>> {
    let filename_raw = req_str(args, "filename")?;
    let rel_path = sanitize_relative_path(&filename_raw)?;
    let source = opt_str(args, "source").unwrap_or_else(|| "files".to_string());
    let encoding = opt_str(args, "encoding").unwrap_or_else(|| "auto".to_string());

    let root = resolve_source_root(&source, files_dir)?;
    let canonical_root = tokio::fs::canonicalize(&root)
        .await
        .with_context(|| format!("Cannot access source directory {}", root.display()))?;

    let target = canonical_root.join(&rel_path);
    let sym_meta = tokio::fs::symlink_metadata(&target)
        .await
        .with_context(|| format!("File not found: {filename_raw}"))?;
    if sym_meta.file_type().is_symlink() {
        bail!("Refusing to read through symlink: {filename_raw}");
    }
    if !sym_meta.is_file() {
        bail!("Target is not a regular file: {filename_raw}");
    }
    let canonical_target = tokio::fs::canonicalize(&target).await?;
    if !canonical_target.starts_with(&canonical_root) {
        bail!("Target escapes root directory: {filename_raw}");
    }

    let size = sym_meta.len() as usize;
    if size > MAX_DOWNLOAD_FILE_BYTES {
        bail!(
            "File {filename_raw} is too large for MCP download ({size} bytes > {} bytes); download it from the host directory ($HOME/.config/weixin-runtime/files) or the browser Files panel instead",
            MAX_DOWNLOAD_FILE_BYTES
        );
    }

    let bytes = tokio::fs::read(&canonical_target)
        .await
        .with_context(|| format!("Failed to read {filename_raw}"))?;
    let rel_display = rel_path.to_string_lossy().replace('\\', "/");
    let mime = guess_mime_type(&canonical_target);

    let effective_mode = match encoding.as_str() {
        "base64" => "base64",
        "text" => "text",
        "auto" => {
            if is_mcp_image_mime(mime) {
                "image"
            } else if is_likely_text(mime, &bytes) {
                "text"
            } else {
                "base64"
            }
        }
        other => bail!("Invalid encoding {other:?} (expected 'auto', 'base64', or 'text')"),
    };

    match effective_mode {
        "image" => {
            let meta = json!({
                "filename": rel_display,
                "source": source,
                "size": bytes.len(),
                "mime_type": mime,
                "encoding": "image",
            });
            let mut out = text_json(&meta);
            out.push(json!({
                "type": "image",
                "data": BASE64.encode(&bytes),
                "mimeType": mime,
            }));
            Ok(out)
        }
        "text" => {
            let text = String::from_utf8(bytes)
                .with_context(|| format!("File {filename_raw} is not valid UTF-8; use encoding='base64'"))?;
            Ok(text_json(&json!({
                "filename": rel_display,
                "source": source,
                "size": text.len(),
                "mime_type": mime,
                "encoding": "text",
                "content_text": text,
            })))
        }
        _ => Ok(text_json(&json!({
            "filename": rel_display,
            "source": source,
            "size": bytes.len(),
            "mime_type": mime,
            "encoding": "base64",
            "content_base64": BASE64.encode(&bytes),
        }))),
    }
}

fn guess_mime_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        Some("txt" | "log") => "text/plain; charset=utf-8",
        Some("md" | "markdown") => "text/markdown; charset=utf-8",
        Some("json") => "application/json",
        Some("yaml" | "yml") => "text/yaml; charset=utf-8",
        Some("csv") => "text/csv; charset=utf-8",
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("xml") => "application/xml",
        Some("zip") => "application/zip",
        Some("tar") => "application/x-tar",
        Some("gz") => "application/gzip",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("ppt") => "application/vnd.ms-powerpoint",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn is_mcp_image_mime(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
}

fn is_likely_text(mime: &str, bytes: &[u8]) -> bool {
    if mime.starts_with("text/") || mime == "application/json" || mime == "application/xml" {
        return std::str::from_utf8(bytes).is_ok();
    }
    if mime == "application/octet-stream" && !bytes.contains(&0) {
        return std::str::from_utf8(bytes).is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_relative_path_rejects_traversal_and_absolute() {
        assert!(sanitize_relative_path("").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert!(sanitize_relative_path("../token").is_err());
        assert!(sanitize_relative_path("a/../../token").is_err());
        assert!(sanitize_relative_path("a\0b.txt").is_err());
        assert_eq!(
            sanitize_relative_path("sub/report.pdf").unwrap(),
            PathBuf::from("sub/report.pdf")
        );
        assert_eq!(
            sanitize_relative_path("./hello.txt").unwrap(),
            PathBuf::from("hello.txt")
        );
    }

    #[test]
    fn decode_upload_base64_handles_whitespace_and_data_uri() {
        assert_eq!(decode_upload_base64("aGVs bG8=\n").unwrap(), b"hello");
        assert_eq!(
            decode_upload_base64("data:text/plain;base64,aGVsbG8=").unwrap(),
            b"hello"
        );
    }
}
