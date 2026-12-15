# Varde for VS Code

Colours, diagnostics, completion, go to definition, references, rename,
outline, formatting and signature help (`varde lsp`), and a debugger
(`varde dap`) for `.varde` files.

You need the `varde` command on your PATH (or set `varde.path`).

To try it from this folder: `npm install`, then open the folder in VS Code and
press F5. To package it: `npx @vscode/vsce package`.

Debugger limits (docs/decisions.md D176): breakpoints sit on the line where a
function is declared, and steps go from function to function.

The keyword list in `syntaxes/varde.tmLanguage.json` must match the lexer; the
test `crates/varde-cli/tests/vscode.rs` fails when it does not.
