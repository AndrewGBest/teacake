# Changing the name

The name is not final. It is in these places:

- `src/brand.rs`: the name shown to people, the command and its folders
- `Cargo.toml`: `name`, `repository`
- `data/`: the file names, and inside the desktop entry and MIME type
  (`application/vnd.teacake.app-bundle`, also in `src/desktop.rs`)
- `packaging/`, `.github/workflows/`, `tests/cli.rs`
- `README.md`, `docs/`

`grep -ri teacake --exclude-dir=target --exclude-dir=.git .` finds them all.
