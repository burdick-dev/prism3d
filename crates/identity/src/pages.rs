//! Sign-in HTML for hosts with and without a web build.
use uuid::Uuid;

use crate::Product;

/// What the person is signing in to reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    Filament,
    Workspace,
    Library,
    Workshop,
}

impl Reason {
    /// Filament has no workshop around it, so it never names a workshop destination.
    fn of(next: &str, product: Product) -> Self {
        if matches!(product, Product::Filament) {
            return Self::Filament;
        }
        let path = next.split(['?', '#']).next().unwrap_or_default();
        let mut parts = path.trim_matches('/').split('/');
        match (parts.next(), parts.next()) {
            (Some("workspace"), _) | (Some("projects"), Some("workspace")) => Self::Workspace,
            (Some("library" | "projects"), _) => Self::Library,
            _ => Self::Workshop,
        }
    }

    fn intro(self) -> &'static str {
        match self {
            Self::Filament => "Sign in to Filament.",
            Self::Workspace => {
                "Workspace requires sign-in, even when the rest of the workshop is open."
            }
            Self::Library => {
                "Library requires sign-in, even when the rest of the workshop is open."
            }
            Self::Workshop => "Sign in to the workshop.",
        }
    }
}

// Only fixed text goes into the HTML, never the caller's return address.
fn login_intro(next: &str, product: Product) -> &'static str {
    Reason::of(next, product).intro()
}

/// React replaces the initial content of #root. A failed script download
/// should leave a useful sign-in page rather than an empty document.
pub fn login_shell(index: &str, next: &str, product: Product) -> String {
    let root = r#"<div id="root">"#;
    let intro = login_intro(next, product);
    let back = match product {
        Product::Prism3D => "Back to workshop",
        Product::Filament => "Back to Filament",
    };
    let fallback = format!(
        r#"{root}<div class="gate"><main class="gate-card">
        <h1>Sign in</h1><p>{intro}</p>
        <p>If the sign-in options don't appear, reload this page with JavaScript enabled.</p>
        <a href="/">{back}</a></main></div>"#
    );
    index.replacen(root, &fallback, 1)
}

pub fn login_page(
    providers: &[(Uuid, String)],
    error: Option<&str>,
    next: &str,
    product: Product,
) -> String {
    let intro = login_intro(next, product);
    let brand = product.name();
    let next = urlencoding::encode(next);
    let message = match error {
        Some("denied") => "<p class=\"error\">The provider did not sign you in.</p>",
        Some("unavailable") => "<p class=\"error\">The provider could not be reached.</p>",
        Some("unknown") => {
            "<p class=\"error\">That account is not recognized. Ask an Admin for an \
             invite code, and enter it in the web app.</p>"
        }
        Some("setup") => {
            "<p class=\"error\">No one has signed in yet. Signing in with the setup \
             code needs the web app, and this server was started without it.</p>"
        }
        _ => "",
    };
    let links = if error == Some("setup") {
        String::new()
    } else if providers.is_empty() {
        "<p>No identity providers are enabled.</p>".to_string()
    } else {
        providers
            .iter()
            .map(|(id, name)| {
                format!(
                    "<a href=\"/login/start?provider={id}&next={next}\">{name}</a>",
                    name = escape(name)
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Sign in · {brand}</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; min-height: 100vh; display: grid; place-items: center;
    font: 16px/1.45 ui-sans-serif, system-ui, sans-serif; background: #f3f0e8; color: #1d1a16; }}
  main {{ width: min(24rem, calc(100% - 2rem)); }}
  h1 {{ font-size: 1.5rem; font-weight: 650; margin: 0 0 0.35rem; }}
  .lede {{ margin: 0 0 1.25rem; color: #5e584e; }}
  a {{ display: block; margin: 0.5rem 0; padding: 0.75rem 1rem; border-radius: 0.7rem;
    background: #1d1a16; color: #f7f4ee; text-align: center; text-decoration: none; }}
  .error {{ margin: 0 0 1rem; color: #8d2f2a; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #161411; color: #f3f0e8; }}
    .lede {{ color: #b7b0a4; }}
    .error {{ color: #ffb4ab; }}
    a {{ background: #f3f0e8; color: #161411; }}
  }}
</style>
</head>
<body>
<main>
  <h1>{brand}</h1>
  <p class="lede">{intro}</p>
  {message}
  {links}
</main>
</body>
</html>"#
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_filament_login_never_promises_workshop_destinations() {
        for next in [
            "/workspace",
            "/projects/workspace",
            "/library",
            "/projects",
            "/",
        ] {
            assert_eq!(Reason::of(next, Product::Filament), Reason::Filament);
        }
        assert_eq!(
            Reason::of("/workspace", Product::Prism3D),
            Reason::Workspace
        );
    }
}
