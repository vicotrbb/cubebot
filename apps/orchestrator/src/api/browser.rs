use crate::identity::{Identity, IdentityError, Role};
use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, HeaderValue, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};

pub(super) fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, IdentityError> {
    let mut found = None;
    for header in headers.get_all("cookie") {
        for item in header
            .to_str()
            .map_err(|_| IdentityError::Unauthorized)?
            .split(';')
        {
            if let Some((key, value)) = item.trim().split_once('=')
                && key == name
            {
                if found.is_some() {
                    return Err(IdentityError::Unauthorized);
                }
                found = Some(value);
            }
        }
    }
    found.ok_or(IdentityError::Unauthorized)
}

fn session_name(identity: &Identity) -> &'static str {
    if identity
        .browser_origin
        .as_deref()
        .is_some_and(|origin| origin.starts_with("https://"))
    {
        "__Host-cubebot_session"
    } else {
        "cubebot_session"
    }
}

pub(super) fn credential<'a>(
    identity: &Identity,
    headers: &'a HeaderMap,
) -> Result<&'a str, IdentityError> {
    // A present but malformed header never falls back to the cookie.
    if headers.contains_key("authorization") {
        return super::bearer(headers).ok_or(IdentityError::Unauthorized);
    }
    identity
        .browser_origin
        .as_ref()
        .ok_or(IdentityError::Unauthorized)?;
    cookie(headers, session_name(identity))
}

pub(super) fn session_cookie(identity: &Identity, token: &str, age: i32) -> Option<String> {
    let origin = identity.browser_origin.as_ref()?;
    let secure = if origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    Some(format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}",
        session_name(identity)
    ))
}

pub(super) fn set_session(
    mut response: Response,
    identity: &Identity,
    token: &str,
    age: i32,
) -> Response {
    if let Some(cookie) = session_cookie(identity, token, age)
        && let Ok(value) = HeaderValue::from_str(&cookie)
    {
        response.headers_mut().append("set-cookie", value);
    }
    response
}

pub(super) async fn csrf(
    State(identity): State<Identity>,
    request: Request,
    next: Next,
) -> Response {
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    let cookie_auth = request.headers().contains_key("cookie")
        && !request.headers().contains_key("authorization");
    if !safe && cookie_auth {
        let origin = request
            .headers()
            .get("origin")
            .and_then(|value| value.to_str().ok());
        if origin.is_none() || origin != identity.browser_origin.as_deref() {
            return IdentityError::Forbidden.into_response();
        }
    }
    next.run(request).await
}

/// What an auditor may still change: their own profile, sign-in, preferences, read marks and
/// devices. Asking why someone has access only reads. Everything else is refused, so a new route
/// is closed to auditors until it is added here.
const AUDITOR_WRITES: [&str; 24] = [
    "/api/activity/read",
    "/api/broadcasts/read",
    "/api/conversations/{conversation}/read",
    "/api/hooks/{routine}",
    "/api/identity/access/explain",
    "/api/identity/invitations/accept",
    "/api/identity/login",
    "/api/identity/logout",
    "/api/identity/me/avatar",
    "/api/identity/me/password",
    "/api/identity/me/preferences",
    "/api/identity/me/profile",
    "/api/identity/me/sessions/{id}",
    "/api/identity/me/tokens",
    "/api/identity/me/two-factor",
    "/api/identity/me/two-factor/confirm",
    "/api/identity/me/two-factor/disable",
    "/api/identity/oidc/link",
    "/api/identity/oidc/start",
    "/api/identity/password-reset",
    "/api/identity/setup",
    "/api/push/subscriptions",
    "/api/push/test",
    "/api/rooms/{room}/read",
];

/// Joining a meeting is a GET that speaks to the agents in it.
const SPEAKING: &str = "/api/meetings/{id}/live";

pub(super) async fn auditors_read(
    State(identity): State<Identity>,
    path: Option<MatchedPath>,
    request: Request,
    next: Next,
) -> Response {
    let route = path.as_ref().map_or("", MatchedPath::as_str);
    let writes = !request.method().is_safe() || route == SPEAKING;
    if writes && !AUDITOR_WRITES.contains(&route) {
        // Whoever has no valid sign-in is for the route itself to refuse.
        let actor = super::identity::actor(&identity, request.headers()).await;
        if actor.is_ok_and(|actor| actor.role == Role::Auditor) {
            return IdentityError::Forbidden.into_response();
        }
    }
    next.run(request).await
}
