const SCHEME: &str = "demo:";

macro_rules! captures {
    ($($name:literal => $file:literal,)*) => {
        fn bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("assets/", $file, ".png"))),)*
                _ => None,
            }
        }

        #[cfg(test)]
        const NAMES: &[&str] = &[$($name),*];
    };
}

captures! {
    "checkout-before" => "checkout-before",
    "checkout-after" => "checkout-after",
    "onboarding" => "onboarding",
    "onboarding-mini" => "onboarding-mini",
    "matte-dark" => "matte-dark",
    "kinal-1-dark" => "kinal-1-dark",
    "kinal-2-dark" => "kinal-2-dark",
    "kinal-3-dark" => "kinal-3-dark",
    "kinal-4-dark" => "kinal-4-dark",
    "checkout-cart-dark" => "checkout-step-dark",
    "checkout-pay-dark" => "checkout-step-dark",
    "checkout-done-dark" => "checkout-done-dark",
    "rls-dark" => "rls",
    "matte-light" => "matte-light",
    "kinal-1-light" => "kinal-1-light",
    "kinal-2-light" => "kinal-2-light",
    "kinal-3-light" => "kinal-3-light",
    "kinal-4-light" => "kinal-4-light",
    "checkout-cart-light" => "checkout-step-light",
    "checkout-pay-light" => "checkout-step-light",
    "checkout-done-light" => "checkout-done-light",
    "rls-light" => "rls",
    "matte-dark-thumb" => "matte-thumb-dark",
    "matte-light-thumb" => "matte-thumb-light",
    "kinal-1-dark-thumb" => "kinal-thumb-1",
    "kinal-1-light-thumb" => "kinal-thumb-1",
    "kinal-2-dark-thumb" => "kinal-thumb-2",
    "kinal-2-light-thumb" => "kinal-thumb-2",
    "kinal-3-dark-thumb" => "kinal-thumb-3",
    "kinal-3-light-thumb" => "kinal-thumb-3",
    "checkout-cart-dark-thumb" => "checkout-thumb",
    "checkout-cart-light-thumb" => "checkout-thumb",
    "checkout-pay-dark-thumb" => "checkout-thumb-last",
    "checkout-pay-light-thumb" => "checkout-thumb-last",
    "rls-dark-thumb" => "rls-thumb",
    "rls-light-thumb" => "rls-thumb",
}

pub fn capture(path: &str) -> Option<&'static [u8]> {
    path.strip_prefix(SCHEME).and_then(bytes)
}

pub fn thumbnail(path: &str) -> Option<String> {
    let thumb = format!("{path}-thumb");
    capture(&thumb).map(|_| thumb)
}

pub fn miniature(path: &str) -> String {
    format!("{path}-mini")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capture_the_fixtures_name_is_bundled() {
        let demo = mh_fixtures::demo();
        let screens = demo.journeys.journeys.iter().flat_map(|j| &j.screens);
        for path in screens.flat_map(|s| [&s.dark, &s.light]).flatten() {
            assert!(capture(path).is_some(), "{path}");
        }
        for journey in &demo.journeys.journeys {
            for screen in journey.screens.iter().take(3) {
                assert!(thumbnail(screen.dark.as_ref().unwrap()).is_some());
                assert!(thumbnail(screen.light.as_ref().unwrap()).is_some());
            }
        }
        for session in &demo.browser.sessions {
            assert!(capture(&session.stream_path).is_some());
            assert!(capture(&miniature(&session.stream_path)).is_some());
        }
    }

    #[test]
    fn captures_are_png_files_and_other_paths_are_not_demo() {
        for name in NAMES {
            assert!(bytes(name).unwrap().starts_with(b"\x89PNG"), "{name}");
        }
        assert!(capture("/v1/journeys/a.png").is_none());
        assert!(thumbnail("/v1/journeys/a.png").is_none());
    }
}
