//! Integration test: `ProjectionSvc` (declared in
//! `main/src/api/projection/traits/projection_svc.rs`) is satisfied end-to-end by real, concrete
//! pairings -- proving both `edge_application_handler_api::Handler` (via `execute()`) and
//! `edge_application_projection_api::Projection` (via direct `apply`/`read_model`) are reachable
//! through one paired object, and that the blanket impl over
//! `edge_application_service_api::Service` genuinely grants `ProjectionSvc<P>` for any
//! qualifying pairing.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use edge_application_base_api::{DrainRequest, LogEmitRequest};
use edge_application_command_api::DirectCommandBus;
use edge_application_handler_api::{
    ExecutionRequest as HandlerExecutionRequest, Handler, HandlerContext, HandlerError,
};
use edge_application_observer_api::StdObserveFactory;
use edge_application_projection_api::{
    Projection, ProjectionApplyRequest, ProjectionError, ProjectionEvent,
    ProjectionEventDescribeRequest, ProjectionEventDescribeResponse, ProjectionReadModelRequest,
    ProjectionReadModelResponse, ProjectionSvc, TryDrainRequest,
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

impl edge_application_event_api::DomainEvent for Credited {
    fn event_type(
        &self,
        _req: edge_application_event_api::EventTypeRequest,
    ) -> Result<edge_application_event_api::EventTypeResponse<'_>, edge_application_event_api::EventError> {
        Ok(edge_application_event_api::EventTypeResponse {
            event_type: "account.credited",
        })
    }
}

#[derive(Debug, Default)]
struct Balance {
    total: u64,
    apply_count: usize,
}

impl Projection for Balance {
    type Event = Credited;
    type ReadModel = u64;

