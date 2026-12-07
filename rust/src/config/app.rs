use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use laravel::config::app::App;
use laravel::config::{self, Env};
use laravel::crypt::{Cipher, Encrypter};

use crate::config::database;

const KEY_FILE: &str = "app.key";

#[config::section]
fn app(env: &Env) -> App {
    let mut app = App::from_env(env);

    if env.get::<String>("APP_NAME").is_none() {
        app.name = "Chalie".to_owned();
    }

    if app.key.is_none() {
        app.key = Some(provision_key(&key_dir(env), app.cipher));
    }

    app
}

fn key_dir(env: &Env) -> PathBuf {
    let database = env
        .get::<String>(database::DATABASE_ENV)
        .unwrap_or_else(|| database::DEFAULT_DATABASE.to_owned());

    Path::new(&database)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn provision_key(dir: &Path, cipher: Cipher) -> String {
    let path = dir.join(KEY_FILE);

    if let Some(existing) = read_key(&path) {
        return existing;
    }

    let key = Encrypter::generate_key(cipher);

    fs::create_dir_all(dir)
        .unwrap_or_else(|error| panic!("couldn't create {}: {error}", dir.display()));

    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(mut file) => file
            .write_all(key.as_bytes())
            .and_then(|()| file.flush())
            .unwrap_or_else(|error| panic!("couldn't write {}: {error}", path.display())),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return read_key(&path).unwrap_or_else(|| panic!("{} holds no key", path.display()));
        }
        Err(error) => panic!("couldn't create {}: {error}", path.display()),
    }

    key
}

fn read_key(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
