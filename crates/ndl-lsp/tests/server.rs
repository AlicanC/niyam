//! Drives the server over an in-memory connection the way an editor would, against a copy of
//! the Supernova example.

use std::{path::PathBuf, thread, time::Duration};

use lsp_server::{Connection, Message, Notification, Request, RequestId};
use lsp_types::{
    CompletionResponse, Diagnostic, Position, PublishDiagnosticsParams, TextEdit, Uri,
    notification::{self, Notification as _},
    request::{self, Request as _},
};
use ndl_lsp::workspace::path_to_uri;
use serde_json::{Value, json};

struct Client {
    connection: Connection,
    next_id: i32,
    server: Option<thread::JoinHandle<()>>,
}

impl Client {
    fn start() -> Self {
        let (server, connection) = Connection::memory();
        let server = thread::spawn(move || ndl_lsp::server::run(&server).unwrap());
        let mut client = Self {
            connection,
            next_id: 0,
            server: Some(server),
        };
        let result = client.request(request::Initialize::METHOD, json!({ "capabilities": {} }));
        assert_eq!(result["serverInfo"]["name"], "ndl-lsp");
        assert_eq!(result["capabilities"]["documentFormattingProvider"], true);
        client.notify(notification::Initialized::METHOD, json!({}));
        client
    }

    fn notify(&self, method: &str, params: Value) {
        let message = Notification::new(method.into(), params);
        self.connection.sender.send(message.into()).unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        let message = Request::new(id.clone(), method.into(), params);
        self.connection.sender.send(message.into()).unwrap();
        loop {
            match self.receive() {
                Message::Response(response) if response.id == id => {
                    return response.response_result.expect("the request succeeds");
                }
                _ => {}
            }
        }
    }

    fn receive(&self) -> Message {
        self.connection
            .receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the server answers")
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&self, uri: &Uri) -> Vec<Diagnostic> {
        loop {
            if let Message::Notification(n) = self.receive()
                && n.method == notification::PublishDiagnostics::METHOD
            {
                let params: PublishDiagnosticsParams = serde_json::from_value(n.params).unwrap();
                if &params.uri == uri {
                    return params.diagnostics;
                }
            }
        }
    }

    fn open(&self, uri: &Uri, text: &str) {
        self.notify(
            notification::DidOpenTextDocument::METHOD,
            json!({ "textDocument": { "uri": uri, "languageId": "ndl", "version": 1, "text": text } }),
        );
    }

    fn change(&self, uri: &Uri, version: i32, text: &str) {
        self.notify(
            notification::DidChangeTextDocument::METHOD,
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }],
            }),
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if !thread::panicking() {
            self.request(request::Shutdown::METHOD, Value::Null);
            self.notify(notification::Exit::METHOD, Value::Null);
            self.server.take().unwrap().join().unwrap();
        }
    }
}

/// A copy of examples/supernova-2 in a fresh directory.
fn project(name: &str) -> PathBuf {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/supernova-2");
    let dir = std::env::temp_dir().join(format!("ndl-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["platform.ndl", "resources.ndl"] {
        std::fs::copy(example.join(file), dir.join(file)).unwrap();
    }
    dir.canonicalize().unwrap()
}

#[test]
fn reports_syntax_and_project_errors() {
    let dir = project("diagnostics");
    let platform = path_to_uri(&dir.join("platform.ndl"));
    let text = std::fs::read_to_string(dir.join("platform.ndl")).unwrap();
    let client = Client::start();

    client.open(&platform, &text);
    assert_eq!(client.diagnostics(&platform), []);

    // A region the provider (declared in resources.ndl, which isn't open) doesn't have.
    client.change(&platform, 2, &text.replace("local.eu-north", "local.mars"));
    let found = client.diagnostics(&platform);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].message.contains("has no region `mars`"),
        "{}",
        found[0].message
    );
    let line = text
        .lines()
        .position(|l| l.contains("local.eu-north"))
        .unwrap() as u32;
    assert_eq!(found[0].range.start, Position::new(line, 21));
    assert_eq!(found[0].range.end, Position::new(line, 25));

    // A syntax error.
    client.change(
        &platform,
        3,
        &text.replace("service hello {", "service hello"),
    );
    let found = client.diagnostics(&platform);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].message.starts_with("expected `{`"),
        "{}",
        found[0].message
    );

    // An error in an imported file is reported there, from the editor's unsaved copy.
    client.change(&platform, 4, &text);
    assert_eq!(client.diagnostics(&platform), []);
    let resources = path_to_uri(&dir.join("resources.ndl"));
    let other = std::fs::read_to_string(dir.join("resources.ndl")).unwrap();
    client.open(
        &resources,
        &other.replace("limit machine 1", "limit machine 0"),
    );
    let found = client.diagnostics(&resources);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("machine"), "{}", found[0].message);
}

#[test]
fn formats_completes_and_navigates() {
    let dir = project("features");
    let platform = path_to_uri(&dir.join("platform.ndl"));
    let mut client = Client::start();

    let messy = "import resources.ndl\nplatform supernova{service hello{region local.eu-north\nhttp handle( request ){respond(200,\"hi\")}}}";
    client.open(&platform, messy);
    let edits: Vec<TextEdit> = serde_json::from_value(client.request(
        request::Formatting::METHOD,
        json!({ "textDocument": { "uri": platform }, "options": { "tabSize": 2, "insertSpaces": true } }),
    ))
    .unwrap();
    assert_eq!(
        edits[0].new_text,
        "import resources.ndl\nplatform supernova {\n    service hello {\n        region local.eu-north\n        http handle(request) {\n            respond(200, \"hi\")\n        }\n    }\n}\n"
    );

    // Regions come from resources.ndl.
    let line = 2;
    let completion: CompletionResponse = serde_json::from_value(client.request(
        request::Completion::METHOD,
        json!({ "textDocument": { "uri": platform }, "position": { "line": line, "character": 0 } }),
    ))
    .unwrap();
    let CompletionResponse::Array(items) = completion else {
        panic!()
    };
    let labels: Vec<_> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["region", "http"]);

    client.change(
        &platform,
        2,
        "import resources.ndl\nplatform p {\n    service s {\n        region \n    }\n}\n",
    );
    let completion: CompletionResponse = serde_json::from_value(client.request(
        request::Completion::METHOD,
        json!({ "textDocument": { "uri": platform }, "position": { "line": 3, "character": 15 } }),
    ))
    .unwrap();
    let CompletionResponse::Array(items) = completion else {
        panic!()
    };
    let labels: Vec<_> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["local.eu-north", "local.us-east"]);

    // Go to the region's declaration in the other file.
    client.change(&platform, 3, "import resources.ndl\nplatform p {\n    service s {\n        region local.us-east\n    }\n}\n");
    let location = client.request(
        request::GotoDefinition::METHOD,
        json!({ "textDocument": { "uri": platform }, "position": { "line": 3, "character": 24 } }),
    );
    assert_eq!(
        location["uri"],
        json!(path_to_uri(&dir.join("resources.ndl")))
    );
    assert_eq!(location["range"]["start"]["line"], 11);
    // And to the imported file.
    let location = client.request(
        request::GotoDefinition::METHOD,
        json!({ "textDocument": { "uri": platform }, "position": { "line": 0, "character": 10 } }),
    );
    assert_eq!(
        location["uri"],
        json!(path_to_uri(&dir.join("resources.ndl")))
    );
}
