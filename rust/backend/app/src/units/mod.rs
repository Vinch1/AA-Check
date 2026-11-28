//! Pure Rust HTTP routing. The front door owns every route; no request is sent to the original.

use axum::Router;

mod auth;
mod domain;
mod image;
mod spring;
mod ws;

pub fn router() -> Router<()> {
    Router::new().fallback(spring::handle)
}
