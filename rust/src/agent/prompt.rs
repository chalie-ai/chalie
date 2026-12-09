// v1: backend/services/processor_config.py::ProcessorConfig.system_prompt
//      + the 14 `system_prompt` overrides in backend/configs/channels/
//
// Code-style.md idiom 1, and the one measured fact in that file: of v1's 14 channel
// prompt overrides exactly ONE composes (`configs/channels/artifact.py:41` writes
// `f"{super().system_prompt}\n\n" + extra`); the other 13 re-derive the whole prompt
// and so silently lose whatever the base adds. In Rust the base body is not
// overridable at all — `system_prompt` is the composition, and a channel supplies
// only its `prompt_extra`. There is no way to write the v1 bug in this shape.
//
// No channel is ported in this wave; the trait ships with it so the channel wave
// lands here instead of inventing 14 more copies.

pub const SEPARATOR: &str = "\n\n";

pub trait Prompted {
    /// The finished prompt. Never override: it is base + delta, in that order.
    fn system_prompt(&self) -> String {
        let base = self.base_prompt();
        let extras = self.prompt_extra();
        if extras.is_empty() {
            return base;
        }
        let mut prompt = base.to_string();
        for extra in extras {
            prompt.push_str(SEPARATOR);
            prompt.push_str(extra.as_str());
        }
        prompt
    }

    /// v1 `ProcessorConfig.system_prompt` — the base every channel starts from.
    fn base_prompt(&self) -> String;

    /// The delta this channel/ability adds. This is the only thing a child writes.
    fn prompt_extra(&self) -> Vec<String> {
        Vec::new()
    }
}
