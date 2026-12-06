#[laravel::query]
pub struct RecordsQuery {
    pub source: Option<String>,
    #[default = 0]
    pub offset: i64,
    pub q: Option<String>,
}

#[laravel::query]
pub struct TokenUsageQuery {
    pub window: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
