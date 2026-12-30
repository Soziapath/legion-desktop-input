<!-- project-layout:begin -->
## Project layout v2 · legion-desktop-input

Keep source, tests, small fixtures, migrations, public configuration defaults, flake.nix and lockfiles in Git. A clean checkout must be replaceable without losing user data. Keep secrets, live databases, uploads, private datasets and backups outside the checkout and Nix store.

Resolve absolute paths at runtime. Use `APP_DATA_DIR` as the complete instance path. Otherwise append the project ID to the first nonempty root among `PROJECT_DATA_HOME`, `XDG_DATA_HOME` and `$HOME/.local/share`. Keep personal paths in the user environment. No Home Manager setup is required.

| Variable | Default | Contents |
| --- | --- | --- |
| `APP_DATA_DIR` | `${PROJECT_DATA_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}}/legion-desktop-input` | Durable databases, uploads, datasets and valuable exports |
| `APP_CONFIG_DIR` | `${XDG_CONFIG_HOME:-$HOME/.config}/legion-desktop-input` | User-specific settings |
| `APP_STATE_DIR` | `${XDG_STATE_HOME:-$HOME/.local/state}/legion-desktop-input` | History, logs and resumable sessions |
| `APP_CACHE_DIR` | `${XDG_CACHE_HOME:-$HOME/.cache}/legion-desktop-input` | Only reproducible downloads and outputs |
| `APP_RUNTIME_DIR` | `$XDG_RUNTIME_DIR/legion-desktop-input` when available | Sockets and locks valid for this session |

Create private directories on demand. Treat user-created state as durable. Use isolated temporary roots for tests and concurrent instances. Keep generated build products ignored. Use `~/worktrees/legion-desktop-input/` for additional checkouts, `~/archive/` for retained inactive work and `~/scratch/` for disposable experiments. Keep editable personal documents with their assets. For system deployments prefer systemd-managed `/var/lib/legion-desktop-input` or explicit `/srv/legion-desktop-input` container mounts.

Declare all build, runtime, test and development dependencies in the locked flake. Keep `nix develop`, `nix build`, `nix flake check`, `nix run .` and applicable named apps working from a fresh checkout. Document unavoidable host requirements, backup paths, consistent database export and restore steps. Keep project-specific instructions outside this managed block. Upgrade `.project-layout.json` through project-refactor.
<!-- project-layout:end -->

## Development

Run `nix develop -c cargo test --locked`, `nix build .#source` and `nix flake check`.
Validate the packaged CLI with `nix run . -- --check`. Keep the XInput
interface filter and read-only monitor intact. Never grab the touchpad.
The daemon creates no durable data. Back up the user config.json or module
settings and restore them before restarting the user unit. Session files
are disposable. Use `paths` to inspect the effective storage roots.
