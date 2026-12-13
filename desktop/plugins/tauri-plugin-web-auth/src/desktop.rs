use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSWindow};
use objc2_authentication_services::{
    ASPresentationAnchor, ASWebAuthenticationPresentationContextProviding,
    ASWebAuthenticationSession, ASWebAuthenticationSessionErrorCode,
    ASWebAuthenticationSessionErrorDomain,
};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol, NSString, NSURL};
use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};
use tokio::sync::oneshot;

use crate::{Error, Result};

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> Result<WebAuth<R>> {
    Ok(WebAuth(app.clone()))
}

pub struct WebAuth<R: Runtime>(AppHandle<R>);

type Reply = Arc<Mutex<Option<oneshot::Sender<Result<String>>>>>;

impl<R: Runtime> WebAuth<R> {
    pub async fn authenticate(&self, url: &str, callback_scheme: &str) -> Result<String> {
        let (sender, answer) = oneshot::channel();
        let reply: Reply = Arc::new(Mutex::new(Some(sender)));
        let app = self.0.clone();
        let url = url.to_owned();
        let callback_scheme = callback_scheme.to_owned();
        self.0
            .run_on_main_thread(move || open_sheet(app, &url, &callback_scheme, reply))
            .map_err(|error| Error::Failed(error.to_string()))?;
        answer
            .await
            .map_err(|_| Error::Failed("the sign-in sheet went away".into()))?
    }
}

thread_local! {
    static OPEN: RefCell<Option<(Retained<ASWebAuthenticationSession>, Retained<Anchor>)>> =
        const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ChalieWebAuthAnchor"]
    struct Anchor;

    unsafe impl NSObjectProtocol for Anchor {}

    unsafe impl ASWebAuthenticationPresentationContextProviding for Anchor {
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn presentation_anchor(
            &self,
            _session: &ASWebAuthenticationSession,
        ) -> Retained<ASPresentationAnchor> {
            let app = NSApplication::sharedApplication(self.mtm());
            let window = app
                .keyWindow()
                .or_else(|| app.mainWindow())
                .or_else(|| app.windows().firstObject())
                .unwrap_or_else(|| unsafe { NSWindow::new(self.mtm()) });
            Retained::into_super(Retained::into_super(window))
        }
    }
);

impl Anchor {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn answer(reply: &Reply, outcome: Result<String>) {
    if let Some(sender) = reply.lock().ok().and_then(|mut sender| sender.take()) {
        let _ = sender.send(outcome);
    }
}

fn outcome(callback: *mut NSURL, error: *mut NSError) -> Result<String> {
    if let Some(callback) = unsafe { callback.as_ref() } {
        return callback
            .absoluteString()
            .map(|url| url.to_string())
            .ok_or_else(|| Error::Failed("the sign-in returned no address".into()));
    }
    match unsafe { error.as_ref() } {
        Some(error)
            if error.code() == ASWebAuthenticationSessionErrorCode::CanceledLogin.0
                && unsafe {
                    error
                        .domain()
                        .isEqualToString(ASWebAuthenticationSessionErrorDomain)
                } =>
        {
            Err(Error::Cancelled)
        }
        Some(error) => Err(Error::Failed(error.localizedDescription().to_string())),
        None => Err(Error::Failed("the sign-in ended without an answer".into())),
    }
}

fn open_sheet<R: Runtime>(app: AppHandle<R>, url: &str, callback_scheme: &str, reply: Reply) {
    let Some(mtm) = MainThreadMarker::new() else {
        answer(&reply, Err(Error::Failed("not on the main thread".into())));
        return;
    };
    let Some(address) = NSURL::URLWithString(&NSString::from_str(url)) else {
        answer(
            &reply,
            Err(Error::Failed("the sign-in address is not valid".into())),
        );
        return;
    };
    let done = reply.clone();
    let handler = RcBlock::new(move |callback: *mut NSURL, error: *mut NSError| {
        answer(&done, outcome(callback, error));
        let _ = app.run_on_main_thread(|| {
            OPEN.with(|open| open.borrow_mut().take());
        });
    });
    #[allow(deprecated)]
    let session = unsafe {
        ASWebAuthenticationSession::initWithURL_callbackURLScheme_completionHandler(
            ASWebAuthenticationSession::alloc(),
            &address,
            Some(&NSString::from_str(callback_scheme)),
            RcBlock::as_ptr(&handler),
        )
    };
    let anchor = Anchor::new(mtm);
    unsafe { session.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*anchor))) };
    let started =
        objc2::exception::catch(AssertUnwindSafe(|| unsafe { session.start() })).unwrap_or(false);
    if !started {
        answer(
            &reply,
            Err(Error::Failed("the sign-in sheet did not open".into())),
        );
        return;
    }
    OPEN.with(|open| {
        if let Some((previous, _)) = open.borrow_mut().replace((session, anchor)) {
            unsafe { previous.cancel() };
        }
    });
}
