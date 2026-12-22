use std::sync::{Arc, mpsc};

use mh_client::{Client, Config, Pairing};
use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (wake, woken) = mpsc::channel();
    let waker = Arc::new(move || {
        let _ = wake.send(());
    });
    let mut client = Client::connect(Config::load(ClientKind::Cli)?, waker);
    client.request_pairing();
    loop {
        woken.recv()?;
        client.poll();
        match client.pairing() {
            Pairing::Ready { link, .. } => {
                println!("{link}");
                return Ok(());
            }
            Pairing::Failed(problem) => return Err(problem.text(Lang::En).into()),
            Pairing::None | Pairing::Requested => {}
        }
    }
}
