//! v1: `backend/api/request/browser.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserOpenTabRequest {
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserNavigateRequest {
    pub url: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserHistoryRequest {
    #[validate(required, one_of("back", "forward", "reload"))]
    pub action: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserProceedRequest {
    #[validate(min_length(1))]
    pub host: String,
    #[validate(min_value(1), max_value(65535))]
    pub port: i64,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserMouseInput {
    #[serde(rename = "type")]
    #[validate(required, one_of("mouse"))]
    pub type_: String,
    #[validate(required, one_of("mousePressed", "mouseReleased", "mouseMoved"))]
    pub event: String,
    #[validate(required, min_value(-100000), max_value(100000))]
    pub x: f64,
    #[validate(required, min_value(-100000), max_value(100000))]
    pub y: f64,
    #[validate(required, one_of("left", "middle", "right", "none"))]
    pub button: String,
    #[serde(rename = "clickCount")]
    #[validate(min_value(0), max_value(100))]
    pub click_count: i64,
    #[validate(required, min_value(0), max_value(15))]
    pub modifiers: i64,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserWheelInput {
    #[serde(rename = "type")]
    #[validate(required, one_of("wheel"))]
    pub type_: String,
    #[validate(required, min_value(-100000), max_value(100000))]
    pub x: f64,
    #[validate(required, min_value(-100000), max_value(100000))]
    pub y: f64,
    #[serde(rename = "deltaX")]
    #[validate(min_value(-100000), max_value(100000))]
    pub delta_x: f64,
    #[serde(rename = "deltaY")]
    #[validate(min_value(-100000), max_value(100000))]
    pub delta_y: f64,
    #[validate(required, min_value(0), max_value(15))]
    pub modifiers: i64,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserKeyInput {
    #[serde(rename = "type")]
    #[validate(required, one_of("key"))]
    pub type_: String,
    #[validate(required, one_of("keyDown", "keyUp"))]
    pub event: String,
    pub key: String,
    pub code: String,
    pub text: Option<String>,
    #[serde(rename = "keyCode")]
    #[validate(min_value(0), max_value(1023))]
    pub key_code: i64,
    #[validate(required, min_value(0), max_value(15))]
    pub modifiers: i64,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserTextInput {
    #[serde(rename = "type")]
    #[validate(required, one_of("text"))]
    pub type_: String,
    #[validate(min_length(1))]
    pub text: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct BrowserSizeInput {
    #[serde(rename = "type")]
    #[validate(required, one_of("size"))]
    pub type_: String,
    #[validate(min_value(1), max_value(16384))]
    pub width: f64,
    #[validate(min_value(1), max_value(16384))]
    pub height: f64,
    #[validate(max_value(64), min_value(0))]
    pub scale: f64,
}
