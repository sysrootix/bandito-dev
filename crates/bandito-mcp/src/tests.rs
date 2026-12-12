use super::*;
use tempfile::{tempdir, TempDir};

fn server(allowed: Option<Vec<String>>) -> (TempDir, McpServer) {
    let dir = tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    (dir, McpServer::new(vault, allowed))
}

fn request(server: &McpServer, method: &str, params: Value) -> Value {
    let line = json!({"jsonrpc":"2.0","id":"client-1","method":method,"params":params}).to_string();
    let reply: Value =
        serde_json::from_str(&server.handle_json_line(&line).unwrap().unwrap()).unwrap();
    assert_eq!(reply["jsonrpc"], "2.0");
    assert_eq!(reply["id"], "client-1");
    reply
}

fn call(server: &McpServer, name: &str, args: Value) -> Value {
    request(server, "tools/call", json!({"name":name, "arguments":args}))
}

fn content(reply: Value) -> Value {
    assert!(reply.get("error").is_none(), "{reply}");
    let item = &reply["result"]["content"][0];
    assert_eq!(item["type"], "text");
    serde_json::from_str(item["text"].as_str().unwrap()).unwrap()
}

#[test]
fn initialization_tools_and_ping() {
    let (_dir, server) = server(None);
    let init = request(
        &server,
        "initialize",
        json!({"protocolVersion":"2024-11-05","clientInfo":{"name":"test","version":"1"},"capabilities":{}}),
    );
    assert_eq!(
        init["result"],
        json!({"protocolVersion":"2024-11-05","serverInfo":{"name":"bandito","version":"0.1.0"},"capabilities":{"tools":{}}})
    );
    let list = request(&server, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_topics",
            "read_topic",
            "search_memory",
            "add_note",
            "add_task",
            "toggle_task",
            "list_allowed_secrets",
            "get_allowed_secret"
        ]
    );
    for t in tools {
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object");
        for key in schema["required"].as_array().unwrap() {
            assert_eq!(
                schema["properties"][key.as_str().unwrap()]["type"],
                "string"
            );
        }
    }
    assert_eq!(request(&server, "ping", json!({}))["result"], json!({}));
}

#[test]
fn folder_links_only_reveal_visible_parents() {
    let (_dir, mut server) = server(None);
    let child = server
        .vault()
        .create_topic_nested("Branch", "Group", "folder", false, Some("today"))
        .unwrap();
    let listing = content(call(&server, "list_topics", json!({})));
    let row = listing
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == child.id)
        .unwrap();
    assert_eq!(row["parent_id"], "today");
    server.allowed_topics = Some(vec![child.id]);
    let listing = content(call(&server, "list_topics", json!({})));
    assert_eq!(listing.as_array().unwrap().len(), 1);
    assert!(listing[0].get("parent_id").is_none());
}

#[test]
fn public_scope_searches_new_nested_notes_in_natural_language() {
    let (_dir, server) = server(None);
    let public = server
        .vault()
        .create_topic_nested("Экспедиция", "Планы", "folder", false, Some("today"))
        .unwrap();
    let private = server
        .vault()
        .create_topic_nested("Закрытая", "Планы", "folder", false, Some("home"))
        .unwrap();
    for topic in [&public, &private] {
        server
            .vault()
            .create_note(&topic.id, "Маршрут", "Ремонт палатки займёт день.", "test")
            .unwrap();
    }
    let rows = content(call(
        &server,
        "search_memory",
        json!({"query": "Что известно о ремонте палатки?"}),
    ));
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["topic_id"], public.id);
}

