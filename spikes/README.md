# Spikes

Throwaway experiments that answer one question each, such as `spikes/gpui` or
`spikes/usb`. They are not workspace members: the root `Cargo.toml` excludes
this folder, and each spike is its own Cargo project with its own `Cargo.lock`.

Build a spike from its own folder:

```sh
cd spikes/<name>
cargo run
```

The main CI workflow does not build spikes; a spike may have its own path-filtered workflow. The crates under
`crates/` must not import a spike.
