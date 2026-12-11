# NDL for VS Code

Language support for NDL, the language Lokasetu projects are written in (`.ndl` files):

- syntax highlighting (a TextMate grammar);
- diagnostics from Lokasetu's own parser and project checks (unknown regions, limits, duplicate
  declarations…), across imported files, as you type;
- completion of keywords (as snippets), regions (`local.eu-north`), resources, provider kinds and
  import paths;
- hover, go to definition (regions, providers, imported files), outline and folding;
- formatting, on save by default.

Everything but highlighting comes from the `ndl-lsp` language server in `crates/ndl-lsp`. See the
repository README for how to build, run and package it.
