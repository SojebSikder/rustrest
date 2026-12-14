//! Template/example native Rustrest plugin. Demonstrates the capabilities
//! most plugins will use: a request hook, a command, a sidebar panel, a right
//! panel, and (via the `ExternalProcess` capability) spawning and driving a persistent
//! external process - the same shape a plugin would use to download and run
//! something LSP-like (e.g. `rust-analyzer`), just with a network-free stand-in
//! so this demo works offline. Build with:
//!
//! ```text
//! rustup target add wasm32-unknown-unknown
//! cargo build --release --target wasm32-unknown-unknown
//! ```
//!
//! then copy both `target/wasm32-unknown-unknown/release/rustrest_plugin_example.wasm`
//! and `plugin.toml` into `<plugins-dir>/example/` (the containing directory
//! name must match the `id` declared in `plugin.toml`, here `"example"`).

use rustrest_plugin_api::{
    AuthContext, AuthResult, CodegenBody, CodegenFormValue, CodegenOptions, CodegenRequest, Plugin,
    Process, ProcessStream, RequestContext, RightPanelAction, RightPanelContext, UiEvent, UiNode,
};

#[derive(Default)]
struct ExamplePlugin {
    clicks: u32,
    echo_process: Option<Process>,
    input_value: String,
    output_log: Vec<String>,
    right_panel_clicks: u32,
}

/// picks the external command this demo spawns and talks to over
/// stdin/stdout. Any program that echoes its stdin back to stdout works; the guest
/// is always wasm32 regardless of host OS, so which one exists is a runtime
/// question answered via `which`, not a `cfg(unix)`/`cfg(windows)` guess.
fn echo_program() -> (String, Vec<String>) {
    if rustrest_plugin_api::process::which("cat").is_some() {
        ("cat".to_string(), Vec::new())
    } else {
        (
            "findstr".to_string(),
            vec!["/R".to_string(), "^".to_string()],
        )
    }
}

impl Plugin for ExamplePlugin {
    fn on_pre_request(&mut self, mut ctx: RequestContext) -> RequestContext {
        rustrest_plugin_api::log(&format!("injecting header into request to {}", ctx.url));
        ctx.headers
            .push(("X-Example-Plugin".to_string(), "1".to_string()));
        ctx
    }

    fn on_command(&mut self, command_id: &str) -> Result<Option<String>, String> {
        match command_id {
            "say-hello" => {
                rustrest_plugin_api::log("say-hello command invoked");
                Ok(Some("Hello from the example plugin!".to_string()))
            }
            other => Err(format!("unknown command: {other}")),
        }
    }

    fn render_panel(&mut self, _panel_id: &str) -> UiNode {
        let mut children = vec![
            UiNode::Label("Example plugin panel".to_string()),
            UiNode::Label(format!("Button clicked {} time(s)", self.clicks)),
            UiNode::Button {
                id: "clicked".to_string(),
                label: "Click me".to_string(),
                primary: false,
            },
        ];

        if self.echo_process.is_some() {
            children.push(UiNode::Row(vec![
                UiNode::TextInput {
                    id: "stdin-input".to_string(),
                    value: self.input_value.clone(),
                    placeholder: "text to echo".to_string(),
                    on_submit: Some("send".to_string()),
                },
                UiNode::Button {
                    id: "send".to_string(),
                    label: "Send".to_string(),
                    primary: true,
                },
                UiNode::Button {
                    id: "kill".to_string(),
                    label: "Stop process".to_string(),
                    primary: false,
                },
            ]));
            children.push(UiNode::List(self.output_log.clone()));
        } else {
            children.push(UiNode::Button {
                id: "spawn".to_string(),
                label: "Spawn echo process".to_string(),
                primary: true,
            });
        }

        UiNode::Column(children)
    }

    fn on_panel_event(&mut self, panel_id: &str, event: UiEvent) -> Option<UiNode> {
        match event {
            UiEvent::Clicked(id) if id == "clicked" => {
                self.clicks += 1;
                Some(self.render_panel(panel_id))
            }
            UiEvent::Clicked(id) if id == "spawn" => {
                let (program, args) = echo_program();
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                match Process::spawn(&program, &args, None, &[]) {
                    Ok(process) => {
                        self.output_log
                            .push(format!("spawned '{program}' (handle {})", process.handle()));
                        self.echo_process = Some(process);
                    }
                    Err(e) => self.output_log.push(format!("spawn failed: {e}")),
                }
                Some(self.render_panel(panel_id))
            }
            UiEvent::Changed(id, value) if id == "stdin-input" => {
                self.input_value = value;
                Some(self.render_panel(panel_id))
            }
            UiEvent::Clicked(id) if id == "send" => {
                if let Some(process) = &self.echo_process {
                    let mut line = self.input_value.clone();
                    line.push('\n');
                    if let Err(e) = process.write(line.as_bytes()) {
                        self.output_log.push(format!("write failed: {e}"));
                    }
                }
                self.input_value.clear();
                Some(self.render_panel(panel_id))
            }
            UiEvent::Clicked(id) if id == "kill" => {
                if let Some(process) = self.echo_process.take()
                    && let Err(e) = process.kill()
                {
                    self.output_log.push(format!("kill failed: {e}"));
                }
                Some(self.render_panel(panel_id))
            }
            _ => None,
        }
    }

