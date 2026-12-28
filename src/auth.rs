use std::io::Write;
use std::sync::Arc;

use anyhow::Context as _;
use camino::{Utf8Path, Utf8PathBuf};
use crabrave::{
    CrabError, Crabrave,
    oauth::{OAuth2Token, OAuthScope},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Auth {
    pub access_token: String,
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
}

impl Auth {
    /// Returns `true` if the token is known to be expired (with a 60-second safety buffer).
    /// Returns `false` if no expiry info exists (treat legacy tokens as valid).
    pub fn is_expired(&self) -> bool {
        match self.expires_at {
            Some(expires_at) => chrono::Utc::now().timestamp() >= expires_at - 60,
            None => false,
        }
    }
}

/// The parts of an [`OAuth2Token`] archivr keeps. Only crabrave can construct
/// that type, and the tests need tokens that no server issued.
struct IssuedToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

impl From<OAuth2Token> for IssuedToken {
    fn from(token: OAuth2Token) -> Self {
        Self {
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            expires_in: token.expires_in,
        }
    }
}

fn compute_expires_at(token: &IssuedToken) -> Option<i64> {
    token
        .expires_in
        .map(|secs| chrono::Utc::now().timestamp() + secs as i64)
}

fn save_auth(auth: &Auth, path: &Utf8Path) -> anyhow::Result<()> {
    let data = serde_json::to_string(auth)?;

    #[cfg(unix)]
    {
        use fs_err::os::unix::fs::OpenOptionsExt as _;
        use std::io::Write as _;
        // Create the file 0600 from the start so the token is never briefly
        // world-readable, and tighten perms in case it pre-existed looser.
        let mut file = fs_err::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(data.as_bytes())?;
        use std::os::unix::fs::PermissionsExt as _;
        fs_err::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }

    #[cfg(not(unix))]
    fs_err::write(path, data)?;

    Ok(())
}

fn make_oauth_config(
    consumer_key: &str,
    consumer_secret: &str,
) -> crabrave::CrabResult<crabrave::oauth::OAuth2Config> {
    let config = crabrave::oauth::OAuth2Config::new(
        consumer_key.to_owned(),
        consumer_secret.to_owned(),
        format!("http://localhost:{}/redirect", crate::DEFAULT_CALLBACK_PORT),
        vec![OAuthScope::Basic, OAuthScope::Offline],
    )?;
    Ok(config.with_timeout(crate::api::REQUEST_TIMEOUT))
}

fn auth_from_token(token: IssuedToken, previous_refresh: Option<String>) -> Auth {
    let expires_at = compute_expires_at(&token);
    Auth {
        access_token: token.access_token,
        // Preserve the old refresh token if the server didn't issue a new one.
        refresh_token: token.refresh_token.or(previous_refresh),
        expires_at,
    }
}

/// Base URL for Tumblr's internal dashboard API
const DASHBOARD_API_URL: &str = "https://www.tumblr.com/api/v2";

/// The URL that cookies from `--cookies-file` are sent to.
const COOKIE_URL: &str = "https://www.tumblr.com";

const USER_AGENT: &str = concat!("archivr/", env!("CARGO_PKG_VERSION"));

/// The authenticated API session for a run: the current credentials, the
/// client built from them, and everything needed to rebuild that client
/// when the access token is renewed. Cheap to clone and safe to share across
/// tasks; every clone sees renewals.
#[derive(Clone)]
pub struct Session {
    inner: Arc<SessionInner>,
}

struct SessionInner {
    consumer_key: String,
    consumer_secret: String,
    auth_file_path: Utf8PathBuf,
    /// `name=value` pairs from `--cookies-file`.
    cookies: Vec<String>,
    dashboard: bool,
    http_client: reqwest::Client,
    state: parking_lot::Mutex<SessionState>,
    /// Serializes renewals. Tumblr may rotate the refresh token on use, so
    /// two tasks renewing from the same snapshot would have the loser's
    /// request fail for a token the winner just retired; waiting here (and
    /// re-checking the generation after) turns that into a no-op instead.
    renewal: tokio::sync::Semaphore,
}

struct SessionState {
    auth: Auth,
    client: Crabrave,
    /// Bumped on every adopted renewal so a renewal that raced another one
    /// can tell it lost (see [`Session::adopt`]).
    generation: u64,
}

impl Session {
    fn new(
        consumer_key: &str,
        consumer_secret: &str,
        auth: Auth,
        auth_file_path: Utf8PathBuf,
        cookies: Vec<String>,
        dashboard: bool,
    ) -> anyhow::Result<Self> {
        let client = build_client(
            consumer_key,
            consumer_secret,
            &auth.access_token,
            &cookies,
            dashboard,
        )?;
        let http_client = build_http_client(&cookies)?;
        Ok(Self {
            inner: Arc::new(SessionInner {
                consumer_key: consumer_key.to_owned(),
                consumer_secret: consumer_secret.to_owned(),
                auth_file_path,
                cookies,
                dashboard,
                http_client,
                state: parking_lot::Mutex::new(SessionState {
                    auth,
                    client,
                    generation: 0,
                }),
                renewal: tokio::sync::Semaphore::new(1),
            }),
        })
    }

    /// The HTTP client for fetching media, which needs no authorization. It
    /// sends the `--cookies-file` cookies, but not the access token.
    pub fn http_client(&self) -> reqwest::Client {
        self.inner.http_client.clone()
    }

    /// The refresh token to renew with and the generation it belongs to.
    fn snapshot(&self) -> (Option<String>, u64) {
        let state = self.inner.state.lock();
        (state.auth.refresh_token.clone(), state.generation)
    }

    /// Installs a renewed token obtained from the `generation` snapshot,
    /// rebuilding the client and persisting the credentials. Returns `false`
    /// without changing anything when another renewal was adopted in the
    /// meantime: that one's credentials are newer, and the server may
    /// already have rotated the refresh token this result was derived from.
    fn adopt(&self, generation: u64, token: IssuedToken) -> anyhow::Result<bool> {
        let mut state = self.inner.state.lock();
        if state.generation != generation {
            return Ok(false);
        }
        let auth = auth_from_token(token, state.auth.refresh_token.clone());
        let client = build_client(
            &self.inner.consumer_key,
            &self.inner.consumer_secret,
            &auth.access_token,
            &self.inner.cookies,
            self.inner.dashboard,
        )?;
        // The server has already retired the old refresh token by now, so the
        // new credentials are used for this run even if they can't be saved;
        // the failure costs an interactive sign-in next run, not this backup.
        if let Err(e) = save_auth(&auth, &self.inner.auth_file_path) {
            log::warn!(
                "could not save the renewed credentials to {}: {e:#}",
                self.inner.auth_file_path
            );
        }
        state.auth = auth;
        state.client = client;
        state.generation += 1;
        Ok(true)
    }

    /// Renews the credentials unless they have already been renewed since
    /// the `observed` generation was read. Single-flight: a caller that
    /// waited behind another renewal finds the generation advanced and
    /// returns without contacting the server. `Ok(false)` when there is no
    /// refresh token to renew with.
    async fn renew_from(&self, observed: u64) -> anyhow::Result<bool> {
        let _permit = self
            .inner
            .renewal
            .acquire()
            .await
            .map_err(|_closed| anyhow::anyhow!("renewal gate closed"))?;
        let (refresh_token, generation) = self.snapshot();
        if generation != observed {
            log::info!("access token already renewed by a concurrent request");
            return Ok(true);
        }
        let Some(refresh_token) = refresh_token else {
            return Ok(false);
        };
        let oauth_config =
            make_oauth_config(&self.inner.consumer_key, &self.inner.consumer_secret)?;
        let token = oauth_config
            .refresh_access_token(refresh_token)
            .await
            .map_err(anyhow::Error::new)
            .context(
                "the access token has expired and could not be refreshed; \
                 run again with --reauth to sign in afresh",
            )?;
        self.adopt(generation, token.into())?;
        log::info!("access token renewed");
        Ok(true)
    }
}

impl crate::api::ClientSource for Session {
    fn client(&self) -> Crabrave {
        self.inner.state.lock().client.clone()
    }

    fn is_expired(&self) -> bool {
        self.inner.state.lock().auth.is_expired()
    }

    async fn refresh(&self) -> anyhow::Result<bool> {
        let (_, observed) = self.snapshot();
        self.renew_from(observed).await
    }
}

fn build_client(
    consumer_key: &str,
    consumer_secret: &str,
    access_token: &str,
    cookies: &[String],
    dashboard: bool,
) -> anyhow::Result<Crabrave> {
    let mut builder = Crabrave::builder()
        .consumer_key(consumer_key.to_owned())
        .consumer_secret(consumer_secret.to_owned())
        .access_token(access_token);

    for cookie in cookies {
        builder = builder.add_cookie(cookie, COOKIE_URL);
    }

    if dashboard {
        builder = builder.base_url(DASHBOARD_API_URL);
    }

    let client = builder.build()?;
    Ok(client)
}

fn build_http_client(cookies: &[String]) -> anyhow::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().user_agent(USER_AGENT);
    if !cookies.is_empty() {
        builder = builder.cookie_provider(Arc::new(cookie_jar(cookies)?));
    }
    builder.build().context("setting up the HTTP client")
}

