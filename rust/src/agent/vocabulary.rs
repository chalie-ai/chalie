// v1: backend/configs/enums/ability_category.py
//
// Vocabulary at tip a45b5071: a thread is a session (chat thread, subagent or
// schedule) and is `thread_id` on the wire; a turn is one message and all the
// work until the model stops; a step is one output or tool call.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilityCategory {
    FileOperations,
    Web,
    Media,
    Information,
    Productivity,
    SmartHome,
    Conversation,
    System,
    Extensions,
    Delegate,
}

impl AbilityCategory {
    /// Declaration order is render order in the `find_tools` menu — no separate sort key.
    pub const VALUES: [AbilityCategory; 10] = [
        Self::FileOperations,
        Self::Web,
        Self::Media,
        Self::Information,
        Self::Productivity,
        Self::SmartHome,
        Self::Conversation,
        Self::System,
        Self::Extensions,
        Self::Delegate,
    ];

    /// The member value is the literal heading text the model reads.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FileOperations => "File Operations",
            Self::Web => "Web",
            Self::Media => "Media",
            Self::Information => "Information",
            Self::Productivity => "Productivity",
            Self::SmartHome => "Smart Home & Network",
            Self::Conversation => "Conversation History",
            Self::System => "System",
            Self::Extensions => "Extensions (MCP)",
            Self::Delegate => "Delegate (subagent)",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::VALUES.into_iter().find(|c| c.as_str() == value)
    }
}

impl std::fmt::Display for AbilityCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
