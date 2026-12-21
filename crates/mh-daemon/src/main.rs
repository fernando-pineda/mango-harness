use std::sync::Arc;

use mh_core::{Ctx, Domain};

fn domains(ctx: &Ctx) -> axum::Router {
    let runtime = Arc::new(mh_runtime::Runtime::new(ctx.clone()));
    axum::Router::new()
        .merge(mh_runtime::Chat(runtime.clone()).routes())
        .merge(mh_runtime::Agents(runtime.clone()).routes())
        .merge(mh_runtime::Providers(runtime).routes())
        .merge(mh_curator::Service::new(ctx.clone()).routes())
        .merge(mh_connectors::Service::new(ctx.clone()).routes())
        .merge(mh_browser::Service::new(ctx.clone()).routes())
        .merge(mh_store::Service::new(ctx.clone()).routes())
        .merge(mh_journeys::Service::new(ctx.clone()).routes())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = domains;
    Ok(())
}
