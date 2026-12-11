// Starts the NDL language server (crates/ndl-lsp) for .ndl files. Highlighting comes from the
// TextMate grammar in syntaxes/; everything else (diagnostics, completion, hover, go to
// definition, outline, folding, formatting) from the server.

import { existsSync, statSync } from "node:fs";
import path from "node:path";
import * as vscode from "vscode";
import {
  LanguageClient,
  type LanguageClientOptions,
  type ServerOptions,
} from "vscode-languageclient/node";

const binary = process.platform === "win32" ? "ndl-lsp.exe" : "ndl-lsp";

let client: LanguageClient | undefined;
let output: vscode.LogOutputChannel | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  output = vscode.window.createOutputChannel("NDL", { log: true });
  context.subscriptions.push(
    output,
    vscode.commands.registerCommand("ndl.restartServer", () => restart(context)),
    vscode.workspace.onDidChangeConfiguration(async (event) => {
      if (event.affectsConfiguration("ndl.server.path")) await restart(context);
    }),
  );
  await start(context);
}

export async function deactivate(): Promise<void> {
  await stop();
}

async function start(context: vscode.ExtensionContext): Promise<void> {
  const command = findServer(context);
  output?.info(`Starting ${command}`);
  const serverOptions: ServerOptions = {
    run: { command, args: ["--stdio"] },
    debug: { command, args: ["--stdio"] },
  };
  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { language: "ndl", scheme: "file" },
      { language: "ndl", scheme: "untitled" },
    ],
    synchronize: {
      // Imported files that aren't open still count: tell the server when they change on disk.
      fileEvents: vscode.workspace.createFileSystemWatcher("**/*.ndl"),
    },
    ...(output === undefined ? {} : { outputChannel: output }),
  };
  client = new LanguageClient("ndl", "NDL Language Server", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    const choice = await vscode.window.showErrorMessage(
      `NDL: couldn't start the language server (${command}): ${message}. ` +
        "Build it with `cargo build -p ndl-lsp`, or set `ndl.server.path`.",
      "Open Settings",
    );
    if (choice !== undefined) {
      await vscode.commands.executeCommand("workbench.action.openSettings", "ndl.server.path");
    }
  }
}

async function stop(): Promise<void> {
  const running = client;
  client = undefined;
  if (running?.isRunning() === true) await running.stop();
}

async function restart(context: vscode.ExtensionContext): Promise<void> {
  await stop();
  await start(context);
}

/** The server to run: see the `ndl.server.path` setting's description for the order. */
function findServer(context: vscode.ExtensionContext): string {
  const folders = vscode.workspace.workspaceFolders ?? [];
  const configured = vscode.workspace.getConfiguration("ndl").get<string>("server.path", "");
  if (configured !== "") {
    const base = folders[0]?.uri.fsPath;
    return path.isAbsolute(configured) || base === undefined
      ? configured
      : path.resolve(base, configured);
  }
  const packaged = context.asAbsolutePath(path.join("server", binary));
  if (existsSync(packaged)) return packaged;
  const built = folders
    .flatMap((folder) =>
      ["release", "debug"].map((profile) =>
        path.join(folder.uri.fsPath, "target", profile, binary),
      ),
    )
    .filter((file) => existsSync(file))
    .toSorted((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  return built[0] ?? binary;
}
