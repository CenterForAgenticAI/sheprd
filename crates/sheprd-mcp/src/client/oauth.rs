//! Native OAuth with PKCE and a loopback callback.
mod callback;
mod discovery;
mod page;
mod token;
pub use super::credential::ClientAuth;
use super::{
    Error, Owner, Result, SHEPRD, SavedCredential,
    challenge::scopes,
    destination::Destination,
    http::{read_bounded, user_agent},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
pub use callback::validate_callback_url;
use callback::{Expected, Listener};
pub(super) use page::LOGO;
use page::Outcome;
pub use page::{PageText, ReturnPage};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;
use token::{Endpoint, Identity, Reply};

const OAUTH_TIMEOUT: Duration = Duration::from_secs(180);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long to keep listening after the browser returns an error. An
/// authorization server can answer one sign-in twice, as Ory does when its
/// login step runs again (`request_forbidden`) while the first completes, so
/// the code may still follow the error.
const ERROR_GRACE: Duration = Duration::from_secs(15);

/// Sheprd's client ID for authorization servers that read a client ID metadata
/// document instead of registering clients. Published from
/// `website/site/oauth/client.json`; its redirect URI has no port because
/// RFC 8252 servers accept any port on loopback.
pub(super) const CLIENT_METADATA_URL: &str = "https://sheprd.org/oauth/client.json";

/// Discovered OAuth authorization server endpoints and the scopes to ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthMetadata {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    /// Whether the server accepts a metadata document URL as the client ID.
    pub client_metadata_document: bool,
    /// Space-separated scopes to request at registration and authorization.
    pub scope: String,
    /// Absent when the endpoints did not come from a metadata document.
    issuer: Option<String>,
    /// Whether the callback always names the issuer (RFC 9207).
    issuer_in_callback: bool,
    /// Empty when the server does not say.
    token_auth_methods: Vec<String>,
    /// Whether the server lists the scope that asks for a refresh token.
    offline_access: bool,
    /// Where tokens are taken back, if that is where they are issued.
    revocation_endpoint: Option<String>,
}

impl OAuthMetadata {
    fn new(authorization_endpoint: String, token_endpoint: String, scope: String) -> Self {
        Self {
            authorization_endpoint,
            token_endpoint,
            registration_endpoint: None,
            client_metadata_document: false,
            scope,
            issuer: None,
            issuer_in_callback: false,
            token_auth_methods: Vec::new(),
            offline_access: false,
            revocation_endpoint: None,
        }
    }
}

/// The callback a person registers for their own OAuth app, unless they choose
/// another. Below every system's range of temporary ports.
pub const CALLBACK_URL: &str = "http://127.0.0.1:17823/callback";

/// A person's own OAuth app. Everything empty means discovery decides.
#[derive(Clone, Default)]
pub struct App {
    pub client_id: Option<String>,
    pub client_secret: Option<SecretString>,
    pub client_auth: ClientAuth,
    pub scope: Option<String>,
    pub authorization_endpoint: Option<String>,
    pub token_endpoint: Option<String>,
    /// Defaults to [`CALLBACK_URL`] with a `client_id`, else a free port.
    pub callback_url: Option<String>,
    /// The discovered token endpoint the person confirmed for the secret.
    /// Discovery is the MCP server's word, so it cannot choose one alone.
    pub secret_endpoint: Option<String>,
}
impl App {
    /// Whether the client secret, if any, may go to `token_endpoint`.
    pub(crate) fn check_secret_endpoint(&self, token_endpoint: &str) -> Result<()> {
        let sent = self.client_secret.is_some() && self.client_auth != ClientAuth::None;
        // A typed endpoint is the person's own choice.
        if !sent || filled(&self.token_endpoint).is_some() {
            return Ok(());
        }
        match filled(&self.secret_endpoint) {
            Some(known) if known == token_endpoint => Ok(()),
            Some(_) => Err(Error::SignInMoved),
            None => Err(Error::SecretUnconfirmed),
        }
    }
}

