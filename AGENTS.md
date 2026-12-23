# macOS GUI verification

Agents can build Opsman with `cargo build --locked`, but must not launch its GUI from the sandbox. The process may start without opening a visible window, so a sandboxed run is not a valid GUI check.

Ask the user to run `./target/debug/opsman` from the repository root in a regular macOS Terminal and confirm that the window opens.
