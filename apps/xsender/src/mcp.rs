//! MCP server over stdio. Every catalogue operation an agent may use becomes a
//! tool; calls go to the xsender daemon as `Origin::Agent`, so the approval
//! gate and all safety guards apply.

use anyhow::Result;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use xsender_core::rpc::Reconnecting;
use xsender_core::service::{catalog, OpSpec};

pub const INSTRUCTIONS: &str = "xsender drives a Grbl/grblHAL CNC router. \
Start with `status`. Typical flow: connect -> home -> goto/jog over the stock -> zero (or probe) -> file_load -> job_dry_run -> job_run -> job_status. \
Motion and settings tools wait for a person: the xsender window comes to the front with an Allow box (Allow unlocks after about a second), or the person runs `xsender approve <id>`. \
Before such a call, tell the person to watch the xsender window and click Allow there (it is separate from your own tool prompt). \
If nobody answers within 2 minutes the tool answers APPROVAL_PENDING; then call it again with the same arguments plus `approval_id`. \
job_pause, job_stop, feed_hold, soft_reset and jog_stop never need approval. If one of them answers with an error, the machine was not stopped: tell the person at once to use the emergency button of the machine. Never guess coordinates: read `status` and `job_dry_run` first.";

#[derive(Clone)]
pub struct McpServer {
    /// Links up again by itself after a daemon restart.
    client: Arc<Reconnecting>,
    ops: Arc<Vec<OpSpec>>,
}

impl McpServer {
    pub fn new(client: Reconnecting) -> Self {
        let ops = catalog().into_iter().filter(|o| o.agent_allowed).collect();
        McpServer { client: Arc::new(client), ops: Arc::new(ops) }
    }

    fn tools(&self) -> Vec<Tool> {
        self.ops
            .iter()
            .map(|o| {
                let mut schema = match &o.schema {
                    Value::Object(m) => m.clone(),
                    _ => Map::new(),
                };
                schema.remove("$schema");
                schema.remove("title");
                if !schema.contains_key("type") {
                    schema.insert("type".into(), json!("object"));
                }
                // Every motion tool accepts an approval id for the retry after a person approves.
                if o.risk != xsender_core::safety::Risk::Safe {
                    let props = schema.entry("properties").or_insert_with(|| json!({}));
                    if let Value::Object(p) = props {
                        p.insert(
                            "approval_id".into(),
                            json!({ "type": "integer", "description": "Id from an APPROVAL_PENDING answer, after a person approved it." }),
                        );
                    }
                }
                let risk = match o.risk {
                    xsender_core::safety::Risk::Safe => "",
                    xsender_core::safety::Risk::Motion => " [moves the machine: waits until a person clicks Allow in the xsender window]",
                    xsender_core::safety::Risk::Settings => " [changes firmware settings: waits until a person clicks Allow in the xsender window]",
                };
                Tool::new(o.name, format!("{}{}", o.summary, risk), schema)
            })
            .collect()
    }
}

impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("xsender", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult { tools: self.tools(), ..Default::default() })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        if !self.ops.iter().any(|o| o.name == name) {
            return Ok(CallToolResult::error(vec![ContentBlock::text(format!("unknown tool `{name}`"))]).into());
        }
        let args = request.arguments.map(Value::Object).unwrap_or(json!({}));
        let r = match self.client.call(&name, args).await {
            Ok(v) => CallToolResult::success(vec![ContentBlock::text(serde_json::to_string_pretty(&v).unwrap_or_default())]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]),
        };
        Ok(r.into())
    }
}

pub async fn run(client: Reconnecting) -> Result<()> {
    // Fail at start when no daemon can be reached or started.
    client.client().await?;
    let server = McpServer::new(client);
    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}
