use std::ffi::{c_char, CStr};
use std::marker::PhantomData;
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use tauri::ipc::Channel;
use tauri::{plugin::PluginApi, AppHandle, Runtime};
use tokio::sync::oneshot;

use crate::{Error, Result, TranscriptEvent};

extern "C" {
    fn chalie_dictation_start(
        update: extern "C" fn(*const c_char),
        done: extern "C" fn(*const c_char),
    );
    fn chalie_dictation_stop(done: extern "C" fn(*const c_char));
}

static LISTENER: Mutex<Option<Channel<TranscriptEvent>>> = Mutex::new(None);
static STARTED: Mutex<Option<oneshot::Sender<Result<()>>>> = Mutex::new(None);
static STOPPED: Mutex<Option<oneshot::Sender<String>>> = Mutex::new(None);

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Stt<R>> {
    Ok(Stt(PhantomData))
}

pub struct Stt<R: Runtime>(PhantomData<fn() -> R>);

impl<R: Runtime> Stt<R> {
    pub async fn start(&self, channel: Channel<TranscriptEvent>) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        put(&STARTED, reply);
        put(&LISTENER, channel);
        unsafe { chalie_dictation_start(on_update, on_started) };
        answer.await.unwrap_or_else(|_| Err(failed()))
    }

    pub async fn stop(&self) -> Result<TranscriptEvent> {
        let (reply, answer) = oneshot::channel();
        put(&STOPPED, reply);
        unsafe { chalie_dictation_stop(on_stopped) };
        let stopped = answer.await.map_err(|_| failed());
        if let Ok(mut listener) = LISTENER.lock() {
            listener.take();
        }
        stopped.map(|text| TranscriptEvent {
            text: Some(text),
            level: None,
        })
    }
}

fn put<T>(slot: &Mutex<Option<T>>, value: T) {
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(value);
    }
}

fn take<T>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock().ok().and_then(|mut slot| slot.take())
}

fn failed() -> Error {
    Error::Dictation("START_FAILED".into())
}

extern "C" fn on_update(json: *const c_char) {
    let Ok(json) = unsafe { CStr::from_ptr(json) }.to_str() else {
        return;
    };
    let Ok(event) = serde_json::from_str::<TranscriptEvent>(json) else {
        return;
    };
    if let Ok(listener) = LISTENER.lock() {
        if let Some(channel) = listener.as_ref() {
            let _ = channel.send(event);
        }
    }
}

extern "C" fn on_started(code: *const c_char) {
    let outcome = if code.is_null() {
        Ok(())
    } else {
        let code = unsafe { CStr::from_ptr(code) }
            .to_string_lossy()
            .into_owned();
        Err(Error::Dictation(code))
    };
    if let Some(reply) = take(&STARTED) {
        let _ = reply.send(outcome);
    }
}

extern "C" fn on_stopped(text: *const c_char) {
    let text = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    if let Some(reply) = take(&STOPPED) {
        let _ = reply.send(text);
    }
}