    fn on_process_output(&mut self, _handle: u32, stream: ProcessStream, chunk: Vec<u8>) {
        let text = String::from_utf8_lossy(&chunk);
        for line in text.lines() {
            let prefix = match stream {
                ProcessStream::Stdout => "out",
                ProcessStream::Stderr => "err",
            };
            self.output_log.push(format!("[{prefix}] {line}"));
        }
    }

    fn on_process_exit(&mut self, _handle: u32, code: Option<i32>) {
        self.output_log.push(format!("process exited: {code:?}"));
        self.echo_process = None;
    }

    fn render_right_panel(&mut self, _panel_id: &str, ctx: RightPanelContext) -> RightPanelAction {
        RightPanelAction::UpdateUi(self.render_right_panel_tree(&ctx))
    }

    fn on_right_panel_event(
        &mut self,
        _panel_id: &str,
        ctx: RightPanelContext,
        event: UiEvent,
    ) -> RightPanelAction {
        if let UiEvent::Clicked(id) = event
            && id == "right-panel-clicked"
        {
            self.right_panel_clicks += 1;
        }
        RightPanelAction::UpdateUi(self.render_right_panel_tree(&ctx))
    }

    fn generate_code(
        &mut self,
        generator_id: &str,
        request: CodegenRequest,
        options: CodegenOptions,
    ) -> Result<String, String> {
        match generator_id {
            "httpie" => Ok(httpie(&request, &options)),
            other => Err(format!("unknown code generator: {other}")),
        }
    }

    fn apply_auth(&mut self, provider_id: &str, ctx: AuthContext) -> Result<AuthResult, String> {
        match provider_id {
            "header-token" => {
                let token = ctx.field("token").trim();
                if token.is_empty() {
                    return Err("enter a token".to_string());
                }
                let header = match ctx.field("header").trim() {
                    "" => "X-Api-Token",
                    name => name,
                };
                Ok(AuthResult::default().header(header, token))
            }
            other => Err(format!("unknown auth provider: {other}")),
        }
    }
}

/// renders `request` as an HTTPie command line.
fn httpie(request: &CodegenRequest, options: &CodegenOptions) -> String {
    let mut args = vec!["http".to_string()];
    if options.get("verbose").copied().unwrap_or(false) {
        args.push("--verbose".to_string());
    }
    match &request.body {
        CodegenBody::UrlEncoded(_) => args.push("--form".to_string()),
        CodegenBody::FormData(_) => args.push("--multipart".to_string()),
        CodegenBody::Raw(body) => args.push(format!("--raw {}", quote(body))),
        CodegenBody::None | CodegenBody::Binary(_) => {}
    }
    args.push(request.method.clone());
    args.push(quote(&request.url));
    for (name, value) in &request.headers {
        args.push(quote(&format!("{name}:{value}")));
    }
    if !request.cookies.is_empty() {
        let cookies: Vec<String> = request
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        args.push(quote(&format!("Cookie:{}", cookies.join("; "))));
    }
    match &request.body {
        CodegenBody::UrlEncoded(pairs) => {
            for (k, v) in pairs {
                args.push(quote(&format!("{k}={v}")));
            }
        }
        CodegenBody::FormData(parts) => {
            for part in parts {
                args.push(match &part.value {
                    CodegenFormValue::Text(v) => quote(&format!("{}={v}", part.name)),
                    CodegenFormValue::File(path) => quote(&format!("{}@{path}", part.name)),
                });
            }
        }
        CodegenBody::Binary(path) => args.push(format!("< {}", quote(path))),
        CodegenBody::Raw(_) | CodegenBody::None => {}
    }
    args.join(" \\\n  ")
}

/// single-quotes `s` for a POSIX shell.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl ExamplePlugin {
    /// demonstrates `Capability::RightPanel`: a panel docked in the app's
    /// right-hand column (unlike `render_panel`'s sidebar tab), rendered with
    /// ambient access to whatever request/response tab is currently active.
    fn render_right_panel_tree(&self, ctx: &RightPanelContext) -> UiNode {
        let mut children = vec![
            UiNode::Label("Example right panel".to_string()),
            UiNode::Label(format!(
                "Button clicked {} time(s)",
                self.right_panel_clicks
            )),
            UiNode::Button {
                id: "right-panel-clicked".to_string(),
                label: "Click me".to_string(),
                primary: true,
            },
        ];

        if let Some(req) = &ctx.active_request {
            children.push(UiNode::Label(format!("Active: {} {}", req.method, req.url)));
        }
        if let Some(resp) = &ctx.active_response {
            children.push(UiNode::Label(format!("Last response: {}", resp.status)));
        }

        UiNode::Column(children)
    }
}

rustrest_plugin_api::export_plugin!(ExamplePlugin);
