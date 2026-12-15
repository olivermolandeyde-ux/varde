// SPDX-License-Identifier: LicenseRef-VTL-1.0
// The Varde extension: starts `varde lsp` for the editor features and
// `varde dap` for debugging. All the language work is done by the varde
// command; this file only starts it.
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function command() {
  const config = vscode.workspace.getConfiguration("varde");
  const path = config.get("path") || "varde";
  const lang = config.get("language") || "en";
  return { path, args: ["--lang", lang] };
}

function activate(context) {
  const { path, args } = command();
  const run = { command: path, args: [...args, "lsp"] };
  client = new LanguageClient(
    "varde",
    "Varde",
    { run, debug: run },
    { documentSelector: [{ scheme: "file", language: "varde" }] }
  );
  client.start();
  context.subscriptions.push({ dispose: () => client && client.stop() });

  context.subscriptions.push(
    vscode.debug.registerDebugAdapterDescriptorFactory("varde", {
      createDebugAdapterDescriptor() {
        const { path, args } = command();
        return new vscode.DebugAdapterExecutable(path, [...args, "dap"]);
      },
    })
  );
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