fn cookie_jar(cookies: &[String]) -> anyhow::Result<reqwest::cookie::Jar> {
    let url: url::Url = COOKIE_URL.parse()?;
    let jar = reqwest::cookie::Jar::default();
    for cookie in cookies {
        jar.add_cookie_str(cookie, &url);
    }
    Ok(jar)
}

async fn interactive_auth(
    consumer_key: &str,
    consumer_secret: &str,
    auth_file_path: &Utf8Path,
    headless: bool,
) -> anyhow::Result<Auth> {
    let oauth_config = make_oauth_config(consumer_key, consumer_secret)?;
    let (auth_url, csrf_token) = oauth_config.authorize_url();

    // Always print the URL to stdout so headless/no-RUST_LOG users can see it
    writeln!(
        std::io::stdout(),
        "Please navigate to this URL to authenticate:\n  {auth_url}"
    )?;

    let (code, state) = if headless {
        let url = crate::read_callback_url_from_stdin()?;
        crate::parse_code_from_url(&url)?
    } else {
        match open::that(auth_url.as_str()) {
            Ok(()) => log::debug!("opened browser for authentication"),
            Err(_e) => log::debug!("could not open browser automatically"),
        }
        crate::capture_callback(&csrf_token).await?
    };

    // Verify CSRF state parameter. Tumblr always echoes `state`, so a callback
    // without one cannot be a genuine redirect — treat it as hostile rather
    // than skipping verification.
    match state {
        Some(ref s) if *s != csrf_token => {
            return Err(crate::ArchivrError::CsrfMismatch {
                expected: csrf_token,
                actual: s.clone(),
            }
            .into());
        }
        None => return Err(crate::ArchivrError::MissingCsrfState.into()),
        Some(_) => {}
    }

    let auth = auth_from_token(oauth_config.exchange_code(code).await?.into(), None);
    save_auth(&auth, auth_file_path)?;
    Ok(auth)
}

