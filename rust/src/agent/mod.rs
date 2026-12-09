// v1: backend/abilities/ (the abstract spine), backend/capabilities/base.py and
// backend/contracts/ — the turn loop's type layer. Wave 1 of plan/turn-loop-waves.md.
//
// Wave 2 (2026-12-09) adds the runtime on top of that spine: v1
// backend/controllers/message_processor.py, backend/services/turn_execution_service.py,
// backend/services/agent_service.py and backend/abilities/_delegate.py — the step
// loop in turn.rs, the ports for the 14 services plus the turn/step accounting
// in mesh.rs (which carries v1's turn_execution_service), the turn's opening in
// start.rs, output in writer.rs, tool-call handling in dispatch.rs, delegation in
// delegate.rs, turn settings in turn_config.rs, the send half in context.rs and
// the exceptions in turn_error.rs.
//
// Vocabulary at tip a45b5071: thread = a session (chat thread, subagent or schedule)
// and `thread_id` on the wire; turn = one message and all the work until the model
// stops; step = one output or tool call.

pub mod ability;
pub mod agents;
pub mod capability;
pub mod compaction;
pub mod context;
pub mod delegate;
pub mod dispatch;
pub mod has_table;
pub mod mesh;
pub mod params;
pub mod paths;
pub mod prompt;
pub mod read_guard;
pub mod registry;
pub mod result;
pub mod review_window;
pub mod start;
pub mod turn;
pub mod turn_config;
pub mod turn_error;
pub mod vocabulary;
pub mod writer;

pub use ability::{Ability, Call};
pub use capability::{AbstractCapability, CapabilitySource};
pub use delegate::DelegateAbility;
pub use dispatch::TurnDispatch;
pub use mesh::Mesh;
pub use params::ParamBag;
pub use prompt::Prompted;
pub use registry::{DynAbility, Registry};
pub use result::ToolResult;
pub use review_window::ReviewWindowAbility;
pub use turn::{Delivery, Drive, Turn, TurnHandle, TurnOutcome, TurnState};
pub use turn_config::{CHANNEL_USER, ConfigSource, TurnConfig};
pub use turn_error::{ContextLimit, ProviderFault, TurnCancelled, TurnFailure};
pub use vocabulary::AbilityCategory;
