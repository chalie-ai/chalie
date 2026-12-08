#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct PersonalityRequest {
    #[serde(rename = "tuple")]
    #[validate(min_length(5), max_length(5), min_value(-2), max_value(2))]
    pub tuple_: Vec<i64>,
}

/// v1 tip `api/request/settings.py:29-39`: `days` is
/// `Literal[1, 3, 5, 7, 14, 30, 90] | None`. The set is checked in the handler
/// because the framework's `one_of` only matches strings; the status (422) and
/// the `None` meaning (off, row deleted) are the same either way.
#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct AutoArchiveChange {
    pub days: Option<i64>,
}
