//! The language server: reads requests and notifications from a connection and answers them,
//! one at a time. NDL files are small, so every change rechecks the whole project.

use std::error::Error;

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::{
    CompletionOptions, CompletionResponse, DocumentSymbolResponse, FoldingRangeProviderCapability,
    GotoDefinitionResponse, HoverProviderCapability, OneOf, Position, PublishDiagnosticsParams,
    Range, ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextEdit, Uri,
    notification::{self, Notification as _},
    request,
};

use crate::{
    features, format,
    syntax::LineIndex,
    workspace::{Project, Workspace, uri_to_path},
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".into(), ":".into()]),
            ..CompletionOptions::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
        ..ServerCapabilities::default()
    }
}

/// Initialize, then serve until the client asks to shut down.
pub fn run(connection: &Connection) -> Result<()> {
    let result = serde_json::json!({
        "capabilities": capabilities(),
        "serverInfo": ServerInfo {
            name: "ndl-lsp".into(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        },
    });
    let (id, _params) = connection.initialize_start()?;
    connection.initialize_finish(id, result)?;

    let mut server = Server {
        connection,
        workspace: Workspace::default(),
    };
    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    return Ok(());
                }
                server.request(request)?;
            }
            Message::Notification(notification) => server.notification(notification)?,
            Message::Response(_) => {}
        }
    }
    Ok(())
}

struct Server<'a> {
    connection: &'a Connection,
    workspace: Workspace,
}

impl Server<'_> {
    fn send(&self, message: impl Into<Message>) -> Result<()> {
        self.connection.sender.send(message.into())?;
        Ok(())
    }

    fn request(&mut self, request: Request) -> Result<()> {
        use request::*;
        let workspace = &self.workspace;
        match request.method.as_str() {
            Completion::METHOD => self.answer::<Completion>(request, |params| {
                let at = params.text_document_position;
                let items = features::completion(workspace, &at.text_document.uri, at.position);
                Some(CompletionResponse::Array(items))
            }),
            HoverRequest::METHOD => self.answer::<HoverRequest>(request, |params| {
                let at = params.text_document_position_params;
                features::hover(workspace, &at.text_document.uri, at.position)
            }),
            GotoDefinition::METHOD => self.answer::<GotoDefinition>(request, |params| {
                let at = params.text_document_position_params;
                features::definition(workspace, &at.text_document.uri, at.position)
                    .map(GotoDefinitionResponse::Scalar)
            }),
            DocumentSymbolRequest::METHOD => {
                self.answer::<DocumentSymbolRequest>(request, |params| {
                    let text = workspace.document(&params.text_document.uri)?;
                    Some(DocumentSymbolResponse::Nested(features::symbols(text)))
                })
            }
            FoldingRangeRequest::METHOD => self.answer::<FoldingRangeRequest>(request, |params| {
                workspace
                    .document(&params.text_document.uri)
                    .map(features::folding)
            }),
            Formatting::METHOD => self.answer::<Formatting>(request, |params| {
                let text = workspace.document(&params.text_document.uri)?;
                let formatted = format::format(text)?;
                if formatted == text {
                    return Some(Vec::new());
                }
                let whole = Range::new(Position::default(), LineIndex::new(text).end());
                Some(vec![TextEdit::new(whole, formatted)])
            }),
            _ => self.send(Response::new_err(
                request.id,
                ErrorCode::MethodNotFound as i32,
                format!("unsupported request: {}", request.method),
            )),
        }
    }

    fn answer<R: request::Request>(
        &self,
        request: Request,
        handle: impl FnOnce(R::Params) -> R::Result,
    ) -> Result<()> {
        let response = match serde_json::from_value(request.params) {
            Ok(params) => Response::new_ok(request.id, handle(params)),
            Err(error) => Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            ),
        };
        self.send(response)
    }

    fn notification(&mut self, notification: Notification) -> Result<()> {
        match notification.method.as_str() {
            notification::DidOpenTextDocument::METHOD => {
                let params = parse::<notification::DidOpenTextDocument>(notification)?;
                let document = params.text_document;
                self.workspace.open(document.uri.clone(), document.text);
                self.check(&document.uri)
            }
            notification::DidChangeTextDocument::METHOD => {
                let params = parse::<notification::DidChangeTextDocument>(notification)?;
                // Full sync: the last change holds the whole text.
                if let Some(change) = params.content_changes.into_iter().last() {
                    let uri = params.text_document.uri;
                    self.workspace.open(uri.clone(), change.text);
                    self.check(&uri)?;
                }
                Ok(())
            }
            notification::DidSaveTextDocument::METHOD => {
                let params = parse::<notification::DidSaveTextDocument>(notification)?;
                self.check(&params.text_document.uri)
            }
            notification::DidCloseTextDocument::METHOD => {
                let params = parse::<notification::DidCloseTextDocument>(notification)?;
                let uri = params.text_document.uri;
                if self.workspace.close(&uri).is_none() {
                    // Nothing else reports on an unsaved document once it's closed.
                    self.publish(uri, Vec::new())?;
                    return Ok(());
                }
                self.check(&uri)
            }
            notification::DidChangeWatchedFiles::METHOD => {
                let params = parse::<notification::DidChangeWatchedFiles>(notification)?;
                for change in params.changes {
                    if uri_to_path(&change.uri).is_some_and(|path| path.exists()) {
                        self.check(&change.uri)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Recheck the project `uri` belongs to and publish what's wrong with each of its files.
    fn check(&mut self, uri: &Uri) -> Result<()> {
        let Some(path) = self.workspace.path(uri) else {
            // Not a file: check its syntax alone.
            let diagnostics = match self.workspace.document(uri) {
                Some(text) => Project::single(Default::default(), text.into()).syntax_errors(),
                None => Vec::new(),
            };
            return self.publish(uri.clone(), diagnostics);
        };
        for (uri, diagnostics) in self.workspace.check(&path) {
            self.publish(uri, diagnostics)?;
        }
        Ok(())
    }

    fn publish(&self, uri: Uri, diagnostics: Vec<lsp_types::Diagnostic>) -> Result<()> {
        let params = PublishDiagnosticsParams::new(uri, diagnostics, None);
        self.send(Notification::new(
            notification::PublishDiagnostics::METHOD.into(),
            params,
        ))
    }
}

fn parse<N: notification::Notification>(notification: Notification) -> Result<N::Params> {
    Ok(serde_json::from_value(notification.params)?)
}
