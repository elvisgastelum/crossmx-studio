# Spikes

Throwaway experiments that answer one question each, such as `spikes/gpui` or
`spikes/usb`. They are not workspace members: the root `Cargo.toml` excludes
this folder, and each spike is its own Cargo project with its own `Cargo.lock`.

Build a spike from its own folder:

```sh
cd spikes/<name>
cargo run
```

Spikes are not built in CI and must not be imported by the crates under `crates/`.
