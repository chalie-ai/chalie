# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from configs.enums.thinking_level import ThinkingLevel

ANTHROPIC_NONE_THINKING: dict[str, object] = {'type': 'disabled'}

ANTHROPIC_THINKING_BUDGETS: dict[ThinkingLevel, int] = {
    ThinkingLevel.MEDIUM: 4096,
    ThinkingLevel.HIGH: 16384,
    ThinkingLevel.MAX: 32768,
}

ANTHROPIC_ADAPTIVE_THINKING: dict[str, object] = {'type': 'adaptive', 'display': 'summarized'}

ANTHROPIC_BLOCK_BINDING: dict[str, object] = {'prefix_mismatch_behavior': 'drop_block'}

ANTHROPIC_THINKING_BINDING_BETA = 'thinking-binding-controls-2026-08-01'

ANTHROPIC_BETWEEN_TOOLS_THINKING: dict[str, object] = {'type': 'between_tools'}

ANTHROPIC_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

OPENAI_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

OPENAI_NONE_FALLBACK_EFFORT = 'minimal'

OPENAI_COMPATIBLE_NONE_BODY: dict[str, object] = {
    'thinking': {'type': 'disabled'},
}

GEMINI_3_THINKING_LEVELS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'minimal',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

GEMINI_3_PRO_THINKING_LEVELS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'low',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

GEMINI_RETRYABLE_THINKING_LEVELS: frozenset[str] = frozenset({'minimal', 'medium'})

GEMINI_THINKING_BUDGETS: dict[ThinkingLevel, int] = {
    ThinkingLevel.NONE: 0,
    ThinkingLevel.MEDIUM: 4096,
    ThinkingLevel.HIGH: 16384,
    ThinkingLevel.MAX: 32768,
}

GEMINI_NONE_FALLBACK_BUDGET = 128

OLLAMA_THINK: dict[ThinkingLevel, bool] = {
    ThinkingLevel.NONE: False,
    ThinkingLevel.MEDIUM: True,
    ThinkingLevel.HIGH: True,
    ThinkingLevel.MAX: True,
}

CODEX_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'minimal',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

VLLM_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'xhigh',
    ThinkingLevel.MAX: 'xhigh',
}

STRATA_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

XAI_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'low',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'xhigh',
}

DEEPSEEK_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'high',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

ZHIPU_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'high',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

MOONSHOT_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'low',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'high',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

MISTRAL_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.MEDIUM: 'high',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

COMMANDCODE_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'off',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'max',
}

COHERE_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'none',
    ThinkingLevel.LOW: 'none',
    ThinkingLevel.MEDIUM: 'high',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}

TOGETHER_REASONING_EFFORTS: dict[ThinkingLevel, str] = {
    ThinkingLevel.NONE: 'low',
    ThinkingLevel.LOW: 'low',
    ThinkingLevel.MEDIUM: 'medium',
    ThinkingLevel.HIGH: 'high',
    ThinkingLevel.MAX: 'high',
}