/// Where discovery would send a client secret, for the person to confirm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretAddress {
    pub token_endpoint: String,
    /// What the browser opens, if the sign-in uses one.
    pub authorization_endpoint: Option<String>,
}
impl SecretAddress {
    /// Asks the MCP server at `endpoint`. Sends no client ID or secret.
    pub fn find(endpoint: &str, browser: bool) -> Result<Self> {
        Self::find_for(&SHEPRD, endpoint, browser)
    }

    /// [`Self::find`] on behalf of the app `owner`.
    pub fn find_for(owner: &Owner, endpoint: &str, browser: bool) -> Result<Self> {
        let found = discovery::find(owner.client, endpoint)?;
        Ok(Self {
            token_endpoint: found.token_endpoint()?,
            authorization_endpoint: browser
                .then(|| found.metadata())
                .transpose()?
                .map(|metadata| metadata.authorization_endpoint),
        })
    }
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// Starts a browser sign-in for the MCP server at `endpoint`. `step_up` holds
/// scopes to request beside the usual ones.
pub fn sign_in(endpoint: &str, app: &App, step_up: Option<&str>) -> Result<PendingOAuth> {
    sign_in_for(&SHEPRD, endpoint, app, step_up)
}

/// [`sign_in`] on behalf of the app `owner`.
pub fn sign_in_for(
    owner: &'static Owner,
    endpoint: &str,
    app: &App,
    step_up: Option<&str>,
) -> Result<PendingOAuth> {
    let client = filled(&app.client_id)
        .map(|id| Identity::new(id, app.client_auth, app.client_secret.clone()))
        .transpose()?;
    // First, as a busy port needs no network to find out.
    let listener =
        Listener::bind(filled(&app.callback_url).or(client.is_some().then_some(CALLBACK_URL)))?;
    let resource = discovery::resource(endpoint)?;
    let mut metadata = match (
        filled(&app.authorization_endpoint),
        filled(&app.token_endpoint),
    ) {
        (Some(authorization), Some(token)) => {
            let destination = Destination::new(Some(&resource))?;
            OAuthMetadata::new(
                destination.endpoint(authorization)?,
                destination.endpoint(token)?,
                String::new(),
            )
        }
        (None, None) => discovery::find(owner.client, endpoint)?.metadata()?,
        // Half of one server and half of another would share the code.
        _ => {
            return Err(Error::OAuth(
                "enter both the authorization and the token endpoint, or neither".into(),
            ));
        }
    };
    app.check_secret_endpoint(&metadata.token_endpoint)?;
    let own = filled(&app.scope);
    let base = own.unwrap_or(&metadata.scope);
    // Alone it would ask for less than the server's default scopes.
    let offline = own.is_none() && metadata.offline_access && !base.is_empty();
    metadata.scope = scopes([
        base,
        if offline { "offline_access" } else { "" },
        step_up.unwrap_or(""),
    ]);
    open(owner, metadata, &resource, true, client, listener)
}

/// Gets a token for the app itself. The credential has no refresh token: ask
/// again when it expires.
pub fn client_credentials(endpoint: &str, app: &App) -> Result<SavedCredential> {
    client_credentials_for(&SHEPRD, endpoint, app)
}

/// [`client_credentials`] on behalf of the app `owner`.
pub fn client_credentials_for(owner: &Owner, endpoint: &str, app: &App) -> Result<SavedCredential> {
    let id = filled(&app.client_id).ok_or(Error::ClientIdRequired)?;
    if app.client_auth == ClientAuth::None {
        return Err(Error::OAuth(
            "choose how your app sends its client secret".into(),
        ));
    }
    let client = Identity::new(id, app.client_auth, app.client_secret.clone())?;
    let resource = discovery::resource(endpoint)?;
    let (url, advertised) = match filled(&app.token_endpoint) {
        Some(url) => (
            Destination::new(Some(&resource))?.endpoint(url)?,
            String::new(),
        ),
        None => {
            let found = discovery::find(owner.client, endpoint)?;
            (found.token_endpoint()?, found.scope)
        }
    };
    app.check_secret_endpoint(&url)?;
    let scope = match filled(&app.scope) {
        Some(own) => scopes([own]),
        // There is no refresh token to ask for here.
        None => scopes(advertised.split(' ').filter(|s| *s != "offline_access")),
    };
    let mut grant = vec![
        ("grant_type", "client_credentials"),
        ("resource", resource.as_str()),
    ];
    if !scope.is_empty() {
        grant.push(("scope", &scope));
    }
    let response = Endpoint {
        resource: Some(&resource),
        custom_server: true,
        url: &url,
    }
    .request(&client, &grant)?;
    match response.status().as_u16() {
        200..=299 => {}
        status @ 400..=499 => return Err(Error::TokenRejected(status)),
        status => return Err(Error::Status(status)),
    }
    let mut credential = Reply::read(response)?.credential(&client, &url, Some(scope))?;
    if let SavedCredential::OAuth { refresh_token, .. } = &mut credential {
        *refresh_token = None;
    }
    credential.bind(endpoint.to_owned());
    Ok(credential)
}

/// Active browser OAuth sign-in waiting for the loopback callback.
pub struct PendingOAuth {
    pub authorize_url: String,
    listener: Listener,
    expected: Expected,
    verifier: SecretString,
    client: Identity,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
    custom_server: bool,
    resource: String,
    scope: String,
    page: ReturnPage,
    error_grace: Duration,
}

impl std::fmt::Debug for PendingOAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingOAuth")
            .field("redirect_uri", &self.listener.redirect_uri)
            .finish_non_exhaustive()
    }
}

