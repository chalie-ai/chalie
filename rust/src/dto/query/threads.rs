#[laravel::query]
pub struct ThreadListQuery {
    #[default = 1]
    pub page: u32,
    #[default = 20]
    pub limit: u32,
    pub q: Option<String>,
    pub archived: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::query]
pub struct ThreadBatchQuery {
    #[serde(rename = "id[]")]
    pub id: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::query]
pub struct ThreadActionQuery {
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::query]
pub struct TurnTargetQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
