//! # edge-domain-projection
//!
//! The `Projection` port contract — CQRS read-model builder driven by domain events.

#![deny(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod api;

pub use api::MemoryProjection;
pub use api::ProjectionApplyRequest;
pub use api::ProjectionError;
pub use api::ProjectionEventDescribeRequest;
pub use api::ProjectionEventDescribeResponse;
pub use api::ProjectionReadModelRequest;
pub use api::ProjectionReadModelResponse;
pub use api::TryDrainRequest;
pub use api::TryDrainResponse;
pub use edge_application_event_api::DomainEvent;

// Promoted from saf:: -- these are api/-declared port traits/types this crate
// exposed only via saf:: upstream; api:: is this repo's only surface, so they
// move here unchanged (same symbol, same declaration site in api/).
pub use api::Projection;
pub use api::ProjectionEvent;
pub use api::ProjectionSvc;