pub fn agent(resource: Option<&str>, custom_server: bool) -> Result<ureq::Agent> {
    Ok(Destination::new(resource)?.agent(custom_server, HTTP_TIMEOUT))
}
pub fn metadata(
    resource: &str,
    auth_server: &str,
    scope: String,
    custom_server: bool,
) -> Result<OAuthMetadata> {
    discovery::known_server(resource, auth_server, scope, custom_server)
}

/// Starts a browser sign-in with endpoints the caller found. Registers when
/// the server allows it, and always returns to a free port.
pub fn start(
    mut metadata: OAuthMetadata,
    resource: &str,
    custom_server: bool,
    configured_client_id: Option<&str>,
) -> Result<PendingOAuth> {
    metadata.client_metadata_document &= metadata.registration_endpoint.is_none();
    let client = configured_client_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(Identity::public);
    open(
        &SHEPRD,
        metadata,
        resource,
        custom_server,
        client,
        Listener::bind(None)?,
    )
}

fn open(
    owner: &'static Owner,
    metadata: OAuthMetadata,
    resource: &str,
    custom_server: bool,
    client: Option<Identity>,
    listener: Listener,
) -> Result<PendingOAuth> {
    Destination::new(Some(resource))?
        .check_browser(&metadata.authorization_endpoint, HTTP_TIMEOUT)?;
    let client = match client {
        Some(client) => client,
        None => match owner.client_metadata {
            // The published document lists one callback path.
            Some(document) if metadata.client_metadata_document && listener.published() => {
                Identity::public(document)
            }
            _ => token::register(
                owner.name,
                resource,
                &metadata,
                &listener.redirect_uri,
                custom_server,
            )?,
        },
    };
    let verifier = random_token(32)?;
    let state = random_token(24)?;
    let challenge = pkce_challenge(&verifier);
    let mut query = vec![
        ("response_type", "code"),
        ("client_id", &client.id),
        ("redirect_uri", &listener.redirect_uri),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
        ("resource", resource),
    ];
    if !metadata.scope.is_empty() {
        query.push(("scope", &metadata.scope));
    }
    Ok(PendingOAuth {
        authorize_url: with_query(&metadata.authorization_endpoint, &query),
        resource: resource.to_owned(),
        listener,
        expected: Expected {
            state,
            issuer: metadata.issuer,
            issuer_required: metadata.issuer_in_callback,
        },
        verifier: SecretString::from(verifier),
        client,
        token_endpoint: metadata.token_endpoint,
        revocation_endpoint: metadata.revocation_endpoint,
        custom_server,
        scope: metadata.scope,
        page: ReturnPage::of(owner),
        error_grace: ERROR_GRACE,
    })
}

