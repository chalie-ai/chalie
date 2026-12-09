// v1: backend/abilities/ (the abstract spine), backend/capabilities/base.py and
// backend/contracts/ — the turn loop's type layer. Wave 1 of plan/turn-loop-waves.md.
//
// Vocabulary at tip a45b5071: thread = a session (chat thread, subagent or schedule)
// and `thread_id` on the wire; turn = one message and all the work until the model
// stops; step = one output or tool call.

pub mod ability;
pub mod agents;
pub mod capability;
pub mod compaction;
pub mod has_table;
pub mod params;
pub mod paths;
pub mod prompt;
pub mod read_guard;
pub mod registry;
pub mod result;
pub mod review_window;
pub mod vocabulary;

pub use ability::{Ability, Call};
pub use capability::{AbstractCapability, CapabilitySource};
pub use params::ParamBag;
pub use prompt::Prompted;
pub use registry::{DynAbility, Registry};
pub use result::ToolResult;
pub use review_window::ReviewWindowAbility;
pub use vocabulary::AbilityCategory;
