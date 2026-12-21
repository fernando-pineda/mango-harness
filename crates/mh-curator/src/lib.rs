use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_protocol::learning;

pub struct Service {
    #[allow(dead_code)]
    ctx: Ctx,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        Self { ctx }
    }
}

impl Domain for Service {
    type Command = learning::Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            Err(DomainError::Internal(format!(
                "not implemented: {command:?}"
            )))
        })
    }
}