fn with_query(endpoint: &str, query: &[(&str, &str)]) -> String {
    let mut url = endpoint.to_owned();
    for (name, value) in query {
        if !url.contains('?') {
            url.push('?');
        } else if !url.ends_with(['?', '&']) {
            url.push('&');
        }
        url.push_str(name);
        url.push('=');
        url.push_str(&encode(value));
    }
    url
}

impl PendingOAuth {
    /// Sets what the browser shows when it returns.
    pub fn with_return_page(mut self, page: ReturnPage) -> Self {
        self.page = page;
        self
    }

    /// Shortens the wait after an error redirect, so tests need not sleep.
    #[doc(hidden)]
    pub fn with_error_grace(mut self, grace: Duration) -> Self {
        self.error_grace = grace;
        self
    }

    /// Waits for the browser redirect on the loopback socket (checking
    /// `cancelled` periodically) and exchanges the authorization code for tokens.
    pub fn wait_and_exchange(self, cancelled: impl Fn() -> bool) -> Result<SavedCredential> {
        let (code, mut browser) =
            self.listener
                .wait(&self.expected, &self.page, self.error_grace, cancelled)?;
        // The page waits for the token, so that it never claims too much.
        let result = self.exchange(&code, &self.verifier);
        let outcome = match &result {
            Ok(_) => Outcome::SignedIn,
            Err(_) => Outcome::Failed(self.page.text.no_token.clone()),
        };
        self.page.send(&mut browser, &outcome);
        result
    }

    fn exchange(&self, code: &str, verifier: &SecretString) -> Result<SavedCredential> {
        let response = Endpoint {
            resource: Some(&self.resource),
            custom_server: self.custom_server,
            url: &self.token_endpoint,
        }
        .request(
            &self.client,
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.listener.redirect_uri),
                ("code_verifier", verifier.expose_secret()),
                ("resource", &self.resource),
            ],
        )?;
        let status = response.status().as_u16();
        if !(200..=299).contains(&status) {
            return Err(Error::TokenRejected(status));
        }
        let mut credential = Reply::read(response)?.credential(
            &self.client,
            &self.token_endpoint,
            Some(self.scope.clone()),
        )?;
        if let SavedCredential::OAuth { client, .. } = &mut credential {
            client
                .revocation_endpoint
                .clone_from(&self.revocation_endpoint);
        }
        Ok(credential)
    }
}

/// How a sign-in went without a browser, for the conformance checker.
pub enum Headless {
    /// The authorization endpoint did not redirect straight back: a person
    /// has to approve in a browser.
    NeedsPerson,
    /// It redirected with a code, exchanged for this credential.
    SignedIn(Box<SavedCredential>),
}

impl PendingOAuth {
    /// Follows the authorization URL without a browser, as a server that
    /// approves on its own (a development "fake OAuth" server) allows, and
    /// exchanges the code. With `wrong_verifier`, sends a PKCE verifier that
    /// does not match, which a correct server must refuse.
    pub fn sign_in_headless(self, wrong_verifier: bool) -> Result<Headless> {
        let agent = agent(Some(&self.resource), self.custom_server)?;
        let response = agent.get(&self.authorize_url).call()?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        if !(300..=399).contains(&status)
            || location
                .split_once('?')
                .is_none_or(|(base, _)| base != self.listener.redirect_uri)
        {
            return Ok(Headless::NeedsPerson);
        }
        let url = url::Url::parse(&location)
            .map_err(|_| Error::OAuth("redirect is not a valid URL".into()))?;
        let param = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        if param("state").as_deref() != Some(self.expected.state.as_str()) {
            return Err(Error::OAuth(
                "redirect did not return the state it was sent".into(),
            ));
        }
        if !self.expected.allows_issuer(param("iss").as_deref()) {
            return Err(Error::OAuth("redirect came from another issuer".into()));
        }
        let code = param("code").ok_or_else(|| Error::OAuth("redirect carried no code".into()))?;
        let verifier = if wrong_verifier {
            SecretString::from(random_token(32)?)
        } else {
            self.verifier.clone()
        };
        Ok(Headless::SignedIn(Box::new(
            self.exchange(&code, &verifier)?,
        )))
    }
}

