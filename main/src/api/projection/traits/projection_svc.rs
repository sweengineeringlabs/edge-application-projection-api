//! `ProjectionSvc` — a `Service<Mutex<P>>` where `P: Projection`, in this domain's vocabulary.

use parking_lot::Mutex;

use edge_application_service_api::Service;

use crate::api::projection::traits::Projection;

/// Adds no behavior of its own — every `Service<Mutex<P>>` where `P: Projection` automatically
/// satisfies `ProjectionSvc` via the blanket impl below. Exists purely so `projection-api` and
/// its consumers can bound on a domain-recognizable name instead of the generic `Service` from
/// `edge-application-service-api`.
///
/// The port is `Mutex<P>`, not `P` directly: `Projection::apply`/`try_drain` require
/// `&mut self`, matching the `Saga`/`SagaSvc` pattern in `edge-application-saga-api` for the
/// same structural reason. See edge-application issue #150.
pub trait ProjectionSvc<P: Projection>: Service<Mutex<P>> {}

impl<P: Projection, T: Service<Mutex<P>>> ProjectionSvc<P> for T {}
