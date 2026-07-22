# edge-application-projection-api

The `api/` layer only (port contract) of `edge-application-projection` — phase 1 of the
`api`/`core` split, see `edge-application#144`.

Ships `Projection`/`ProjectionEvent`, their DTOs, and `ProjectionEventHandler`/
`ProjectionReadModelHandler` — generic `Handler` wiring types proving the port composes with
`edge-application-handler-api` without naming a concrete implementation. See
`edge-application#150`.

Note: `ProjectionEventHandler`/`ProjectionReadModelHandler` hold the injected `Projection`
behind `Arc<parking_lot::Mutex<P>>` — `Projection::apply`/`try_drain` require `&mut self`, the
same structural reason `edge-application-saga-api`'s wiring types hold `Saga` behind a lock too.

## Build and test

```sh
cargo build --all-targets
cargo test
```

See `bootstrap.sh` / `bootstrap.ps1` for the canonical setup command, and `examples/` for a
runnable demo.
