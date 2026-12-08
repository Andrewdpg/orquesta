//! Settings → Providers: the state of each harness and its login. No response carries a token; the
//! login runs on the server ([`orquesta_env::connection`]) and the UI only sees the link and the state.

use super::{Answer, Request, body};
use crate::dto::{ConnectProvider, ConnectionView, LoginCode, LoginMethod, Provider, ProviderTest};
use crate::error::Error;
use crate::server::Server;
use orquesta_core::{Discard, Discardable, take};
use orquesta_domain::harness::Harness;
use orquesta_env::connection::{self, Connection, Login, State};
use orquesta_env::harness;
use std::sync::Arc;
use std::time::Duration;

/// How long `connect` waits for the CLI to show the link before responding.
const LINK_WAIT: Duration = Duration::from_secs(20);

fn view(e: State) -> ConnectionView {
    match e {
        State::Starting => ConnectionView::Starting,
        State::Waiting { link } => ConnectionView::Waiting { link },
        State::Connected => ConnectionView::Connected,
        State::Failure { reason } => ConnectionView::Failure { reason },
    }
}

fn provider(s: &Server, a: Harness) -> Provider {
    // The login's state goes first: asking for it is what saves the token of a login that just ended,
    // and the credential read below must see it (the other way round, the answer says
    // `connected: false` next to a finished login and the page stops polling on it).
    let connection = take(&s.connections)
        .get_mut(a.name())
        .map(|c| view(c.state()));
    let credential = harness::declared_credentials(a).into_iter().next();
    let (connected, origin, error) = match credential.map(|c| c.state) {
        Some(Ok(Some(o))) => (true, Some(o.to_string()), None),
        Some(Ok(None)) | None => (false, None, None),
        Some(Err(e)) => (false, None, Some(e.to_string())),
    };
    // Display only: a login that does not resolve is offered as OAuth, as before.
    let (shape, providers) = match harness::login(a).discard(Discard::View) {
        Some(Login::ApiKey { providers, .. }) => (
            LoginMethod::ApiKey,
            providers.iter().map(|p| p.to_string()).collect(),
        ),
        _ => (LoginMethod::Oauth, vec![]),
    };
    Provider {
        harness: a,
        connected,
        origin,
        error,
        shape,
        providers,
        connection,
    }
}

pub(super) fn list(s: &Arc<Server>) -> Answer {
    Answer::json(
        harness::all()
            .into_iter()
            .map(|a| provider(s, a))
            .collect::<Vec<_>>(),
    )
}

pub(super) fn connect(s: &Arc<Server>, p: &Request, name: &str) -> Answer {
    match connect_(s, p, name) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

fn connect_(s: &Server, p: &Request, name: &str) -> Result<Provider, Error> {
    let a = name.parse::<Harness>()?;
    let request: ConnectProvider = body(&p.body, crate::error::actions::Body::ConnectionRequest)?;
    match harness::login(a)? {
        Login::ApiKey { providers, path } => {
            let prov = request.provider.unwrap_or_default();
            if !providers.contains(&prov.as_str()) {
                return Err(orquesta_env::Error::UnknownProvider {
                    harness: a.name().into(),
                    provider: prov,
                    options: providers.join(", "),
                }
                .into());
            }
            let key = request
                .key
                .filter(|c| !c.trim().is_empty())
                .ok_or(crate::error::actions::Error::MissingKey)?;
            connection::save_key(&path, &prov, &key)?;
        }
        Login::Oauth(o) => {
            let c = connection::command(a, &o)?;
            let mut x = Connection::start_login(c, o.token, Some(connection::container_name(a)))?;
            x.wait_change(LINK_WAIT);
            // Replacing a previous login cancels it when it is dropped.
            take(&s.connections).insert(a.name().to_string(), x);
        }
    }
    Ok(provider(s, a))
}

pub(super) fn code(s: &Arc<Server>, p: &Request, name: &str) -> Answer {
    let r = (|| -> Result<Provider, Error> {
        let a = name.parse::<Harness>()?;
        let request: LoginCode = body(&p.body, crate::error::actions::Body::Code)?;
        {
            let mut map = take(&s.connections);
            let x = map.get_mut(a.name()).ok_or_else(|| {
                crate::error::actions::Error::NoLoginInProgress {
                    harness: a.name().into(),
                }
            })?;
            x.code(&request.code)?;
        }
        Ok(provider(s, a))
    })();
    match r {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

pub(super) fn disconnect(s: &Arc<Server>, name: &str) -> Answer {
    let r = (|| -> Result<Provider, Error> {
        let a = name.parse::<Harness>()?;
        // Dropping the connection cancels it.
        take(&s.connections).remove(a.name());
        connection::disconnect(a)?;
        Ok(provider(s, a))
    })();
    match r {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

pub(super) fn probe(name: &str) -> Answer {
    let r = (|| -> Result<ProviderTest, Error> {
        let a = name.parse::<Harness>()?;
        Ok(match connection::probe(a)? {
            Ok(()) => ProviderTest {
                ok: true,
                reason: None,
            },
            Err(m) => ProviderTest {
                ok: false,
                reason: Some(m),
            },
        })
    })();
    match r {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}