/// Parses a Netscape/Mozilla-format cookie file into `name=value` pairs,
/// keeping only Tumblr's cookies.
///
/// The format is tab-separated with fields:
/// `domain \t include_subdomains \t path \t secure \t expiry \t name \t value`
///
/// Lines starting with `#` are comments and blank lines are skipped.
fn parse_cookie_file(path: &Utf8Path) -> anyhow::Result<Vec<String>> {
    let contents = fs_err::read_to_string(path)?;
    let mut cookies = Vec::new();

    for (lineno, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        // HttpOnly cookies are encoded with a `#HttpOnly_` marker on the domain
        // field; strip it so they aren't mistaken for comment lines and dropped.
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.starts_with('#') {
            continue;
        }

        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 {
            // Identify the line by number only: any slice of a malformed line
            // (including its first "field", which for a tab-less line is the
            // whole line) can still contain a live session cookie value.
            log::warn!(
                "skipping malformed cookie line {} ({} fields, expected 7)",
                lineno + 1,
                fields.len()
            );
            continue;
        }

        let domain = fields[0];
        // Only load cookies relevant to Tumblr
        if !domain.contains("tumblr.com") {
            continue;
        }

        let name = fields[5];
        let value = fields[6];
        cookies.push(format!("{name}={value}"));
    }

    Ok(cookies)
}

/// Establishes the run's API session from the saved credentials, refreshing
/// an expired token or falling back to the interactive flow as needed.
pub async fn authenticate(
    consumer_key: &str,
    consumer_secret: &str,
    data_dir: &Utf8Path,
    reauth: bool,
    cookies_file: Option<&Utf8Path>,
    dashboard: bool,
    headless: bool,
) -> anyhow::Result<Session> {
    fs_err::create_dir_all(data_dir)?;
    let auth_file_path = data_dir.join("auth.json");

    let cookies = cookies_file
        .map(parse_cookie_file)
        .transpose()?
        .unwrap_or_default();

    let auth = if reauth {
        interactive_auth(consumer_key, consumer_secret, &auth_file_path, headless).await?
    } else {
        match load_saved_auth(consumer_key, consumer_secret, &auth_file_path).await? {
            Some(auth) => auth,
            None => {
                interactive_auth(consumer_key, consumer_secret, &auth_file_path, headless).await?
            }
        }
    };

    Session::new(
        consumer_key,
        consumer_secret,
        auth,
        auth_file_path,
        cookies,
        dashboard,
    )
}

