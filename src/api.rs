use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::models::{CommandOutput, PromptItem, RunStatus};

pub const DEFAULT_PORT: u16 = 4777;

#[derive(Debug, Clone, Serialize)]
pub struct PromptSnapshot {
    pub index: usize,
    pub text: String,
    pub status: RunStatus,
    pub last_output: Option<CommandOutput>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeckSnapshot {
    pub file_path: Option<String>,
    pub dirty: bool,
    pub selected_index: Option<usize>,
    pub is_running: bool,
    pub count: usize,
    pub prompts: Vec<PromptSnapshot>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddPromptsBody {
    pub text: Option<String>,
    pub texts: Option<Vec<String>>,
    pub index: Option<usize>,
    pub select: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePromptBody {
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplacePromptsBody {
    pub prompts: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ReorderBody {
    Move { from_index: usize, to_index: usize },
    Order { order: Vec<usize> },
}

#[derive(Debug, Clone, Deserialize)]
pub struct SelectPromptBody {
    pub index: Option<usize>,
}

#[derive(Debug)]
pub enum ApiCommand {
    GetDeck,
    GetPrompts,
    GetPrompt(usize),
    AddPrompts(AddPromptsBody),
    UpdatePrompt(usize, UpdatePromptBody),
    DeletePrompt(usize),
    ReplacePrompts(ReplacePromptsBody),
    ReorderPrompts(ReorderBody),
    SelectPrompt(SelectPromptBody),
}

#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub status: u16,
    pub body: serde_json::Value,
}

impl ApiResponse {
    pub fn ok(body: serde_json::Value) -> Self {
        Self { status: 200, body }
    }

    pub fn created(body: serde_json::Value) -> Self {
        Self { status: 201, body }
    }

    pub fn error(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            body: serde_json::json!({ "error": message.into() }),
        }
    }
}

pub struct ApiEnvelope {
    pub command: ApiCommand,
    pub reply_tx: mpsc::Sender<ApiResponse>,
}

pub fn start_http_server(
    port: u16,
    tx: mpsc::Sender<ApiEnvelope>,
    repaint_ctx: egui::Context,
) -> Result<String, String> {
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).map_err(|e| format!("Failed to bind HTTP API on {addr}: {e}"))?;
    let bound_addr = format!("http://{addr}");

    thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let response = dispatch_http_request(&mut request, &tx, &repaint_ctx);
            let json_bytes = serde_json::to_vec(&response.body)
                .unwrap_or_else(|_| b"{\"error\":\"serialization failure\"}".to_vec());
            let mut http_resp = Response::from_data(json_bytes).with_status_code(StatusCode(response.status));
            if let Ok(header) = Header::from_bytes("Content-Type", "application/json") {
                http_resp.add_header(header);
            }
            let _ = request.respond(http_resp);
        }
    });

    Ok(bound_addr)
}

fn dispatch_http_request(
    request: &mut Request,
    tx: &mpsc::Sender<ApiEnvelope>,
    repaint_ctx: &egui::Context,
) -> ApiResponse {
    let method = request.method().clone();
    let url_path = request.url().split('?').next().unwrap_or("/").to_string();

    if method == Method::Get && url_path == "/health" {
        return ApiResponse::ok(serde_json::json!({
            "status": "ok",
            "version": env!("CARGO_PKG_VERSION"),
        }));
    }

    let mut body = String::new();
    if matches!(method, Method::Post | Method::Put | Method::Patch) {
        if let Err(e) = request.as_reader().read_to_string(&mut body) {
            return ApiResponse::error(400, format!("Failed to read request body: {e}"));
        }
    }

    let cmd = match parse_route(&method, &url_path, &body) {
        Ok(c) => c,
        Err(resp) => return resp,
    };

    let (reply_tx, reply_rx) = mpsc::channel();
    if tx
        .send(ApiEnvelope {
            command: cmd,
            reply_tx,
        })
        .is_err()
    {
        return ApiResponse::error(503, "Prompter UI is shutting down");
    }

    repaint_ctx.request_repaint();

    match reply_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(resp) => resp,
        Err(_) => ApiResponse::error(504, "Timed out waiting for Prompter UI thread"),
    }
}

