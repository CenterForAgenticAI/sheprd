//! Finds where an MCP server signs people in: its Bearer challenge, protected
//! resource metadata (RFC 9728), then authorization server metadata (RFC 8414
//! or OpenID Connect). Servers from before resource metadata are their own
//! authorization server.
use super::{Error, OAuthMetadata, Result, agent, fetch_json};
use crate::client::{
    challenge::{Bearer, scopes},
    destination::Destination,
    http,
};
use serde_json::{Value, json};
use url::Url;

const RESOURCE: &str = "oauth-protected-resource";
const SERVER: &str = "oauth-authorization-server";
const OPENID: &str = "openid-configuration";

/// What discovery learned about the MCP server at one endpoint.
pub(super) struct Found {
    /// Scopes from the challenge, else the resource metadata. May be empty.
    pub scope: String,
    destination: Destination,
    server: Server,
}

enum Server {
    Described(Value),
    /// No metadata at all: the 2025-03-26 default paths at this origin.
    Undescribed(String),
}

impl Found {
    pub(super) fn token_endpoint(&self) -> Result<String> {
        match &self.server {
            Server::Described(document) => required(&self.destination, document, "token_endpoint"),
            Server::Undescribed(origin) => self.destination.endpoint(&format!("{origin}/token")),
        }
    }

    /// Where the server that issues tokens at `token_endpoint` takes them
    /// back. Only on that same origin: discovery is the MCP server's word, so
    /// it must not say where else a token goes.
    pub(super) fn revocation_endpoint(&self, token_endpoint: &str) -> Result<Option<String>> {
        let Server::Described(document) = &self.server else {
            return Ok(None);
        };
        let Some(url) = document["revocation_endpoint"].as_str() else {
            return Ok(None);
        };
        if self.token_endpoint()? != token_endpoint || origin(url)? != origin(token_endpoint)? {
            return Ok(None);
        }
        self.destination.endpoint(url).map(Some)
    }

    pub(super) fn metadata(&self) -> Result<OAuthMetadata> {
        match &self.server {
            Server::Described(document) => {
                read_metadata(&self.destination, document, self.scope.clone())
            }
            Server::Undescribed(origin) => {
                let at = |path| self.destination.endpoint(&format!("{origin}/{path}"));
                Ok(OAuthMetadata {
                    registration_endpoint: Some(at("register")?),
                    ..OAuthMetadata::new(at("authorize")?, at("token")?, self.scope.clone())
                })
            }
        }
    }
}

/// The endpoint without its query, as it names itself in OAuth requests.
pub(super) fn resource(endpoint: &str) -> Result<String> {
    let endpoint = endpoint.trim();
    if endpoint.contains('#') {
        return Err(Error::InvalidApiUrl);
    }
    Ok(endpoint
        .split_once('?')
        .map_or(endpoint, |(base, _)| base)
        .to_owned())
}

/// Asks as the app `client`.
pub(super) fn find(client: &str, endpoint: &str) -> Result<Found> {
    let resource = resource(endpoint)?;
    let destination = Destination::new(Some(&resource))?;
    let agent = agent(Some(&resource), true)?;
    let challenge = probe(client, &agent, &resource)?;
    let root = origin(&resource)?;
    let root_document = well_known(&root, RESOURCE)?;

    let mut places = Vec::new();
    if let Some(url) = &challenge.resource_metadata {
        places.push(destination.endpoint(url)?);
    }
    for url in [well_known(&resource, RESOURCE)?, root_document.clone()] {
        if !places.contains(&url) {
            places.push(url);
        }
    }
    let mut described = None;
    for url in places {
        let Some(document) = document(&agent, &url, "resource")? else {
            continue;
        };
        let names = |expected: &str| {
            let named = document["resource"].as_str().unwrap_or("");
            // Only an empty path may differ, as `https://host` is `https://host/`.
            named == expected
                || matches!((Url::parse(named), Url::parse(expected)), (Ok(a), Ok(b)) if a == b)
        };
        if !names(&resource) && !(url == root_document && names(&root)) {
            return Err(Error::OAuth(
                "the server's sign-in details are for another address".into(),
            ));
        }
        described = Some(document);
        break;
    }

    let advertised = challenge.scope.as_deref().map(|scope| scopes([scope]));
    let mut scope = advertised.unwrap_or_default();
    let server = match described {
        Some(document) => {
            if scope.is_empty() {
                scope = scopes(strings(&document, "scopes_supported"));
            }
            let issuer = strings(&document, "authorization_servers")
                .next()
                .ok_or_else(|| Error::OAuth("the server names no authorization server".into()))?;
            let document = server(&agent, &destination, issuer)?.ok_or_else(|| {
                Error::OAuth("the authorization server does not describe itself".into())
            })?;
            require_issuer(&document, &[issuer])?;
            Server::Described(document)
        }
        None => match server(&agent, &destination, &root)? {
            Some(document) => {
                // Nobody spelled this issuer for us, so allow either form.
                require_issuer(&document, &[&root, &format!("{root}/")])?;
                Server::Described(document)
            }
            None => Server::Undescribed(root),
        },
    };
    Ok(Found {
        scope,
        destination,
        server,
    })
}

