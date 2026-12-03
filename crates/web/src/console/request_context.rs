//! Transport-derived browser context for direct and trusted-ingress listeners.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};

use admin::application::prepare_access_form::PrepareAccessForm;
use admin::domain::secrets::SecretBytes;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::{ConsoleServices, auth};
use crate::security::{CookieKind, CookieSecurityPolicy, CsrfContext};

/// Exact transport peers on the operator-controlled private backend. No range defaults.
#[derive(Clone)]
pub struct TrustedProxyPeers(BTreeSet<IpAddr>);

#[derive(Clone, Copy)]
pub(crate) struct VerifiedClientIp(pub(crate) IpAddr);

impl TrustedProxyPeers {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let mut peers = BTreeSet::new();
        for item in value.split(',') {
            let ip = item.parse::<IpAddr>().ok()?.to_canonical();
            if ip.is_unspecified()
                || ip.is_multicast()
                || ip == std::net::Ipv4Addr::BROADCAST
                || !peers.insert(ip)
            {
                return None;
            }
        }
        Some(Self(peers))
    }
}

/// Reject requests before routing unless the configured TCP peer supplies a single IP.
pub async fn require_ingress(
    State(peers): State<TrustedProxyPeers>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    let Some(ConnectInfo(peer)) = request.extensions().get::<ConnectInfo<SocketAddr>>() else {
        return refused();
    };
    if !peers.0.contains(&peer.ip().to_canonical()) {
        return refused();
    }
    let mut values = request.headers().get_all("x-real-ip").iter();
    let Some(ip) = values
        .next()
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
    else {
        return refused();
    };
    if values.next().is_some()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip == std::net::Ipv4Addr::BROADCAST
    {
        return refused();
    }
    request.extensions_mut().insert(VerifiedClientIp(ip));
    next.run(request).await
}

#[derive(Clone)]
pub struct BrowserContextState {
    pub services: ConsoleServices,
    pub cookies: CookieSecurityPolicy,
}

/// Install browser-derived CSRF and socket-derived abuse-limit identity.
/// Forwarded headers are deliberately not transport authority.
pub async fn browser_context(
    State(state): State<BrowserContextState>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    request.extensions_mut().remove::<CsrfContext>();
    request.extensions_mut().remove::<auth::OriginBinding>();
    let service = PrepareAccessForm {
        authenticator: state.services.authenticator.as_ref(),
    };
    if let Some(browser) = auth::cookie(
        request.headers(),
        CookieKind::PrimaryCeremony.cookie_name(state.cookies),
    ) {
        let result = service
            .browser_bound(SecretBytes::new(browser.as_bytes().to_vec()))
            .await;
        let Ok(form) = result else {
            return refused();
        };
        let Ok(csrf) = String::from_utf8(form.csrf.expose().to_vec()) else {
            return refused();
        };
        request.extensions_mut().insert(CsrfContext::new(csrf));
    }
    if !matches!(
        request.method().as_str(),
        "GET" | "HEAD" | "OPTIONS" | "TRACE"
    ) {
        let Some(ConnectInfo(peer)) = request.extensions().get::<ConnectInfo<SocketAddr>>() else {
            return refused();
        };
        let ip = request
            .extensions()
            .get::<VerifiedClientIp>()
            .map_or_else(|| peer.ip().to_canonical(), |client| client.0);
        let Ok(origin) = service.network_origin(ip).await else {
            return refused();
        };
        request.extensions_mut().insert(auth::OriginBinding(origin));
    }
    next.run(request).await
}

fn refused() -> Response {
    (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")]).into_response()
}
