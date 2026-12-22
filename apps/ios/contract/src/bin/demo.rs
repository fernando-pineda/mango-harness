use std::{env, fs, path::Path};

fn main() {
    let dir = env::args().nth(1).expect("usage: demo <out dir>");
    fs::create_dir_all(&dir).expect("create the output dir");
    for (name, state) in [
        ("demo.json", mh_fixtures::demo()),
        ("empty.json", mh_fixtures::empty()),
    ] {
        let json = serde_json::to_string(&state).expect("state");
        fs::write(Path::new(&dir).join(name), json).expect("write demo state");
    }
}
