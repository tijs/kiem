# Kiem

Local-first project memory for agents. The CLI works offline. Each authorized machine keeps a private SQLite store with Automerge history and a rebuildable search index.

Install with `brew install --formula tijs/tap/kiem` on Apple silicon or Linux x86-64, or build with `cargo install --locked --path crates/kiem-cli`. See [deployment and migration](deploy/README.md) before upgrading an app installation.

```sh
kiem project current --json
kiem context --task "previous indexing experiments" --json
kiem recall "index rebuild" --json
kiem show <id> --json
kiem todos --json
kiem todo check <id> 1 --expect <version>
printf '%s\n' 'Outcome, evidence, commit, risks and next step' | kiem handoff --key session-123 --json
kiem sync-status --json
```

Project commands resolve a committed `.kiem` marker or accept `--project`. Context and recall limit each list to six results by default (up to 25). Read the source before acting. Reuse a unique handoff key only for retries of the same text within that project. Use `kiem reindex` to rebuild search from SQLite. See [todos](docs/cli.md) and [agent skills](https://github.com/tijs/kiem-agent).

The Apple apps, their Pulp pin, FFI and DMG workflow remain archived at [v0.4.4](https://github.com/tijs/kiem/tree/v0.4.4).

## License

[MIT](LICENSE)
