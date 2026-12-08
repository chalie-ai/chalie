use std::sync::Once;

static REGISTER: Once = Once::new();

type VecInit = unsafe extern "C" fn(
    *mut libsqlite3_sys::sqlite3,
    *mut *mut std::os::raw::c_char,
    *const libsqlite3_sys::sqlite3_api_routines,
) -> std::os::raw::c_int;

pub fn register() {
    REGISTER.call_once(|| unsafe {
        libsqlite3_sys::sqlite3_auto_extension(Some(std::mem::transmute::<*const (), VecInit>(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

pub async fn modules() -> laravel::Result<Vec<String>> {
    use laravel::db;

    let rows = db::query!("PRAGMA module_list").select().await?;

    let mut names = Vec::with_capacity(rows.len());

    for row in &rows {
        let name: String = row.try_get(0)?;
        names.push(name);
    }

    Ok(names)
}

/// True when a table exists in the current SQLite schema.
///
/// laravel-rust 0.2.0 exposes no schema introspection, so this is a direct
/// `sqlite_master` read. Used to decide whether boot seeding can run at all.
pub async fn has_table(name: &str) -> laravel::Result<bool> {
    use laravel::db;

    let found =
        db::query!("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = {name}")
            .scalar::<i64>()
            .await?;

    Ok(found.unwrap_or(0) > 0)
}

pub async fn vec_version() -> laravel::Result<String> {
    use laravel::db;

    let version = db::query!("SELECT vec_version()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();

    Ok(version)
}
