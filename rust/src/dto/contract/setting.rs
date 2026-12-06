//! v1: `backend/api/dto/setting.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Setting {
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct SettingWrite {
    pub value: Value,
}
