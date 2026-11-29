//! Getting the web share's wildcard from an ACME CA by DNS-01: the CA asks
//! for a TXT record at `_acme-challenge.HOST.ZONE`, which only this
//! computer's relay listener can set (`sheprd_relay::client::Listener::
//! set_acme`). The key is made here and never leaves this computer.

use super::{Error, Result};
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, Identifier, NewAccount,
    NewOrder, OrderStatus, RetryPolicy,
};
use sheprd_relay::web_share::AcmeValue;
use std::{future::Future, time::Duration};

/// How long the CA may take to check the record and sign.
const POLL: RetryPolicy = RetryPolicy::new()
    .initial_delay(Duration::from_secs(2))
    .backoff(1.5)
    .timeout(Duration::from_secs(180));

/// A new certificate chain and its key, both PEM.
#[derive(Debug)]
pub(crate) struct Issued {
    pub(crate) chain: String,
    pub(crate) key: String,
}

/// Gets a certificate for `name` from the CA at `directory`, with the
/// account in `credentials` or a new one, which `keep_account` is given
/// to keep. `set_txt` publishes the DNS-01 value through the relay, and
/// clears it once done, whatever happened.
pub(crate) async fn issue<Set, Done>(
    directory: &super::Directory,
    credentials: Option<AccountCredentials>,
    keep_account: impl FnOnce(&AccountCredentials) -> Result<()>,
    name: &str,
    mut set_txt: Set,
) -> Result<Issued>
where
    Set: FnMut(Option<AcmeValue>) -> Done,
    Done: Future<Output = Result<()>>,
{
    let builder = || match &directory.root {
        Some(root) => Account::builder_with_root(root),
        None => Account::builder(),
    };
    let account = match credentials {
        Some(credentials) => builder()
            .map_err(Error::Acme)?
            .from_credentials(credentials)
            .await
            .map_err(Error::Acme)?,
        None => {
            let new = NewAccount {
                contact: &[],
                terms_of_service_agreed: true,
                only_return_existing: false,
            };
            let (account, credentials) = builder()
                .map_err(Error::Acme)?
                .create(&new, directory.url.clone(), None)
                .await
                .map_err(Error::Acme)?;
            keep_account(&credentials)?;
            account
        }
    };
    let issued = order(&account, name, &mut set_txt).await;
    // The record goes whatever happened: a stale value is no use, and the
    // relay drops it after ten minutes anyway.
    let cleared = set_txt(None).await;
    let issued = issued?;
    cleared?;
    Ok(issued)
}

async fn order<Set, Done>(account: &Account, name: &str, set_txt: &mut Set) -> Result<Issued>
where
    Set: FnMut(Option<AcmeValue>) -> Done,
    Done: Future<Output = Result<()>>,
{
    let identifiers = [Identifier::Dns(name.to_owned())];
    let mut order = account
        .new_order(&NewOrder::new(&identifiers))
        .await
        .map_err(Error::Acme)?;
    let mut authorizations = order.authorizations();
    while let Some(authorization) = authorizations.next().await {
        let mut authorization = authorization.map_err(Error::Acme)?;
        match authorization.status {
            AuthorizationStatus::Valid => continue,
            AuthorizationStatus::Pending => {}
            other => return Err(Error::Authorization(format!("{other:?}"))),
        }
        let mut challenge = authorization
            .challenge(ChallengeType::Dns01)
            .ok_or(Error::NoDnsChallenge)?;
        let value = AcmeValue::parse(&challenge.key_authorization().dns_value())
            .ok_or(Error::ChallengeValue)?;
        set_txt(Some(value)).await?;
        challenge.set_ready().await.map_err(Error::Acme)?;
    }
    match order.poll_ready(&POLL).await.map_err(Error::Acme)? {
        OrderStatus::Ready => {}
        other => return Err(Error::Authorization(format!("{other:?}"))),
    }
    let key = order.finalize().await.map_err(Error::Acme)?;
    let chain = order.poll_certificate(&POLL).await.map_err(Error::Acme)?;
    Ok(Issued { chain, key })
}