#[test]
fn scoped_topic_listing_search_and_writes() {
    let (_dir, mut server) = server(None);
    let public = content(call(&server, "list_topics", json!({})));
    let public = public.as_array().unwrap();
    assert_eq!(public.len(), 1);
    assert_eq!(public[0]["id"], "today");
    let id = "today";
    server.allowed_topics = Some(vec![id.to_owned()]);
    let note = content(call(
        &server,
        "add_note",
        json!({"topic_id":id,"title":"Demo","body":"workshopfixture","source":"sample"}),
    ));
    assert_eq!(note["topic_id"], id);
    assert_eq!(note["source"], "sample");
    let task = content(call(
        &server,
        "add_task",
        json!({"topic_id":id,"text":"Draft agenda"}),
    ));
    assert_eq!(task["text"], "Draft agenda");
    let hits = content(call(
        &server,
        "search_memory",
        json!({"query":"workshopfixture"}),
    ));
    assert!(hits
        .as_array()
        .unwrap()
        .iter()
        .all(|hit| hit["topic_id"] == id));
    assert!(hits
        .as_array()
        .unwrap()
        .iter()
        .any(|hit| hit["note_id"] == note["id"]));
    let topic = content(call(&server, "read_topic", json!({"topic_id":id})));
    assert!(topic["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == note["id"]));
    let toggled = content(call(
        &server,
        "toggle_task",
        json!({"topic_id":id,"task_id":task["id"]}),
    ));
    assert_eq!(toggled["done"], true);
    server.allowed_topics = Some(vec![]);
    assert_eq!(content(call(&server, "list_topics", json!({}))), json!([]));
    assert_eq!(
        content(call(
            &server,
            "search_memory",
            json!({"query":"workshopfixture"})
        )),
        json!([])
    );
}

#[test]
fn private_topics_require_explicit_grant_and_all_topic_operations_enforce_scope() {
    let (_dir, mut server) = server(None);
    let topic: Topic = serde_json::from_value(json!({"id":"journal","group":"","title":"","subtitle":"","icon":"",
        "icon_bg":"","updated_at":"","unread":0,"summary":"","private_by_default":true,"tasks":[],"notes":[]})).unwrap();
    assert!(!server.visible(&topic));
    server.allowed_topics = Some(vec!["journal".into()]);
    assert!(server.visible(&topic));
    server.allowed_topics = Some(vec!["calls".into()]);
    assert!(!server.visible(&topic));
    for (name, args) in [
        ("read_topic", json!({"topic_id":"journal"})),
        (
            "add_note",
            json!({"topic_id":"journal","title":"x","body":"x"}),
        ),
        ("add_task", json!({"topic_id":"journal","text":"x"})),
        ("toggle_task", json!({"topic_id":"journal","task_id":"x"})),
    ] {
        let reply = call(&server, name, args);
        assert_eq!(reply["error"]["code"], -32001);
        assert!(reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Permission denied"));
    }
}

#[test]
fn stdio_recovers_after_parse_errors_and_ignores_notifications() {
    let (_dir, server) = server(None);
    let input = concat!(
        "bad json\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"unknown","id":19}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"ping","id":20}"#,
        "\n"
    );
    let mut out = Vec::new();
    server.run_stdio(input.as_bytes(), &mut out).unwrap();
    let replies: Vec<Value> = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[1]["error"]["code"], -32601);
    assert_eq!(replies[1]["id"], 19);
    assert_eq!(replies[2]["id"], 20);
    assert_eq!(replies[2]["result"], json!({}));
}

#[test]
fn rejects_invalid_arguments_and_envelopes() {
    let (_dir, server) = server(None);
    for args in [
        json!({"name":"missing"}),
        json!({"name":"read_topic","arguments":[]}),
        json!({"name":"read_topic","arguments":{}}),
        json!({"name":"list_topics","arguments":{"extra":1}}),
        json!({"name":"search_memory","arguments":{"query":3}}),
        json!({"name":"read_topic","arguments":{"topic_id":"../other"}}),
    ] {
        assert_eq!(
            request(&server, "tools/call", args)["error"]["code"],
            -32602
        );
    }
    for line in [
        "null",
        "[]",
        r#"{"jsonrpc":"1.0","method":"ping","id":1}"#,
        r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
    ] {
        let reply: Value =
            serde_json::from_str(&server.handle_json_line(line).unwrap().unwrap()).unwrap();
        assert_eq!(reply["error"]["code"], -32600);
    }
}

#[test]
fn invalid_utf8_does_not_break_stdio_framing() {
    let (_dir, server) = server(None);
    let mut input = vec![0xff, b'\n'];
    input.extend_from_slice(br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
    let mut output = Vec::new();
    server.run_stdio(input.as_slice(), &mut output).unwrap();
    let replies: Vec<Value> = serde_json::Deserializer::from_slice(&output)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[1]["result"], json!({}));
}

#[test]
fn credentials_require_an_explicit_grant_by_id_and_title_and_revocation_is_immediate() {
    let (_dir, server) = server(None);
    let secrets = bandito_secrets::SecretVault::for_vault(server.vault().root()).unwrap();
    let create = |title: &str, allow| {
        secrets.save_password(serde_json::from_value(json!({
            "title":title, "serviceUrl":"https://example.invalid", "username":"user",
            "category":"website", "allowAgents":allow, "password":"mock-credential", "notes":"private detail"
        })).unwrap()).unwrap().id
    };
    let hidden = create("personal", false);
    let visible = create("shared", true);
    let list = || content(call(&server, "list_allowed_secrets", json!({})));
    let get = |key: &str| call(&server, "get_allowed_secret", json!({"id_or_title":key}));
    assert_eq!(
        list(),
        json!([{"id":visible,"title":"shared","category":"website",
        "service_url":"https://example.invalid","username":"user"}])
    );
    for key in [hidden.as_str(), "personal", "nonexistent"] {
        assert_eq!(
            get(key)["error"],
            json!({"code":-32001,"message":"Permission denied for this credential"})
        );
    }
    for key in [&visible, "shared"] {
        assert_eq!(
            content(get(key)),
            json!({"title":"shared","service_url":"https://example.invalid",
            "username":"user","password":"mock-credential","notes":"private detail"})
        );
    }
    let same_title = create("shared", true);
    assert_eq!(get("shared")["error"]["code"], -32001);
    secrets.delete_password(&same_title).unwrap();
    secrets.set_password_agent_access(&visible, false).unwrap();
    assert_eq!(list(), json!([]));
    assert_eq!(get(&visible)["error"]["code"], -32001);
    assert_eq!(get("shared")["error"]["code"], -32001);
}

#[test]
fn oversized_line_is_drained_before_next_request() {
    let (_dir, server) = server(None);
    let mut input = vec![b' '; 4 * 1024 * 1024 + 1];
    input.extend_from_slice(b"\n");
    input.extend_from_slice(br#"{"jsonrpc":"2.0","method":"ping","id":42}"#);
    let mut out = Vec::new();
    server
        .run_stdio(
            std::io::BufReader::with_capacity(512, input.as_slice()),
            &mut out,
        )
        .unwrap();
    let replies: Vec<Value> = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32600);
    assert_eq!(replies[1]["id"], 42);
}