    fn apply(&mut self, req: ProjectionApplyRequest<'_, Credited>) -> Result<(), ProjectionError> {
        self.total += req.event.amount;
        self.apply_count += 1;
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

/// Genuinely reads `ctx.observer` on every call -- proof the composition gains real
/// application infra, not just that the types happen to line up.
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
        req.ctx
            .observer
            .drain(DrainRequest)
            .map_err(|e| HandlerError::ExecutionFailed(e.to_string()))?
            .drain
            .emit(LogEmitRequest {
                level: "INFO".to_string(),
                handler_id: "projection_event_handler".to_string(),
                message: format!("applying {} event(s)", req.req.events.len()),
            })
            .map_err(|e| HandlerError::ExecutionFailed(e.to_string()))?;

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

struct ProjectionReadModelRequestWrapper;
impl edge_application_handler_api::Request for ProjectionReadModelRequestWrapper {}

struct ProjectionReadModelResponseWrapper {
    read_model: u64,
}
impl edge_application_handler_api::Response for ProjectionReadModelResponseWrapper {}

struct ProjectionReadModelHandler {
    projection: Arc<Mutex<Balance>>,
}

#[async_trait::async_trait]
impl Handler for ProjectionReadModelHandler {
    type Request = ProjectionReadModelRequestWrapper;
    type Response = ProjectionReadModelResponseWrapper;

    async fn execute(
        &self,
        _req: HandlerExecutionRequest<'_, ProjectionReadModelRequestWrapper>,
    ) -> Result<ProjectionReadModelResponseWrapper, HandlerError> {
        let read_model = self
            .projection
            .lock()
            .read_model(ProjectionReadModelRequest)
            .map_err(|e| HandlerError::ExecutionFailed(e.to_string()))?
            .read_model
            .clone();
        Ok(ProjectionReadModelResponseWrapper { read_model })
    }
}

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

struct ProjectionReadModelSvc {
    projection: Arc<Mutex<Balance>>,
    handler: Arc<ProjectionReadModelHandler>,
}

impl Service<Mutex<Balance>> for ProjectionReadModelSvc {
    type H = ProjectionReadModelHandler;

    fn port(&self) -> &Arc<Mutex<Balance>> {
        &self.projection
    }

    fn handler(&self) -> &Arc<ProjectionReadModelHandler> {
        &self.handler
    }
}

fn build_services() -> (ProjectionEventSvc, ProjectionReadModelSvc) {
    let balance = Arc::new(Mutex::new(Balance::default()));
    let event_svc = ProjectionEventSvc {
        projection: Arc::clone(&balance),
        handler: Arc::new(ProjectionEventHandler {
            projection: Arc::clone(&balance),
        }),
    };
    let read_model_svc = ProjectionReadModelSvc {
        projection: Arc::clone(&balance),
        handler: Arc::new(ProjectionReadModelHandler {
            projection: Arc::clone(&balance),
        }),
    };
    (event_svc, read_model_svc)
}

async fn run_apply(svc: &ProjectionEventSvc, events: Vec<Credited>) -> Result<usize, HandlerError> {
    let security = SecurityContext::unauthenticated();
    let bus = DirectCommandBus;
    let observer = StdObserveFactory::noop_observer_context();
    let ctx = HandlerContext {
        security: &security,
        commands: &bus,
        observer: observer.as_ref(),
    };
    svc.handler()
        .execute(HandlerExecutionRequest {
            req: ProjectionEventRequest { events },
            ctx: &ctx,
        })
        .await
        .map(|resp| resp.applied)
}

async fn run_read_model(svc: &ProjectionReadModelSvc) -> Result<u64, HandlerError> {
    let security = SecurityContext::unauthenticated();
    let bus = DirectCommandBus;
    let observer = StdObserveFactory::noop_observer_context();
    let ctx = HandlerContext {
        security: &security,
        commands: &bus,
        observer: observer.as_ref(),
    };
    svc.handler()
        .execute(HandlerExecutionRequest {
            req: ProjectionReadModelRequestWrapper,
            ctx: &ctx,
        })
        .await
        .map(|resp| resp.read_model)
}

/// Generic over `ProjectionSvc<P>` specifically (not `Service<Mutex<P>>`) -- proves the blanket
/// impl in `projection_svc.rs` actually grants
/// `ProjectionEventSvc: ProjectionSvc<Balance>`, not just `Service<Mutex<Balance>>`.
fn assert_projection_svc<P: Projection, T: ProjectionSvc<P>>(svc: &T) -> &Arc<Mutex<P>> {
    svc.port()
}

/// @covers: Service::handler
#[tokio::test]
async fn test_event_handler_execute_events_fold_into_read_model_happy() {
    let (event_svc, _read_model_svc) = build_services();
    let applied = run_apply(&event_svc, vec![Credited { amount: 10 }, Credited { amount: 25 }])
        .await
        .unwrap();
    assert_eq!(applied, 2);
    assert_eq!(event_svc.port().lock().total, 35);
}

/// @covers: Service::handler
#[tokio::test]
async fn test_event_handler_execute_repeated_calls_accumulate_edge() {
    let (event_svc, _read_model_svc) = build_services();
    run_apply(&event_svc, vec![Credited { amount: 10 }]).await.unwrap();
    run_apply(&event_svc, vec![Credited { amount: 5 }]).await.unwrap();
    assert_eq!(event_svc.port().lock().total, 15);
    assert_eq!(event_svc.port().lock().apply_count, 2);
}

/// @covers: Service::handler
#[tokio::test]
async fn test_event_handler_execute_empty_events_returns_error_error() {
    let (event_svc, _read_model_svc) = build_services();
    let result = run_apply(&event_svc, vec![]).await;
    assert!(result.is_err());
}

/// @covers: Service::handler
#[tokio::test]
async fn test_read_model_handler_execute_fresh_projection_returns_default_happy() {
    let (_event_svc, read_model_svc) = build_services();
    let total = run_read_model(&read_model_svc).await.unwrap();
    assert_eq!(total, 0);
}

/// @covers: Service::port
#[tokio::test]
async fn test_event_and_read_model_svc_share_the_same_underlying_projection_edge() {
    let (event_svc, read_model_svc) = build_services();
    // applied only through EventSvc's handler()...
    run_apply(&event_svc, vec![Credited { amount: 7 }]).await.unwrap();
    // ...and visible through ReadModelSvc's handler(), proving both Service pairings share the
    // SAME underlying Mutex<Projection> instance, not two independent copies.
    let total = run_read_model(&read_model_svc).await.unwrap();
    assert_eq!(total, 7);
}

/// @covers: Service::handler
#[tokio::test]
async fn test_event_handler_execute_event_satisfies_domain_event_contract_edge() {
    // Directly exercises `edge_application_event_api::DomainEvent` -- `Credited` is both the
    // `ProjectionEvent` the handler folds and a real `DomainEvent`, proving events flowing
    // through the projection wiring genuinely satisfy the event-sourcing contract too, not
    // just ProjectionEvent's.
    use edge_application_event_api::{DomainEvent, EventTypeRequest};

    let event = Credited { amount: 10 };
    assert_eq!(
        event.event_type(EventTypeRequest).unwrap().event_type,
        "account.credited"
    );
}

/// @covers: ProjectionSvc
#[tokio::test]
async fn test_projection_svc_blanket_impl_grants_bound_from_service_edge() {
    let (event_svc, _read_model_svc) = build_services();
    run_apply(&event_svc, vec![Credited { amount: 3 }]).await.unwrap();

    // proves ProjectionEventSvc satisfies ProjectionSvc<Balance> specifically, via the blanket
    // impl -- not just Service<Mutex<Balance>>.
    let projection = assert_projection_svc(&event_svc);
    assert_eq!(projection.lock().total, 3);
}