pub fn parse_route(method: &Method, path: &str, body: &str) -> Result<ApiCommand, ApiResponse> {
    let trimmed = path.trim_end_matches('/');
    let path = if trimmed.is_empty() { "/" } else { trimmed };

    match (method, path) {
        (&Method::Get, "/api/v1/deck") => Ok(ApiCommand::GetDeck),
        (&Method::Get, "/api/v1/prompts") => Ok(ApiCommand::GetPrompts),
        (&Method::Post, "/api/v1/prompts") => {
            let parsed: AddPromptsBody = serde_json::from_str(body)
                .map_err(|e| ApiResponse::error(400, format!("Invalid JSON body: {e}")))?;
            Ok(ApiCommand::AddPrompts(parsed))
        }
        (&Method::Put, "/api/v1/prompts") => {
            let parsed: ReplacePromptsBody = serde_json::from_str(body)
                .map_err(|e| ApiResponse::error(400, format!("Invalid JSON body: {e}")))?;
            Ok(ApiCommand::ReplacePrompts(parsed))
        }
        (&Method::Post, "/api/v1/prompts/reorder") => {
            let parsed: ReorderBody = serde_json::from_str(body)
                .map_err(|e| ApiResponse::error(400, format!("Invalid JSON body: {e}")))?;
            Ok(ApiCommand::ReorderPrompts(parsed))
        }
        (&Method::Post, "/api/v1/deck/select") => {
            let parsed: SelectPromptBody = serde_json::from_str(body)
                .map_err(|e| ApiResponse::error(400, format!("Invalid JSON body: {e}")))?;
            Ok(ApiCommand::SelectPrompt(parsed))
        }
        _ => {
            if let Some(idx_str) = path.strip_prefix("/api/v1/prompts/") {
                let idx = idx_str
                    .parse::<usize>()
                    .map_err(|_| ApiResponse::error(404, format!("Unknown endpoint: {method} {path}")))?;
                return match method {
                    &Method::Get => Ok(ApiCommand::GetPrompt(idx)),
                    &Method::Patch | &Method::Put => {
                        let parsed: UpdatePromptBody = serde_json::from_str(body)
                            .map_err(|e| ApiResponse::error(400, format!("Invalid JSON body: {e}")))?;
                        Ok(ApiCommand::UpdatePrompt(idx, parsed))
                    }
                    &Method::Delete => Ok(ApiCommand::DeletePrompt(idx)),
                    _ => Err(ApiResponse::error(405, format!("Method {method} not allowed"))),
                };
            }
            Err(ApiResponse::error(404, format!("Unknown endpoint: {method} {path}")))
        }
    }
}

pub fn build_deck_snapshot(
    file_path: Option<&std::path::Path>,
    dirty: bool,
    selected_index: Option<usize>,
    is_running: bool,
    prompts: &[PromptItem],
) -> DeckSnapshot {
    DeckSnapshot {
        file_path: file_path.map(|p| p.display().to_string()),
        dirty,
        selected_index,
        is_running,
        count: prompts.len(),
        prompts: prompts
            .iter()
            .enumerate()
            .map(|(index, item)| PromptSnapshot {
                index,
                text: item.text.clone(),
                status: item.status,
                last_output: item.last_output.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_routes_work() {
        assert!(matches!(
            parse_route(&Method::Get, "/api/v1/deck", ""),
            Ok(ApiCommand::GetDeck)
        ));
        assert!(matches!(
            parse_route(&Method::Get, "/api/v1/prompts/2", ""),
            Ok(ApiCommand::GetPrompt(2))
        ));
        assert!(matches!(
            parse_route(&Method::Post, "/api/v1/prompts", r#"{"text":"hi"}"#),
            Ok(ApiCommand::AddPrompts(_))
        ));
        assert!(matches!(
            parse_route(&Method::Patch, "/api/v1/prompts/0", r#"{"text":"updated"}"#),
            Ok(ApiCommand::UpdatePrompt(0, _))
        ));
        assert!(matches!(
            parse_route(&Method::Delete, "/api/v1/prompts/1", ""),
            Ok(ApiCommand::DeletePrompt(1))
        ));
        assert!(matches!(
            parse_route(&Method::Post, "/api/v1/prompts/reorder", r#"{"from_index":0,"to_index":1}"#),
            Ok(ApiCommand::ReorderPrompts(ReorderBody::Move { from_index: 0, to_index: 1 }))
        ));
        assert!(matches!(
            parse_route(&Method::Post, "/api/v1/prompts/reorder", r#"{"order":[1,0]}"#),
            Ok(ApiCommand::ReorderPrompts(ReorderBody::Order { .. }))
        ));
    }

    #[test]
    fn parse_invalid_route_returns_404() {
        let err = parse_route(&Method::Get, "/api/v1/unknown", "").unwrap_err();
        assert_eq!(err.status, 404);
    }
}