/// Reads the metadata of an authorization server the caller already knows.
pub(super) fn known_server(
    resource: &str,
    issuer: &str,
    scope: String,
    custom_server: bool,
) -> Result<OAuthMetadata> {
    let destination = Destination::new(Some(resource))?;
    let agent = agent(Some(resource), custom_server)?;
    destination.endpoint(issuer)?;
    let failed = |e: Error| Error::OAuth(format!("authorization server discovery failed: {e}"));
    let document = server(&agent, &destination, issuer)
        .map_err(failed)?
        .ok_or_else(|| failed(Error::Status(404)))?;
    require_issuer(&document, &[issuer])?;
    read_metadata(&destination, &document, scope)
}

/// Asks without a token. Many servers answer GET with 405, so also try the
/// first message of a session.
fn probe(client: &str, agent: &ureq::Agent, resource: &str) -> Result<Bearer> {
    let reply = agent
        .get(resource)
        .header("Accept", "text/event-stream")
        .call()?;
    if let Some(challenge) = Bearer::read(reply.headers()) {
        return Ok(challenge);
    }
    drop(reply);
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": crate::PROTOCOL_VERSIONS[0],
            "capabilities": {},
            "clientInfo": { "name": client, "version": sheprd_updater::APP_VERSION },
        },
    });
    let reply = http::post(agent, resource, None, &[], &initialize)?;
    Ok(Bearer::read(reply.headers()).unwrap_or_default())
}

/// The first metadata document the issuer publishes, not yet checked.
fn server(agent: &ureq::Agent, destination: &Destination, issuer: &str) -> Result<Option<Value>> {
    let base = destination.endpoint(issuer)?;
    let url = Url::parse(&base).map_err(|_| Error::InvalidApiUrl)?;
    if url.query().is_some() {
        return Err(Error::InvalidApiUrl);
    }
    let mut places = vec![well_known(&base, SERVER)?, well_known(&base, OPENID)?];
    if !matches!(url.path(), "" | "/") {
        places.push(format!(
            "{}/.well-known/{OPENID}",
            base.trim_end_matches('/')
        ));
    }
    for place in places {
        if let Some(document) = document(agent, &place, "issuer")? {
            return Ok(Some(document));
        }
    }
    Ok(None)
}

/// A metadata document, or `None` if nothing is published there. Servers
/// guard unknown paths, redirect them to a login page, or answer with a web
/// page, so all of those count as nothing. A server that is failing or cannot
/// be reached does not: guessing further could sign in at the wrong place.
fn document(agent: &ureq::Agent, url: &str, identifier: &str) -> Result<Option<Value>> {
    match fetch_json(agent, url) {
        Ok(document) => Ok(document[identifier].is_string().then_some(document)),
        Err(Error::Json(_)) => Ok(None),
        Err(Error::Status(status))
            if (300..500).contains(&status) && !matches!(status, 408 | 425 | 429) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn read_metadata(
    destination: &Destination,
    document: &Value,
    scope: String,
) -> Result<OAuthMetadata> {
    if document["code_challenge_methods_supported"].is_array()
        && !strings(document, "code_challenge_methods_supported").any(|m| m == "S256")
    {
        return Err(Error::OAuth(
            "the authorization server does not support PKCE with S256".into(),
        ));
    }
    Ok(OAuthMetadata {
        registration_endpoint: document["registration_endpoint"]
            .as_str()
            .map(|url| destination.endpoint(url))
            .transpose()?,
        client_metadata_document: document["client_id_metadata_document_supported"] == true,
        issuer: document["issuer"].as_str().map(str::to_owned),
        issuer_in_callback: document["authorization_response_iss_parameter_supported"] == true,
        token_auth_methods: strings(document, "token_endpoint_auth_methods_supported")
            .map(str::to_owned)
            .collect(),
        offline_access: strings(document, "scopes_supported").any(|s| s == "offline_access"),
        ..OAuthMetadata::new(
            required(destination, document, "authorization_endpoint")?,
            required(destination, document, "token_endpoint")?,
            scope,
        )
    })
}

fn required(destination: &Destination, document: &Value, field: &str) -> Result<String> {
    let url = document[field]
        .as_str()
        .ok_or_else(|| Error::OAuth(format!("missing {field}")))?;
    destination.endpoint(url)
}

fn strings<'a>(document: &'a Value, field: &str) -> impl Iterator<Item = &'a str> {
    document[field]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn require_issuer(document: &Value, expected: &[&str]) -> Result<()> {
    if !document["issuer"]
        .as_str()
        .is_some_and(|issuer| expected.contains(&issuer))
    {
        return Err(Error::OAuth(
            "the authorization server's details name another issuer".into(),
        ));
    }
    Ok(())
}

fn origin(url: &str) -> Result<String> {
    let url = Url::parse(url).map_err(|_| Error::InvalidApiUrl)?;
    Ok(url.origin().ascii_serialization())
}

fn well_known(endpoint: &str, kind: &str) -> Result<String> {
    let url = Url::parse(endpoint).map_err(|_| Error::InvalidApiUrl)?;
    Ok(format!(
        "{}/.well-known/{kind}{}",
        url.origin().ascii_serialization(),
        url.path().trim_end_matches('/')
    ))
}
