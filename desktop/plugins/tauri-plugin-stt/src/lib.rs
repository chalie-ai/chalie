use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

#[cfg(desktop)]
mod desktop;
#[cfg(mobile)]
mod mobile;

mod commands;
mod error;
mod models;

pub use error::{Error, Result};
pub use models::*;

#[cfg(desktop)]
pub use desktop::Stt;
#[cfg(mobile)]
pub use mobile::Stt;

pub trait SttExt<R: Runtime> {
    fn stt(&self) -> &Stt<R>;
}

impl<R: Runtime, T: Manager<R>> crate::SttExt<R> for T {
    fn stt(&self) -> &Stt<R> {
        self.state::<Stt<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("stt")
        .invoke_handler(tauri::generate_handler![commands::start, commands::stop])
        .setup(|app, api| {
            #[cfg(mobile)]
            let stt = mobile::init(app, api)?;
            #[cfg(desktop)]
            let stt = desktop::init(app, api)?;
            app.manage(stt);
            Ok(())
        })
        .build()
}