/// Refreshes an expired OAuth credential using its `refresh_token`.
pub fn refresh(
    credential: &SavedCredential,
    custom_server: bool,
    resource: Option<&str>,
) -> Result<SavedCredential> {
    let SavedCredential::OAuth {
        refresh_token: Some(refresh_token),
        client_id: Some(client_id),
        token_endpoint: Some(token_endpoint),
        client: saved,
        tenant,
        email,
        api_url,
        ..
    } = credential
    else {
        return Err(Error::Authentication);
    };
    let configured = resource.or(api_url.as_deref());
    let url = Destination::new(configured)?.endpoint(token_endpoint)?;
    let client = Identity::new(client_id, saved.auth, saved.secret.clone())?;
    let named = resource.map(discovery::resource).transpose()?;
    let mut grant = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.expose_secret()),
    ];
    if let Some(named) = &named {
        grant.push(("resource", named));
    }
    let response = Endpoint {
        resource: configured,
        custom_server,
        url: &url,
    }
    .request(&client, &grant)?;
    if !response.status().is_success() {
        return Err(Error::Authentication);
    }
    let mut fresh = Reply::read(response)?.credential(&client, &url, saved.scope.clone())?;
    if let SavedCredential::OAuth {
        refresh_token: rotated,
        client,
        tenant: new_tenant,
        email: new_email,
        api_url: new_api_url,
        ..
    } = &mut fresh
    {
        rotated.get_or_insert_with(|| refresh_token.clone());
        client.step_up.clone_from(&saved.step_up);
        client
            .revocation_endpoint
            .clone_from(&saved.revocation_endpoint);
        new_tenant.clone_from(tenant);
        new_email.clone_from(email);
        new_api_url.clone_from(api_url);
    }
    Ok(fresh)
}

/// Tells the server that issued `credential` for the MCP server at `endpoint`
/// to stop taking it (RFC 7009). Asks only where that server said when the
/// person signed in: what the MCP server says now could name another place.
/// `false` if it said nowhere, and for an app with a client secret, which goes
/// only to the token endpoint the person confirmed.
pub fn revoke(endpoint: &str, credential: &SavedCredential) -> Result<bool> {
    let SavedCredential::OAuth {
        access_token,
        refresh_token,
        client_id: Some(client_id),
        token_endpoint: Some(token_endpoint),
        client: saved,
        ..
    } = credential
    else {
        return Ok(false);
    };
    let Some(url) = &saved.revocation_endpoint else {
        return Ok(false);
    };
    if saved.secret.is_some() || !discovery::same_origin(url, token_endpoint) {
        return Ok(false);
    }
    let resource = discovery::resource(endpoint)?;
    let url = Destination::new(Some(&resource))?.endpoint(url)?;
    let client = Identity::public(client_id);
    // The refresh token first: it outlives the other.
    let refresh = refresh_token.iter().map(|token| (token, "refresh_token"));
    for (token, kind) in refresh.chain([(access_token, "access_token")]) {
        let response = Endpoint {
            resource: Some(&resource),
            custom_server: true,
            url: &url,
        }
        .request(
            &client,
            &[("token", token.expose_secret()), ("token_type_hint", kind)],
        )?;
        if !response.status().is_success() {
            return Err(Error::Status(response.status().as_u16()));
        }
    }
    Ok(true)
}

pub fn fetch_json(agent: &ureq::Agent, url: &str) -> Result<Value> {
    fetch_json_as(SHEPRD.client, agent, url)
}

/// [`fetch_json`] as the app `client`.
fn fetch_json_as(client: &str, agent: &ureq::Agent, url: &str) -> Result<Value> {
    let response = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", user_agent(client))
        .call()?;
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(Error::Status(status));
    }
    let bytes = read_bounded(response)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Computes an RFC 7636 S256 PKCE code challenge from `verifier`.
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn random_token(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| Error::OAuth(format!("randomness unavailable: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

fn encode(raw: &str) -> String {
    utf8_percent_encode(raw, NON_ALPHANUMERIC).to_string()
}

#[cfg(test)]
mod tests;
