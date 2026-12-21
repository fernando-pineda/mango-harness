use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_protocol::{agents, chat, providers};

pub struct Runtime {
    #[allow(dead_code)]
    ctx: Ctx,
}

impl Runtime {
    pub fn new(ctx: Ctx) -> Self {
        Self { ctx }
    }
}

macro_rules! unimplemented_domain {
    ($name:ident, $cmd:ty) => {
        pub struct $name(pub std::sync::Arc<Runtime>);

        impl Domain for $name {
            type Command = $cmd;

            fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
                Box::pin(async move {
                    Err(DomainError::Internal(format!(
                        "not implemented: {command:?}"
                    )))
                })
            }
        }
    };
}

unimplemented_domain!(Chat, chat::Command);
unimplemented_domain!(Agents, agents::Command);
unimplemented_domain!(Providers, providers::Command);
