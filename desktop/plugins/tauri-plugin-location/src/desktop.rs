use std::cell::{OnceCell, RefCell};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_core_location::{
    kCLLocationAccuracyKilometer, CLAuthorizationStatus, CLLocation, CLLocationManager,
    CLLocationManagerDelegate,
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};
use tokio::sync::oneshot;

use crate::{Error, Position, Result};

const ANSWER_WAIT: Duration = Duration::from_secs(60);

type Reply = oneshot::Sender<Result<Position>>;

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Location<R>> {
    Ok(Location(app.clone()))
}

pub struct Location<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Location<R> {
    pub async fn current(&self) -> Result<Position> {
        let (reply, answer) = oneshot::channel();
        self.0
            .run_on_main_thread(move || match MainThreadMarker::new() {
                Some(mtm) => {
                    LOCATOR.with(|locator| locator.get_or_init(|| Locator::new(mtm)).wait(reply))
                }
                None => {
                    let _ = reply.send(Err(Error::Unavailable));
                }
            })
            .map_err(|_| Error::Unavailable)?;
        match tokio::time::timeout(ANSWER_WAIT, answer).await {
            Ok(Ok(outcome)) => outcome,
            _ => Err(Error::Unavailable),
        }
    }
}

thread_local! {
    static LOCATOR: OnceCell<Retained<Locator>> = const { OnceCell::new() };
}

pub struct Ivars {
    manager: OnceCell<Retained<CLLocationManager>>,
    waiting: RefCell<Vec<Reply>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ChalieLocationDelegate"]
    #[ivars = Ivars]
    pub struct Locator;

    unsafe impl NSObjectProtocol for Locator {}

    unsafe impl CLLocationManagerDelegate for Locator {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn did_change_authorization(&self, _manager: &CLLocationManager) {
            if !self.ivars().waiting.borrow().is_empty() {
                self.ask();
            }
        }

        #[unsafe(method(locationManager:didUpdateLocations:))]
        fn did_update_locations(
            &self,
            manager: &CLLocationManager,
            locations: &NSArray<CLLocation>,
        ) {
            let Some(location) = locations.lastObject() else {
                return;
            };
            unsafe { manager.stopUpdatingLocation() };
            let coordinate = unsafe { location.coordinate() };
            self.answer(|| {
                Ok(Position {
                    lat: coordinate.latitude,
                    lon: coordinate.longitude,
                })
            });
        }

        #[unsafe(method(locationManager:didFailWithError:))]
        fn did_fail(&self, manager: &CLLocationManager, _error: &NSError) {
            unsafe { manager.stopUpdatingLocation() };
            self.answer(|| Err(Error::Unavailable));
        }
    }
);

impl Locator {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            manager: OnceCell::new(),
            waiting: RefCell::new(Vec::new()),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let manager = unsafe { CLLocationManager::new() };
        unsafe {
            manager.setDelegate(Some(ProtocolObject::from_ref(&*this)));
            manager.setDesiredAccuracy(kCLLocationAccuracyKilometer);
        }
        let _ = this.ivars().manager.set(manager);
        this
    }

    fn wait(&self, reply: Reply) {
        let mut waiting = self.ivars().waiting.borrow_mut();
        waiting.retain(|waiting| !waiting.is_closed());
        waiting.push(reply);
        drop(waiting);
        self.ask();
    }

    fn ask(&self) {
        let Some(manager) = self.ivars().manager.get() else {
            self.answer(|| Err(Error::Unavailable));
            return;
        };
        let status = unsafe { manager.authorizationStatus() };
        if status == CLAuthorizationStatus::NotDetermined {
            unsafe { manager.requestWhenInUseAuthorization() };
        } else if status == CLAuthorizationStatus::AuthorizedAlways
            || status == CLAuthorizationStatus::AuthorizedWhenInUse
        {
            unsafe { manager.startUpdatingLocation() };
        } else {
            self.answer(|| Err(Error::PermissionDenied));
        }
    }

    fn answer(&self, outcome: impl Fn() -> Result<Position>) {
        let waiting = self.ivars().waiting.take();
        for reply in waiting {
            let _ = reply.send(outcome());
        }
    }
}
