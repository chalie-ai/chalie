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

impl ThreadListQuery {
    pub const MAX_LIMIT: u32 = 120;

    pub fn per_page(&self) -> u32 {
        self.limit.clamp(1, Self::MAX_LIMIT)
    }

    pub fn page_num(&self) -> u32 {
        self.page.max(1)
    }

    pub fn offset(&self) -> u32 {
        (self.page_num() - 1) * self.per_page()
    }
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
