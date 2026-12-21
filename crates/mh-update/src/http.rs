use std::io::Read;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(30);

pub fn get(url: &str, token: Option<&str>) -> Result<Box<dyn Read + Send>, ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(PATIENCE))
        .timeout_recv_response(Some(PATIENCE))
        .timeout_per_read(Some(PATIENCE))
        .build()
        .into();
    let mut request = agent.get(url);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    Ok(Box::new(request.call()?.into_body().into_reader()))
}
