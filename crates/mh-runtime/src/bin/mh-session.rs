fn main() {
    if let Err(error) = mh_runtime::sidecar::main() {
        eprintln!("mh-session: {error:#}");
        std::process::exit(1);
    }
}