/// The saved credentials, refreshed if expired; `None` when there are none
/// usable (missing, unreadable, or expired with no refresh token that Tumblr
/// still accepts), in which case the interactive flow is the only way forward.
async fn load_saved_auth(
    consumer_key: &str,
    consumer_secret: &str,
    auth_file_path: &Utf8Path,
) -> anyhow::Result<Option<Auth>> {
    if !fs_err::exists(auth_file_path)? {
        return Ok(None);
    }
    let auth_str = fs_err::read_to_string(auth_file_path)?;
    // A corrupt token file shouldn't dead-end the tool: fall back to
    // interactive auth (which rewrites it) with a visible notice.
    let auth: Auth = match serde_json::from_str(&auth_str) {
        Ok(auth) => auth,
        Err(e) => {
            writeln!(
                std::io::stdout(),
                "Saved authentication at {auth_file_path} is unreadable ({e}); \
                 re-running interactive authentication."
            )?;
            return Ok(None);
        }
    };

    if !auth.is_expired() {
        return Ok(Some(auth));
    }

    let Some(refresh_token) = auth.refresh_token.clone() else {
        return Ok(None);
    };
    log::info!("access token expired, attempting refresh");
    let oauth_config = make_oauth_config(consumer_key, consumer_secret)?;
    let Some(new_token) = accepted(oauth_config.refresh_access_token(refresh_token).await)? else {
        return Ok(None);
    };
    let refreshed = auth_from_token(new_token.into(), auth.refresh_token);
    save_auth(&refreshed, auth_file_path)?;
    Ok(Some(refreshed))
}

