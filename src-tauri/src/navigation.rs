//! Main-frame navigation guard.
//!
//! Installed as a small Tauri plugin so it applies to the window declared in
//! `tauri.conf.json` without moving window creation into `setup`. A navigation
//! that this guard rejects leaves the webview on its current document.

use tauri::{plugin::TauriPlugin, Runtime, Url};

/// Whether a main-frame navigation may proceed.
///
/// The window may only stay on content Heron itself serves:
/// - the `tauri` custom protocol used on Linux and macOS;
/// - `http(s)://tauri.localhost`, the origin wry uses for that protocol on
///   Windows and Android (and therefore also the origin of a same-window
///   reload there);
/// - the Vite dev server on `http://localhost:<port>`, and only when `dev` is
///   true (debug builds). Release builds never allow a remote origin.
pub fn navigation_allowed_for(url: &Url, dev: bool) -> bool {
    match url.scheme() {
        "tauri" => true,
        "http" | "https" => {
            let host = url.host_str();
            host == Some("tauri.localhost")
                || (dev && url.scheme() == "http" && host == Some("localhost"))
        }
        _ => false,
    }
}

/// [`navigation_allowed_for`] with this build's development flag.
pub fn navigation_allowed(url: &Url) -> bool {
    navigation_allowed_for(url, cfg!(debug_assertions))
}

/// The plugin that applies [`navigation_allowed`] to every app webview.
pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("heron-navigation-guard")
        .on_navigation(|_webview, url| navigation_allowed(url))
        .build()
}

#[cfg(test)]
mod tests {
    use super::navigation_allowed_for;

    fn url(value: &str) -> tauri::Url {
        tauri::Url::parse(value).unwrap()
    }

    #[test]
    fn allows_the_app_protocol_in_both_modes() {
        for dev in [false, true] {
            assert!(navigation_allowed_for(&url("tauri://localhost/"), dev));
            assert!(navigation_allowed_for(
                &url("tauri://localhost/index.html#/workspace"),
                dev
            ));
            // The Windows/Android custom-protocol workaround origin, which is
            // also where a same-window reload goes.
            assert!(navigation_allowed_for(&url("http://tauri.localhost/"), dev));
            assert!(navigation_allowed_for(
                &url("https://tauri.localhost/index.html"),
                dev
            ));
            // WHATWG parsing lower-cases the host, so the upper-case spelling
            // names the same origin and is deliberately allowed.
            assert!(navigation_allowed_for(
                &url("https://TAURI.LOCALHOST/"),
                dev
            ));
        }
    }

    #[test]
    fn allows_localhost_only_with_the_development_flag() {
        assert!(navigation_allowed_for(&url("http://localhost:1420/"), true));
        assert!(navigation_allowed_for(
            &url("http://localhost:1477/#/project"),
            true
        ));
        assert!(!navigation_allowed_for(
            &url("http://localhost:1420/"),
            false
        ));
        assert!(!navigation_allowed_for(
            &url("http://localhost:1477/"),
            false
        ));
        // Only the http scheme is the Vite dev server.
        assert!(!navigation_allowed_for(
            &url("https://localhost:1420/"),
            true
        ));
        assert!(!navigation_allowed_for(
            &url("http://127.0.0.1:1420/"),
            true
        ));
    }

    #[test]
    fn rejects_remote_and_non_web_origins_in_both_modes() {
        for dev in [false, true] {
            assert!(!navigation_allowed_for(&url("https://example.com/"), dev));
            assert!(!navigation_allowed_for(&url("http://example.com/"), dev));
            assert!(!navigation_allowed_for(
                &url("https://example.com/?next=http://localhost:1420/"),
                dev
            ));
            assert!(!navigation_allowed_for(
                &url("http://localhost.evil.example/"),
                dev
            ));
            assert!(!navigation_allowed_for(
                &url("http://tauri.localhost.evil.example/"),
                dev
            ));
            // Userinfo does not change the host: this URL's host is evil.com,
            // not tauri.localhost.
            assert!(!navigation_allowed_for(
                &url("https://tauri.localhost@evil.com/"),
                dev
            ));
            // A trailing dot keeps the host string distinct from
            // tauri.localhost, so it must stay denied.
            assert!(!navigation_allowed_for(
                &url("https://tauri.localhost./"),
                dev
            ));
            assert!(!navigation_allowed_for(&url("file:///etc/passwd"), dev));
            assert!(!navigation_allowed_for(&url("javascript:alert(1)"), dev));
            assert!(!navigation_allowed_for(
                &url("data:text/html,<script>alert(1)</script>"),
                dev
            ));
            assert!(!navigation_allowed_for(&url("about:blank"), dev));
        }
    }

    #[test]
    fn invalid_port_lookalike_does_not_parse() {
        // `localhost:1477.evil.com` is an invalid port, so it never reaches the
        // predicate; the host-suffix class is covered by
        // `localhost.evil.example` above.
        assert!(tauri::Url::parse("http://localhost:1477.evil.com/").is_err());
    }
}
