use super::{McpServer, RpcError, RpcResult};
use bandito_core::model::Topic;
use serde_json::{json, Map, Value};

struct Tool {
    name: &'static str,
    description: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "list_topics",
        description: "List the topics visible to this connection.",
        required: &[],
        optional: &[],
    },
    Tool {
        name: "read_topic",
        description: "Read the summary, notes and tasks in one topic.",
        required: &["topic_id"],
        optional: &[],
    },
    Tool {
        name: "search_memory",
        description: "Search visible notes and return matching snippets.",
        required: &["query"],
        optional: &[],
    },
    Tool {
        name: "add_note",
        description: "Save a note to a topic. The default source is mcp.",
        required: &["topic_id", "title", "body"],
        optional: &["source"],
    },
    Tool {
        name: "add_task",
        description: "Add an open task to a topic.",
        required: &["topic_id", "text"],
        optional: &[],
    },
    Tool {
        name: "toggle_task",
        description: "Toggle a task's completion in its topic.",
        required: &["topic_id", "task_id"],
        optional: &[],
    },
    Tool {
        name: "list_allowed_secrets",
        description: "List only credentials explicitly shared with connected agents.",
        required: &[],
        optional: &[],
    },
    Tool {
        name: "get_allowed_secret",
        description: "Read one explicitly shared credential by ID or unique title.",
        required: &["id_or_title"],
        optional: &[],
    },
];

pub(super) fn definitions() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            let properties: Map<_, _> = tool
                .required
                .iter()
                .chain(tool.optional)
                .map(|&key| (key.to_owned(), json!({ "type": "string" })))
                .collect();
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": tool.required,
                    "additionalProperties": false
                }
            })
        })
        .collect()
}

impl Tool {
    fn validate(&self, args: &Map<String, Value>) -> Result<(), RpcError> {
        for key in self.required {
            if !args.contains_key(*key) {
                return Err(RpcError::params(&format!("Missing argument: {key}")));
            }
        }
        for (key, value) in args {
            if !(self.required.contains(&key.as_str()) || self.optional.contains(&key.as_str()))
                || !value.is_string()
            {
                return Err(RpcError::params(&format!("Invalid argument: {key}")));
            }
            if matches!(key.as_str(), "topic_id" | "task_id") {
                let id = value.as_str().unwrap();
                if id.is_empty() || matches!(id, "." | "..") || id.contains(['/', '\\', ':', '\0'])
                {
                    return Err(RpcError::params("Expected a single identifier"));
                }
            }
        }
        Ok(())
    }
}

fn vault_error(_: anyhow::Error) -> RpcError {
    // Vault errors may contain filesystem paths or content outside the caller's scope.
    RpcError(-32603, "Vault operation failed".into())
}

fn denied() -> RpcError {
    RpcError(-32001, "Permission denied for this topic".into())
}

impl McpServer {
    fn visible_topics(&self) -> Result<Vec<Topic>, RpcError> {
        Ok(self
            .vault
            .list_topics()
            .map_err(vault_error)?
            .into_iter()
            .filter(|topic| self.visible(topic))
            .collect())
    }

    fn authorize(&self, id: &str) -> Result<(), RpcError> {
        let allowed = match self.allowed_topics() {
            Some(ids) => ids.iter().any(|allowed| allowed == id),
            None => self.visible_topics()?.iter().any(|topic| topic.id == id),
        };
        if allowed {
            Ok(())
        } else {
            Err(denied())
        }
    }

    pub(super) fn call(&self, name: &str, args: &Map<String, Value>) -> RpcResult {
        let tool = TOOLS
            .iter()
            .find(|tool| tool.name == name)
            .ok_or_else(|| RpcError::params("Unknown tool"))?;
        tool.validate(args)?;
        let arg = |key: &str| args[key].as_str().expect("validated string argument");
        if args.contains_key("topic_id") {
            self.authorize(arg("topic_id"))?;
        }
        let content = match name {
            "list_allowed_secrets" => {
                let rows = self
                    .secrets()?
                    .list_allowed_passwords()
                    .map_err(vault_error)?;
                Value::Array(
                    rows.into_iter()
                        .map(|s| {
                            json!({
                                "id": s.id, "title": s.title, "service_url": s.service_url,
                                "username": s.username, "category": s.category
                            })
                        })
                        .collect(),
                )
            }
            "get_allowed_secret" => {
                let (s, fields) = self
                    .secrets()?
                    .allowed_password(arg("id_or_title"))
                    .map_err(vault_error)?
                    .ok_or_else(|| {
                        RpcError(-32001, "Permission denied for this credential".into())
                    })?;
                json!({"title":s.title,"service_url":s.service_url,"username":s.username,
                    "password":fields.password,"notes":fields.notes})
            }
            "list_topics" => {
                let topics = self.visible_topics()?;
                let visible_ids: std::collections::HashSet<_> =
                    topics.iter().map(|topic| topic.id.as_str()).collect();
                let rows = topics.iter().map(|topic| {
                    let mut row = json!({"id":topic.id, "title":topic.title, "group":topic.group, "subtitle":topic.subtitle});
                    if let Some(parent) = topic.parent_id.as_deref().filter(|id| visible_ids.contains(id)) {
                        row["parent_id"] = json!(parent);
                    }
                    row
                }).collect::<Vec<_>>();
                json!(rows)
            }
            "read_topic" => {
                let topic = self
                    .vault
                    .get_topic(arg("topic_id"))
                    .map_err(vault_error)?
                    .ok_or_else(|| RpcError::params("Topic not found"))?;
                if topic.id != arg("topic_id") || !self.visible(&topic) {
                    return Err(denied());
                }
                json!({"id":topic.id, "title":topic.title, "summary":topic.summary, "notes":topic.notes, "tasks":topic.tasks})
            }
            "search_memory" => {
                let scope = match self.allowed_topics() {
                    Some(allowed) => allowed.to_vec(),
                    None => self
                        .visible_topics()?
                        .into_iter()
                        .map(|topic| topic.id)
                        .collect(),
                };
                if scope.is_empty() {
                    json!([])
                } else {
                    let mut hits = self
                        .vault
                        .search(arg("query"), Some(&scope))
                        .map_err(vault_error)?;
                    if hits.is_empty() {
                        hits = self
                            .vault
                            .search_question(arg("query"), &scope)
                            .map_err(vault_error)?;
                    }
                    hits.retain(|hit| scope.contains(&hit.topic_id));
                    json!(hits)
                }
            }
            "add_note" => json!(self
                .vault
                .create_note(
                    arg("topic_id"),
                    arg("title"),
                    arg("body"),
                    args.get("source").and_then(Value::as_str).unwrap_or("mcp")
                )
                .map_err(vault_error)?),
            "add_task" => json!(self
                .vault
                .add_task(arg("topic_id"), arg("text"), "mcp")
                .map_err(vault_error)?),
            "toggle_task" => json!(self
                .vault
                .toggle_task(arg("topic_id"), arg("task_id"))
                .map_err(vault_error)?),
            _ => unreachable!("validated tool"),
        };
        Ok(json!({"content":[{"type":"text","text":content.to_string()}]}))
    }
}
