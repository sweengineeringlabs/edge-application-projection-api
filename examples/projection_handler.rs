//! Runnable example: `ProjectionSvc` -- a `Service<Mutex<Projection>>` in this domain's
//! vocabulary -- pairs a concrete `Projection` with a concrete `Handler` into one object, giving
//! a caller both surfaces (direct `apply`/`read_model`, or `Handler`-style dispatch) without
//! tracking two separate collaborators.
//!
//! Neither `edge-application-projection-api` nor `edge-application-service-api` ever implements
//! `ProjectionSvc`/`Service`, `Projection`'s `apply`/`read_model`, or `Handler::execute`
//! themselves -- all three, and the actual connection between `Projection` and `Handler` (here:
//! `ProjectionEventHandler::execute` locking the injected projection and folding events into
//! it), are this example's own code, exactly as a real consumer's would be. See edge-application
//! issue #150.
//!
//! Run with: `cargo run -p edge-application-projection-api --example projection_handler`

#![allow(clippy::expect_used)]

use std::sync::Arc;

use edge_application_command_api::DirectCommandBus;
use edge_application_handler_api::{
    ExecutionRequest as HandlerExecutionRequest, Handler, HandlerContext, HandlerError,
};
use edge_application_observer_api::StdObserveFactory;
use edge_application_projection_api::{
    Projection, ProjectionApplyRequest, ProjectionError, ProjectionEvent,
    ProjectionEventDescribeRequest, ProjectionEventDescribeResponse, ProjectionReadModelRequest,
    ProjectionReadModelResponse, TryDrainRequest,
};
use edge_application_service_api::Service;
use edge_security_runtime::SecurityContext;
use parking_lot::Mutex;

#[derive(Debug, Clone, Copy)]
struct Credited {
    amount: u64,
}

impl ProjectionEvent for Credited {
    fn describe(
        &self,
        _req: ProjectionEventDescribeRequest,
    ) -> Result<ProjectionEventDescribeResponse, ProjectionError> {
        Ok(ProjectionEventDescribeResponse {
            event_type: "account.credited".to_string(),
            aggregate_id: "account-1".to_string(),
        })
    }
}

#[derive(Debug, Default)]
struct Balance {
    total: u64,
}

impl Projection for Balance {
    type Event = Credited;
    type ReadModel = u64;

    fn apply(&mut self, req: ProjectionApplyRequest<'_, Credited>) -> Result<(), ProjectionError> {
        self.total += req.event.amount;
        Ok(())
    }

    fn read_model(
        &self,
        _req: ProjectionReadModelRequest,
    ) -> Result<ProjectionReadModelResponse<'_, u64>, ProjectionError> {
        Ok(ProjectionReadModelResponse {
            read_model: &self.total,
        })
    }
}

struct ProjectionEventRequest {
    events: Vec<Credited>,
}
impl edge_application_handler_api::Request for ProjectionEventRequest {}

struct ProjectionEventResponse {
    applied: usize,
}
impl edge_application_handler_api::Response for ProjectionEventResponse {}

/// Holds its own reference to the same projection `ProjectionSvc` pairs it with. The actual
/// connection -- `execute()` locking the projection and folding events into it -- lives here,
/// never in `edge-application-projection-api`.
struct ProjectionEventHandler {
    projection: Arc<Mutex<Balance>>,
}

#[async_trait::async_trait]
impl Handler for ProjectionEventHandler {
    type Request = ProjectionEventRequest;
    type Response = ProjectionEventResponse;

    async fn execute(
        &self,
        req: HandlerExecutionRequest<'_, ProjectionEventRequest>,
    ) -> Result<ProjectionEventResponse, HandlerError> {
        let applied = self
            .projection
            .lock()
            .try_drain(TryDrainRequest {
                events: &req.req.events,
            })
            .map_err(|e| HandlerError::ExecutionFailed(e.to_string()))?
            .count;
        Ok(ProjectionEventResponse { applied })
    }
}

/// Pairs the projection and handler into one object for callers to hold.
struct ProjectionEventSvc {
    projection: Arc<Mutex<Balance>>,
    handler: Arc<ProjectionEventHandler>,
}

impl Service<Mutex<Balance>> for ProjectionEventSvc {
    type H = ProjectionEventHandler;

    fn port(&self) -> &Arc<Mutex<Balance>> {
        &self.projection
    }

    fn handler(&self) -> &Arc<ProjectionEventHandler> {
        &self.handler
    }
}

#[tokio::main]
async fn main() {
    println!("=== ProjectionSvc — one object pairing a concrete Projection and Handler ===\n");

    let balance = Arc::new(Mutex::new(Balance::default()));
    let handler = Arc::new(ProjectionEventHandler {
        projection: Arc::clone(&balance),
    });
    let service = ProjectionEventSvc {
        projection: Arc::clone(&balance),
        handler,
    };

    println!("[0] service.port().lock().read_model(ProjectionReadModelRequest)  -- direct Projection access, before any event");
    let before = service
        .port()
        .lock()
        .read_model(ProjectionReadModelRequest)
        .expect("read model should succeed")
        .read_model
        .clone();
    println!("[3] service.port() reports total = {before}\n");

    let security = SecurityContext::unauthenticated();
    let bus = DirectCommandBus;
    let observer = StdObserveFactory::noop_observer_context();
    let ctx = HandlerContext {
        security: &security,
        commands: &bus,
        observer: observer.as_ref(),
    };

    println!("[0] service.handler().execute({{ events: [Credited {{ amount: 10 }}, Credited {{ amount: 25 }}] }})  -- via Handler");
    let applied = service
        .handler()
        .execute(HandlerExecutionRequest {
            req: ProjectionEventRequest {
                events: vec![Credited { amount: 10 }, Credited { amount: 25 }],
            },
            ctx: &ctx,
        })
        .await
        .expect("event handling should succeed");
    println!("[3] service.handler().execute() folded {} event(s)\n", applied.applied);

    println!("[0] service.port().lock().read_model(ProjectionReadModelRequest)  -- direct Projection access, after the events");
    let after = service
        .port()
        .lock()
        .read_model(ProjectionReadModelRequest)
        .expect("read model should succeed")
        .read_model
        .clone();
    println!("[3] service.port() reports total = {after}\n");

    println!("Conclusion: ProjectionEventSvc gives a caller ONE object reaching both surfaces —");
    println!("service.port() for direct Projection access, service.handler() for Handler-style");
    println!("dispatch — without projection-api itself implementing Service, ProjectionSvc,");
    println!("Projection, or Handler::execute. The connection between them (execute() folding events");
    println!("into the locked projection) is entirely this example's own code, exactly as a real");
    println!("consumer's would be.");
}