/// The outcome of a token refresh: the new token, or `None` when Tumblr no
/// longer accepts the refresh token, which only a new login can fix. Any other
/// failure is an error, so that an outage ends an unattended run instead of
/// leaving it waiting for someone to log in.
fn accepted<T>(refresh: Result<T, CrabError>) -> anyhow::Result<Option<T>> {
    match refresh {
        Ok(token) => Ok(Some(token)),
        Err(CrabError::OAuth { error, .. }) if error == "invalid_grant" => {
            log::warn!("the saved login has expired or was revoked; a new login is needed");
            Ok(None)
        }
        Err(e) => Err(anyhow::Error::new(e)
            .context("could not refresh the expired access token (the saved login was kept)")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::api::ClientSource as _;
    use crate::test_support::crab_error;

    fn temp_auth_path(tag: &str) -> camino::Utf8PathBuf {
        let dir = std::env::temp_dir();
        let dir = Utf8Path::from_path(&dir).unwrap();
        dir.join(format!(
            "archivr-test-auth-{tag}-{}.json",
            std::process::id()
        ))
    }

    fn expired_session(path: &Utf8Path) -> Session {
        let auth = Auth {
            access_token: "stale".to_owned(),
            refresh_token: Some("refresh-0".to_owned()),
            expires_at: Some(chrono::Utc::now().timestamp() - 1),
        };
        Session::new("key", "secret", auth, path.to_owned(), Vec::new(), false).unwrap()
    }

    fn renewed(access_token: &str, refresh_token: Option<&str>) -> IssuedToken {
        IssuedToken {
            access_token: access_token.to_owned(),
            refresh_token: refresh_token.map(str::to_owned),
            expires_in: Some(2520),
        }
    }

    #[test]
    fn media_requests_carry_the_cookies_file_only_to_tumblrs_site() {
        use reqwest::cookie::CookieStore as _;

        let path = temp_auth_path("cookies");
        fs_err::write(
            &path,
            "# Netscape HTTP Cookie File\n\
             .tumblr.com\tTRUE\t/\tTRUE\t0\tpfg\tone\n\
             #HttpOnly_www.tumblr.com\tFALSE\t/\tTRUE\t0\tsid\ttwo\n\
             .example.com\tTRUE\t/\tTRUE\t0\tother\tthree\n",
        )
        .unwrap();
        let cookies = parse_cookie_file(&path).unwrap();
        fs_err::remove_file(&path).unwrap();
        assert_eq!(cookies, ["pfg=one", "sid=two"]);

        let jar = cookie_jar(&cookies).unwrap();
        let sent = |url: &str| {
            jar.cookies(&url.parse().unwrap())
                .map(|header| header.to_str().unwrap().to_owned())
        };
        let to_site = sent("https://www.tumblr.com/video_file/1").unwrap();
        assert!(to_site.contains("pfg=one") && to_site.contains("sid=two"), "{to_site}");
        assert_eq!(sent("https://web.archive.org/web/0/x"), None);
    }

    /// The error for a token request that Tumblr refused with an OAuth `code`.
    /// Only crabrave can construct it, so this has crabrave read the code from
    /// a login callback.
    fn refused(code: &str) -> CrabError {
        crabrave::oauth::callback_code(&format!("/redirect?error={code}"), "state").unwrap_err()
    }

    #[test]
    fn a_refresh_token_tumblr_no_longer_accepts_calls_for_a_new_login() {
        assert_eq!(accepted::<()>(Err(refused("invalid_grant"))).unwrap(), None);
    }

    #[tokio::test]
    async fn an_outage_during_a_refresh_is_an_error_instead_of_a_new_login() {
        for status in [429, 500, 502] {
            let error = accepted::<()>(Err(crab_error(status, status).await)).unwrap_err();
            assert!(crate::api::is_http_failure(&error), "{status}: {error:#}");
        }
    }

    #[test]
    fn refused_app_credentials_are_an_error_instead_of_a_new_login() {
        let error = accepted::<()>(Err(refused("invalid_client"))).unwrap_err();
        assert!(format!("{error:#}").contains("invalid_client"), "{error:#}");
    }

    #[test]
    fn adopting_a_renewed_token_clears_expiry_and_persists_it() {
        let path = temp_auth_path("adopt");
        let session = expired_session(&path);
        assert!(session.is_expired());

        let (refresh_token, generation) = session.snapshot();
        assert_eq!(refresh_token.as_deref(), Some("refresh-0"));
        assert!(session.adopt(generation, renewed("fresh", None)).unwrap());

        assert!(!session.is_expired());
        let on_disk: Auth = serde_json::from_str(&fs_err::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk.access_token, "fresh");
        // The server issued no new refresh token, so the old one is kept.
        assert_eq!(on_disk.refresh_token.as_deref(), Some("refresh-0"));
        // The next renewal starts from the adopted credentials.
        let (refresh_token, next_generation) = session.snapshot();
        assert_eq!(refresh_token.as_deref(), Some("refresh-0"));
        assert_ne!(next_generation, generation);

        fs_err::remove_file(&path).unwrap();
    }

    #[tokio::test]
    async fn a_renewal_that_waited_behind_a_completed_one_does_not_contact_the_server() {
        let path = temp_auth_path("waited");
        let session = expired_session(&path);
        let (_, stale_generation) = session.snapshot();
        session
            .adopt(stale_generation, renewed("winner", None))
            .unwrap();

        // The credentials these would have been constructed from are bogus,
        // so reaching the token endpoint could only fail.
        assert!(session.renew_from(stale_generation).await.unwrap());
        let on_disk: Auth = serde_json::from_str(&fs_err::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk.access_token, "winner");

        fs_err::remove_file(&path).unwrap();
    }

    #[test]
    fn a_renewed_token_is_used_even_when_it_cannot_be_persisted() {
        let path = Utf8Path::new("/nonexistent-archivr-test-dir/auth.json");
        let session = expired_session(path);
        let (_, generation) = session.snapshot();
        assert!(session.adopt(generation, renewed("fresh", None)).unwrap());
        assert!(!session.is_expired());
    }

    #[test]
    fn a_renewal_that_lost_the_race_is_discarded() {
        let path = temp_auth_path("race");
        let session = expired_session(&path);

        let (_, generation) = session.snapshot();
        assert!(
            session
                .adopt(generation, renewed("winner", Some("refresh-1")))
                .unwrap()
        );
        // A second task that started from the same snapshot finishes later;
        // its token must not clobber the winner's, whose refresh token the
        // server may already have rotated.
        assert!(
            !session
                .adopt(generation, renewed("loser", Some("refresh-2")))
                .unwrap()
        );

        let on_disk: Auth = serde_json::from_str(&fs_err::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk.access_token, "winner");
        assert_eq!(on_disk.refresh_token.as_deref(), Some("refresh-1"));
        assert!(!session.is_expired());

        fs_err::remove_file(&path).unwrap();
    }
}
