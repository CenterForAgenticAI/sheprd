//! The two approved repository identities. A transfer changes location, never
//! the version, asset, channel, or trust anchor of a request.
use super::{Error, Product, RELEASES_MAX_PAGES, Result, allowed_url, parse_version};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Repository {
    Herdr,
    Sheprd,
}

impl Repository {
    pub(super) const ALL: &[Self] = &[Self::Herdr, Self::Sheprd];

    fn path(self) -> &'static str {
        match self {
            Self::Herdr => "penso/herdr-gpui",
            Self::Sheprd => "sheprd-labs/sheprd",
        }
    }

    pub(super) fn asset(self, product: Product, version: &str, name: &str) -> String {
        format!(
            "https://github.com/{}/releases/download/{}{version}/{name}",
            self.path(),
            product.tag_prefix()
        )
    }

    /// Every tag of `product`, without its releases. Its own listing: the
    /// releases of all products share one, and a rarely released product
    /// would fall off the pages worth reading.
    pub(super) fn tags(self, product: Product) -> String {
        format!(
            "https://api.github.com/repos/{}/git/matching-refs/tags/{}",
            self.path(),
            product.tag_prefix()
        )
    }

    /// One published release of `product`.
    pub(super) fn release(self, product: Product, version: &str) -> String {
        format!(
            "https://api.github.com/repos/{}/releases/tags/{}{version}",
            self.path(),
            product.tag_prefix()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resource<'a> {
    Metadata(&'a str),
    Tags(Product),
    Asset {
        product: Product,
        version: &'a str,
        name: &'a str,
    },
}

impl Resource<'_> {
    fn url(self, repository: Repository) -> String {
        match self {
            Self::Metadata(suffix) => {
                format!(
                    "https://api.github.com/repos/{}/releases{suffix}",
                    repository.path()
                )
            }
            Self::Tags(product) => repository.tags(product),
            Self::Asset {
                product,
                version,
                name,
            } => repository.asset(product, version, name),
        }
    }
}

/// One of the two listings, or a later page of it. A page is spelled one way
/// only, so a redirect can be compared exactly.
fn is_listing(suffix: &str) -> bool {
    let Some(rest) = ["?per_page=10", "?per_page=20"]
        .iter()
        .find_map(|listing| suffix.strip_prefix(listing))
    else {
        return false;
    };
    rest.is_empty()
        || rest
            .strip_prefix("&page=")
            .is_some_and(|page| (2..=RELEASES_MAX_PAGES).any(|known| page == known.to_string()))
}

/// The releases Sheprd VM's own listing leads to, one at a time.
fn is_vm_release(suffix: &str) -> bool {
    suffix
        .strip_prefix("/tags/")
        .and_then(|tag| tag.strip_prefix(Product::Vm.tag_prefix()))
        .is_some_and(|version| parse_version(version).is_some())
}

fn resource(url: &str) -> Option<(Repository, Resource<'_>)> {
    if !allowed_url(url) {
        return None;
    }
    for &repository in Repository::ALL {
        let api = format!(
            "https://api.github.com/repos/{}/releases",
            repository.path()
        );
        if let Some(suffix) = url.strip_prefix(&api)
            && (suffix == "/latest" || is_listing(suffix) || is_vm_release(suffix))
        {
            return Some((repository, Resource::Metadata(suffix)));
        }
        if url == repository.tags(Product::Vm) {
            return Some((repository, Resource::Tags(Product::Vm)));
        }
        let download = format!(
            "https://github.com/{}/releases/download/",
            repository.path()
        );
        if let Some((tag, name)) = url
            .strip_prefix(&download)
            .and_then(|rest| rest.split_once('/'))
            && let Some((product, version)) =
                [Product::Sheprd, Product::Vm]
                    .into_iter()
                    .find_map(|product| {
                        let version = tag.strip_prefix(product.tag_prefix())?;
                        parse_version(version).map(|_| (product, version))
                    })
            && !name.is_empty()
            && name.len() <= 255
            && !matches!(name, "." | "..")
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        {
            return Some((
                repository,
                Resource::Asset {
                    product,
                    version,
                    name,
                },
            ));
        }
    }
    None
}

pub(super) fn is_metadata(url: &str) -> bool {
    matches!(
        resource(url),
        Some((_, Resource::Metadata(_) | Resource::Tags(_)))
    )
}

/// No parallel feeds or error-driven downgrade: only absence at the old
/// address permits the same resource at the new address. Never retry a body,
/// signature, authorization, rate-limit, or network failure as another feed.
pub(super) fn fetch<T>(url: &str, mut fetch: impl FnMut(&str) -> Result<T>) -> Result<T> {
    let (repository, resource) = resource(url).ok_or(Error::UntrustedUrl)?;
    match fetch(url) {
        Err(Error::HttpStatus(404)) if repository == Repository::Herdr => {
            fetch(&resource.url(Repository::Sheprd))
        }
        result => result,
    }
}

/// Validate against the ORIGINAL resource at every hop, not just the host of
/// the previous redirect. Signed CDN queries are opaque, and only asset
/// requests may reach the release CDN.
pub(super) fn redirect(original: &str, next: &str) -> Result<String> {
    let (repository, expected) = resource(original).ok_or(Error::UntrustedUrl)?;
    if !allowed_url(next) {
        return Err(Error::UntrustedUrl);
    }
    if resource(next).is_some_and(|(_, actual)| actual == expected) {
        return Ok(next.to_owned());
    }
    match expected {
        Resource::Asset { .. }
            if next.starts_with("https://release-assets.githubusercontent.com/") =>
        {
            Ok(next.to_owned())
        }
        Resource::Metadata(suffix) if repository == Repository::Herdr => {
            // GitHub's moved-repository API can return /repositories/NUMERIC_ID
            // instead of the canonical slug. Never trust/fetch an arbitrary ID:
            // re-address the same query to the explicitly approved successor.
            let id = next
                .strip_prefix("https://api.github.com/repositories/")
                .and_then(|rest| rest.strip_suffix(&format!("/releases{suffix}")));
            if id.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())) {
                Ok(expected.url(Repository::Sheprd))
            } else {
                Err(Error::UntrustedUrl)
            }
        }
        _ => Err(Error::UntrustedUrl),
    }
}

pub(super) fn initial(url: &str) -> Result<()> {
    resource(url).map(|_| ()).ok_or(Error::UntrustedUrl)
}
