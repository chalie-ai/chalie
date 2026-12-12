use std::net::IpAddr;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::Duration;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    ns_string, NSArray, NSDate, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires,
    NSHTTPCookieName, NSHTTPCookiePath, NSHTTPCookiePropertyKey, NSHTTPCookieSecure,
    NSHTTPCookieValue, NSMutableDictionary, NSString,
};
use objc2_web_kit::{WKHTTPCookieStore, WKWebViewConfiguration};
use tokio::sync::oneshot;
use tokio::time::timeout;

use tauri::webview::Cookie;
use tauri::{Url, WebviewWindow};

use crate::error::{AppError, AppResult};

const COOKIE_WAIT: Duration = Duration::from_secs(5);

pub(crate) async fn store(window: &WebviewWindow, cookie: &Cookie<'static>) -> AppResult<()> {
    let name = cookie.name().to_string();
    let stored = unsafe { ns_cookie(cookie) }.ok_or_else(|| AppError::Webview {
        message: format!("the {name} cookie was not accepted as a webview cookie"),
    })?;
    let (sender, receiver) = oneshot::channel();
    window
        .with_webview(move |webview| unsafe {
            let Some(store) = cookie_store(webview.inner()) else {
                log::warn!("the webview's cookie store was not reachable");
                let _ = sender.send(Err(AppError::Webview {
                    message: "the webview's cookie store was not reachable".to_string(),
                }));
                return;
            };
            let answered = Mutex::new(Some(sender));
            store.setCookie_completionHandler(
                &stored,
                Some(&RcBlock::new(move || {
                    let Some(answered) = answered.lock().ok().and_then(|mut held| held.take())
                    else {
                        return;
                    };
                    let _ = answered.send(Ok(()));
                })),
            );
        })
        .map_err(|problem| AppError::Webview {
            message: format!("the cookie could not be handed to the webview: {problem}"),
        })?;
    match timeout(COOKIE_WAIT, receiver).await {
        Ok(Ok(kept)) => kept,
        Ok(Err(_)) => Err(AppError::Webview {
            message: format!("the webview did not answer about the {name} cookie"),
        }),
        Err(_) => Err(AppError::Webview {
            message: format!("the webview did not store the {name} cookie in time"),
        }),
    }
}

pub(crate) async fn cookies_for(
    window: &WebviewWindow,
    url: &Url,
) -> AppResult<Vec<Cookie<'static>>> {
    let host = url.host_str().unwrap_or_default().to_string();
    let answers = url.scheme() == "https" || is_loopback(&host);
    let held = read_all(window).await?;
    Ok(held
        .into_iter()
        .filter(|cookie| {
            cookie.domain() == Some(host.as_str()) && (cookie.secure() != Some(true) || answers)
        })
        .collect())
}

async fn read_all(window: &WebviewWindow) -> AppResult<Vec<Cookie<'static>>> {
    let (sender, receiver) = oneshot::channel();
    window
        .with_webview(move |webview| unsafe {
            let Some(store) = cookie_store(webview.inner()) else {
                log::warn!("the webview's cookie store was not reachable");
                return;
            };
            let sender = Mutex::new(Some(sender));
            store.getAllCookies(&RcBlock::new(
                move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
                    let held = cookies
                        .as_ref()
                        .to_vec()
                        .into_iter()
                        .map(|cookie| rust_cookie(&cookie))
                        .collect();
                    let sender = sender.lock().ok().and_then(|mut sender| sender.take());
                    if let Some(sender) = sender {
                        let _ = sender.send(held);
                    }
                },
            ));
        })
        .map_err(|problem| AppError::Webview {
            message: format!("the cookies could not be asked of the webview: {problem}"),
        })?;
    timeout(COOKIE_WAIT, receiver)
        .await
        .map_err(|_| AppError::Webview {
            message: "the webview did not answer with its cookies in time".to_string(),
        })?
        .map_err(|_| AppError::Webview {
            message: "the webview did not answer with its cookies".to_string(),
        })
}

unsafe fn cookie_store(webview: *mut std::ffi::c_void) -> Option<Retained<WKHTTPCookieStore>> {
    let webview = NonNull::new(webview.cast::<AnyObject>())?;
    let configuration: *mut WKWebViewConfiguration = msg_send!(webview.as_ref(), configuration);
    let configuration = Retained::retain(configuration)?;
    Some(configuration.websiteDataStore().httpCookieStore())
}

unsafe fn ns_cookie(cookie: &Cookie<'_>) -> Option<Retained<NSHTTPCookie>> {
    let name = NSString::from_str(cookie.name());
    let value = NSString::from_str(cookie.value());
    let path = NSString::from_str(cookie.path().unwrap_or("/"));
    let domain = NSString::from_str(cookie.domain().unwrap_or_default());
    let properties: Retained<NSMutableDictionary<NSHTTPCookiePropertyKey, AnyObject>> =
        NSMutableDictionary::from_slices(
            &[
                NSHTTPCookieName,
                NSHTTPCookieValue,
                NSHTTPCookiePath,
                NSHTTPCookieDomain,
            ],
            &[&name, &value, &path, &domain],
        );
    if cookie.secure().unwrap_or(false) {
        properties.insert(NSHTTPCookieSecure, ns_string!("TRUE"));
    }
    if let Some(http_only) = cookie.http_only() {
        let http_only = if http_only {
            ns_string!("TRUE")
        } else {
            ns_string!("FALSE")
        };
        properties.insert(ns_string!("HttpOnly"), http_only);
    }
    if let Some(expires) = cookie.expires_datetime() {
        let expires = NSDate::dateWithTimeIntervalSince1970(expires.unix_timestamp() as f64);
        properties.insert(NSHTTPCookieExpires, &expires);
    }
    NSHTTPCookie::cookieWithProperties(&properties)
}

unsafe fn rust_cookie(cookie: &NSHTTPCookie) -> Cookie<'static> {
    let mut held = Cookie::new(cookie.name().to_string(), cookie.value().to_string());
    held.set_domain(cookie.domain().to_string());
    held.set_path(cookie.path().to_string());
    held.set_secure(cookie.isSecure());
    held.set_http_only(cookie.isHTTPOnly());
    held
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}
