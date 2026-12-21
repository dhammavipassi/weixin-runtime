pub mod pelorus_client;
pub mod tools;
pub mod wx_runner;

use bytes::Bytes;
use hyper::header::{ALLOW, CONTENT_TYPE};
use hyper::{HeaderMap, Method, Response, StatusCode};
use serde_json::{json, Value};

use crate::proxy::{full_body, RespBody};
use crate::skill;
use pelorus_client::PelorusClient;
use wx_runner::WxRunner;

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";

pub struct McpState {
    pub wx: WxRunner,
    pub pelorus: PelorusClient,
    pub skill_file: std::path::PathBuf,
    pub files_dir: std::path::PathBuf,
    pub subfolder: String,
    pub token: String,
}

pub async fn handle_mcp_request(
    method: Method,
    headers: &HeaderMap,
    body_bytes: Bytes,
    is_tls: bool,
    state: &McpState,
) -> Response<RespBody> {
    match method {
        Method::GET => Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .header(ALLOW, "POST, DELETE, OPTIONS")
            .header(CONTENT_TYPE, "application/json")
            .body(full_body(
                r#"{"error":"method_not_allowed","message":"Use POST for MCP Streamable HTTP JSON-RPC requests"}"#,
            ))
            .unwrap(),
        Method::DELETE => Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(full_body(Bytes::new()))
            .unwrap(),
        Method::POST => handle_post(headers, body_bytes, is_tls, state).await,
        _ => Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .header(ALLOW, "POST, DELETE, OPTIONS")
            .body(full_body(Bytes::new()))
            .unwrap(),
    }
}

async fn handle_post(
    headers: &HeaderMap,
    body_bytes: Bytes,
    is_tls: bool,
    state: &McpState,
) -> Response<RespBody> {
    let payload: Value = match serde_json::from_slice(&body_bytes) {
        Ok(v) => v,
        Err(err) => {
            let err_body = jsonrpc_error(Value::Null, -32700, format!("Parse error: {err}"));
            return json_response(StatusCode::BAD_REQUEST, &err_body);
        }
    };

    // Support both single JSON-RPC object and JSON-RPC batch array.
    if let Some(batch) = payload.as_array() {
        if batch.is_empty() {
            let err_body = jsonrpc_error(Value::Null, -32600, "Invalid Request: empty batch".into());
            return json_response(StatusCode::BAD_REQUEST, &err_body);
        }
        let mut responses = Vec::new();
        for item in batch {
            if let Some(resp) = handle_jsonrpc_message(item, headers, is_tls, state).await {
                responses.push(resp);
            }
        }
        if responses.is_empty() {
            return Response::builder()
                .status(StatusCode::ACCEPTED)
                .body(full_body(Bytes::new()))
                .unwrap();
        }
        return json_response(StatusCode::OK, &Value::Array(responses));
    }

    match handle_jsonrpc_message(&payload, headers, is_tls, state).await {
        Some(resp) => json_response(StatusCode::OK, &resp),
        None => Response::builder()
            .status(StatusCode::ACCEPTED)
            .body(full_body(Bytes::new()))
            .unwrap(),
    }
}

async fn handle_jsonrpc_message(
    msg: &Value,
    headers: &HeaderMap,
    is_tls: bool,
    state: &McpState,
) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "Invalid Request: expected JSON object".into(),
        ));
    };

    let id = obj.get("id").cloned();
    let is_notification = id.is_none();

    let Some(method) = obj.get("method").and_then(|v| v.as_str()) else {
        return Some(jsonrpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "Invalid Request: missing method".into(),
        ));
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    // Handle notifications (no response required)
    if is_notification {
        match method {
            "notifications/initialized" | "notifications/cancelled" | "notifications/roots/list_changed" => {
                return None;
            }
            _ => return None,
        }
    }

    let req_id = id.unwrap_or(Value::Null);
    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            let chosen = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                DEFAULT_PROTOCOL_VERSION
            };
            Some(jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": chosen,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "weixin-runtime",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Unified WeChat Runtime MCP server. Call get_skill first for the complete usage guide and best practices. Use wx_* tools to query local WeChat history, unread messages, contacts, groups, moments, official account articles, favorites, and attachments; use upload_files / list_files / download_file to transfer files between the agent, /config/files, and WeChat received files; use ui_* tools (Selkies Pelorus) to inspect and operate the live WeChat desktop window."
                }),
            ))
        }
        "ping" => Some(jsonrpc_ok(req_id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(
            req_id,
            json!({ "tools": tools::tool_definitions() }),
        )),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(jsonrpc_error(
                    req_id,
                    -32602,
                    "Invalid params: missing tool name".into(),
                ));
            };
            let tool_args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let result = tools::dispatch_tool(tool_name, &tool_args, headers, is_tls, state).await;
            Some(jsonrpc_ok(req_id, result))
        }
        "resources/list" => Some(jsonrpc_ok(
            req_id,
            json!({
                "resources": [{
                    "uri": "weixin://skill",
                    "name": "weixin-runtime SKILL.md",
                    "description": "Usage guide for WeChat Runtime MCP tools (no secrets included)",
                    "mimeType": "text/markdown"
                }]
            }),
        )),
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            if uri == "weixin://skill" {
                let text = skill::render_skill(
                    &state.skill_file,
                    headers,
                    is_tls,
                    &state.subfolder,
                    &state.token,
                );
                Some(jsonrpc_ok(
                    req_id,
                    json!({
                        "contents": [{
                            "uri": "weixin://skill",
                            "mimeType": "text/markdown",
                            "text": text
                        }]
                    }),
                ))
            } else {
                Some(jsonrpc_error(
                    req_id,
                    -32002,
                    format!("Resource not found: {uri}"),
                ))
            }
        }
        "prompts/list" => Some(jsonrpc_ok(req_id, json!({ "prompts": [] }))),
        _ => Some(jsonrpc_error(
            req_id,
            -32601,
            format!("Method not found: {method}"),
        )),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn json_response(status: StatusCode, body: &Value) -> Response<RespBody> {
    let data = serde_json::to_vec(body).unwrap_or_default();
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json")
        .body(full_body(data))
        .unwrap()
}
