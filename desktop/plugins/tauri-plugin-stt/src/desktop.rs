use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::ptr::NonNull;
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AllocAnyThread;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::NSError;
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use serde::de::DeserializeOwned;
use tauri::ipc::Channel;
use tauri::{plugin::PluginApi, AppHandle, Runtime};
use tokio::sync::oneshot;

use crate::{Error, Result, TranscriptEvent};

const TAP_BUFFER_FRAMES: u32 = 1024;

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Stt<R>> {
    Ok(Stt(app.clone()))
}

pub struct Stt<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Stt<R> {
    pub async fn start(&self, channel: Channel<TranscriptEvent>) -> Result<()> {
        if !speech_authorized().await || !microphone_authorized().await {
            return Err(Error::PermissionDenied);
        }
        let app = self.0.clone();
        let (reply, answer) = oneshot::channel();
        self.0
            .run_on_main_thread(move || {
                let begun =
                    objc2::exception::catch(AssertUnwindSafe(|| Session::begin(app, channel)));
                let _ = reply.send(begun.unwrap_or(Err(Error::AudioUnavailable)));
            })
            .map_err(|_| Error::StartFailed)?;
        answer.await.map_err(|_| Error::StartFailed)?
    }

    pub async fn stop(&self) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        self.0
            .run_on_main_thread(move || {
                end_session(None);
                let _ = reply.send(());
            })
            .map_err(|_| Error::StartFailed)?;
        answer.await.map_err(|_| Error::StartFailed)
    }
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

type TapBlock = RcBlock<dyn Fn(NonNull<AVAudioPCMBuffer>, NonNull<AVAudioTime>)>;

struct Session {
    id: u64,
    _recognizer: Retained<SFSpeechRecognizer>,
    engine: Retained<AVAudioEngine>,
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    _tap: TapBlock,
}

impl Session {
    fn begin<R: Runtime>(app: AppHandle<R>, channel: Channel<TranscriptEvent>) -> Result<()> {
        end_session(None);
        let id = NEXT_ID.with(|next| {
            next.set(next.get() + 1);
            next.get()
        });
        let recognizer = unsafe { SFSpeechRecognizer::init(SFSpeechRecognizer::alloc()) }
            .ok_or(Error::LocaleUnsupported)?;
        if !unsafe { recognizer.isAvailable() } {
            return Err(Error::RecognizerUnavailable);
        }
        if !unsafe { recognizer.supportsOnDeviceRecognition() } {
            return Err(Error::LocaleUnsupported);
        }
        let engine = unsafe { AVAudioEngine::new() };
        let input = unsafe { engine.inputNode() };
        let format = unsafe { input.inputFormatForBus(0) };
        if unsafe { format.sampleRate() } <= 0.0 || unsafe { format.channelCount() } == 0 {
            return Err(Error::AudioUnavailable);
        }
        let request = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
        unsafe {
            request.setShouldReportPartialResults(true);
            request.setRequiresOnDeviceRecognition(true);
        }

        let handler = RcBlock::new(
            move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                let result = unsafe { result.as_ref() };
                if let Some(result) = result {
                    let text = unsafe { result.bestTranscription().formattedString() }.to_string();
                    let _ = channel.send(TranscriptEvent { text });
                }
                let finished = !error.is_null() || result.is_some_and(|r| unsafe { r.isFinal() });
                if finished {
                    let _ = app.run_on_main_thread(move || end_session(Some(id)));
                }
            },
        );
        let task =
            unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler) };

        let feeding = request.clone();
        let tap: TapBlock = RcBlock::new(
            move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
                unsafe { feeding.appendAudioPCMBuffer(buffer.as_ref()) };
            },
        );
        unsafe {
            input.installTapOnBus_bufferSize_format_block(
                0,
                TAP_BUFFER_FRAMES,
                None,
                RcBlock::as_ptr(&tap),
            );
            engine.prepare();
        }
        if unsafe { engine.startAndReturnError() }.is_err() {
            unsafe {
                input.removeTapOnBus(0);
                task.cancel();
            }
            return Err(Error::AudioUnavailable);
        }
        SESSION.with(|session| {
            *session.borrow_mut() = Some(Session {
                id,
                _recognizer: recognizer,
                engine,
                request,
                task,
                _tap: tap,
            });
        });
        Ok(())
    }

    fn end(self) {
        unsafe {
            if self.engine.isRunning() {
                self.engine.stop();
            }
            self.engine.inputNode().removeTapOnBus(0);
            self.request.endAudio();
            self.task.cancel();
        }
    }
}

fn end_session(only: Option<u64>) {
    let ended = SESSION.with(|session| {
        let mut session = session.borrow_mut();
        match (&*session, only) {
            (Some(current), Some(id)) if current.id != id => None,
            _ => session.take(),
        }
    });
    if let Some(session) = ended {
        session.end();
    }
}

async fn speech_authorized() -> bool {
    let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if status != SFSpeechRecognizerAuthorizationStatus::NotDetermined {
        return status == SFSpeechRecognizerAuthorizationStatus::Authorized;
    }
    ask_speech().await.unwrap_or(false)
}

fn ask_speech() -> oneshot::Receiver<bool> {
    let (reply, answer) = oneshot::channel();
    let reply = Mutex::new(Some(reply));
    let handler = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
        if let Some(reply) = reply.lock().ok().and_then(|mut reply| reply.take()) {
            let _ = reply.send(status == SFSpeechRecognizerAuthorizationStatus::Authorized);
        }
    });
    unsafe { SFSpeechRecognizer::requestAuthorization(&handler) };
    answer
}

async fn microphone_authorized() -> bool {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return false;
    };
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status != AVAuthorizationStatus::NotDetermined {
        return status == AVAuthorizationStatus::Authorized;
    }
    ask_microphone(audio).await.unwrap_or(false)
}

fn ask_microphone(audio: &'static AVMediaType) -> oneshot::Receiver<bool> {
    let (reply, answer) = oneshot::channel();
    let reply = Mutex::new(Some(reply));
    let handler = RcBlock::new(move |granted: Bool| {
        if let Some(reply) = reply.lock().ok().and_then(|mut reply| reply.take()) {
            let _ = reply.send(granted.as_bool());
        }
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
    answer
}
