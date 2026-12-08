use tiny_http::{Header, Response};

const PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Lynn · ChatGPT sign-in</title>
<style>
:root { color-scheme: light; font-family: "Segoe UI", system-ui, sans-serif; color: #302636; background: #f1e9f0; }
* { box-sizing: border-box; }
body { margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 22px; }
main { width: min(100%, 31rem); border: 1px solid #e2d3e0; border-radius: 26px; background: #fffbfd; padding: clamp(26px, 7vw, 48px); box-shadow: 0 20px 65px #47304714; }
.brand { margin: 0 0 1.6rem; font: 2.65rem/.94 Georgia, serif; letter-spacing: -.06em; color: #4c3155; }
.brand::after { content: ""; display: block; width: 1.35rem; margin-top: .7rem; height: 2px; background: #a34462; border-radius: 5px; }
h1 { font-size: clamp(1.45rem, 6vw, 1.9rem); letter-spacing: -.04em; margin: 0 0 .65rem; }
p { font-size: .98rem; color: #645669; line-height: 1.55; margin: 0; }
.next { margin-top: 1.35rem; font-size: .86rem; background: #f4edf4; padding: .7rem .8rem; border-radius: 10px; }
</style>
<script>history.replaceState(null, "", location.pathname);</script>
</head><body><main>
<p class="brand">Lynn</p>
<h1>%HEADING%</h1>
<p>%DETAIL%</p>
<p class="next">You can close this browser tab.</p>
</main></body></html>"#;

pub fn response(accepted: bool) -> Response<std::io::Cursor<Vec<u8>>> {
    let (heading, detail) = if accepted {
        ("Return to Lynn", "The browser step is complete. Lynn will finish checking your ChatGPT connection in the app.")
    } else {
        (
            "Sign-in didn’t finish",
            "Return to Lynn to review what happened or try connecting your ChatGPT account again.",
        )
    };
    let body = PAGE
        .replace("%HEADING%", heading)
        .replace("%DETAIL%", detail);
    let header = |name, value| Header::from_bytes(name, value).expect("valid callback header");
    Response::from_string(body)
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-ixzo+owSEfJWq9z0HJaxCJAlk3mRYZRq9JaxhZ3hBmA='; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"))
}
