from __future__ import annotations

from contracts.provider_client import PROVIDER_GROUPS, ProviderClient
from services.llm_clients.actual import ActualClient
from services.llm_clients.alibaba import AlibabaClient
from services.llm_clients.anthropic import AnthropicClient
from services.llm_clients.arcee import ArceeClient
from services.llm_clients.baseten import BasetenClient
from services.llm_clients.cerebras import CerebrasClient
from services.llm_clients.codex_cli import CodexCliClient
from services.llm_clients.cohere import CohereClient
from services.llm_clients.commandcode import CommandCodeClient
from services.llm_clients.deepinfra import DeepInfraClient
from services.llm_clients.deepseek import DeepSeekClient
from services.llm_clients.fireworks import FireworksClient
from services.llm_clients.gemini import GeminiClient
from services.llm_clients.gmi import GmiClient
from services.llm_clients.groq import GroqClient
from services.llm_clients.huggingface import HuggingFaceClient
from services.llm_clients.kilo import KiloClient
from services.llm_clients.llama_cpp import LlamaCppClient
from services.llm_clients.lm_studio import LmStudioClient
from services.llm_clients.minimax import MiniMaxClient
from services.llm_clients.mistral import MistralClient
from services.llm_clients.moonshot import MoonshotClient
from services.llm_clients.nebius import NebiusClient
from services.llm_clients.nous import NousClient
from services.llm_clients.novita import NovitaClient
from services.llm_clients.nvidia import NvidiaClient
from services.llm_clients.ollama import OllamaClient
from services.llm_clients.ollama_cloud import OllamaCloudClient
from services.llm_clients.openai import OpenAIClient
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.opencode import OpenCodeGoClient, OpenCodeZenClient
from services.llm_clients.openrouter import OpenRouterClient
from services.llm_clients.stepfun import StepFunClient
from services.llm_clients.strata import StrataClient
from services.llm_clients.tencent_tokenhub import TencentTokenHubClient
from services.llm_clients.together import TogetherClient
from services.llm_clients.upstage import UpstageClient
from services.llm_clients.vercel import VercelClient
from services.llm_clients.vllm import VllmClient
from services.llm_clients.xai import XaiClient
from services.llm_clients.xiaomi_mimo import XiaomiMiMoClient
from services.llm_clients.zhipu import ZhipuClient

PROVIDER_CLASSES: tuple[type[ProviderClient], ...] = (
    AnthropicClient,
    GeminiClient,
    OpenAIClient,
    CodexCliClient,
    ActualClient,
    AlibabaClient,
    ArceeClient,
    BasetenClient,
    CerebrasClient,
    CohereClient,
    CommandCodeClient,
    DeepInfraClient,
    DeepSeekClient,
    FireworksClient,
    GmiClient,
    GroqClient,
    HuggingFaceClient,
    KiloClient,
    MiniMaxClient,
    MistralClient,
    MoonshotClient,
    NebiusClient,
    NousClient,
    NovitaClient,
    NvidiaClient,
    OllamaCloudClient,
    OpenCodeGoClient,
    OpenCodeZenClient,
    OpenRouterClient,
    StepFunClient,
    TencentTokenHubClient,
    TogetherClient,
    UpstageClient,
    VercelClient,
    XaiClient,
    XiaomiMiMoClient,
    ZhipuClient,
    OllamaClient,
    LmStudioClient,
    LlamaCppClient,
    VllmClient,
    StrataClient,
    OpenAICompatibleClient,
)


def _check_regions(client: type[ProviderClient]) -> None:
    regions = client.REGIONS
    if not regions:
        return
    if regions[0][1] != client.DEFAULT_BASE_URL:
        raise RuntimeError(
            f"Provider {client.__name__}: first region host {regions[0][1]!r} "
            f"does not match DEFAULT_BASE_URL {client.DEFAULT_BASE_URL!r}"
        )
    labels = [label for label, _ in regions]
    if len(set(labels)) != len(labels):
        raise RuntimeError(
            f"Provider {client.__name__}: duplicate region labels in {labels!r}"
        )


def _check_groups() -> None:
    blocks: list[str] = []
    for client in PROVIDER_CLASSES:
        group = client.GROUP
        if group not in PROVIDER_GROUPS:
            raise RuntimeError(
                f"Provider {client.__name__}: GROUP {group!r} is not one of {PROVIDER_GROUPS!r}"
            )
        if not blocks or blocks[-1] != group:
            if group in blocks:
                raise RuntimeError(
                    f"Provider {client.__name__}: group {group!r} must appear as one "
                    f"contiguous block in the order {PROVIDER_GROUPS!r}"
                )
            blocks.append(group)
    expected = [group for group in PROVIDER_GROUPS if group in blocks]
    if blocks != expected:
        raise RuntimeError(
            f"Provider groups run in the order {blocks!r}, expected the "
            f"{PROVIDER_GROUPS!r} order {expected!r}"
        )


def _build_index() -> dict[str, type[ProviderClient]]:
    index: dict[str, type[ProviderClient]] = {}
    for client in PROVIDER_CLASSES:
        platform = client.PLATFORM
        if platform in index:
            raise RuntimeError(
                f"Duplicate provider platform {platform!r}: "
                f"{index[platform].__name__} and {client.__name__} both claim it"
            )
        _check_regions(client)
        index[platform] = client
    _check_groups()
    return index


PROVIDERS_BY_PLATFORM: dict[str, type[ProviderClient]] = _build_index()


def platform_requires_key(platform: str) -> bool:
    client = PROVIDERS_BY_PLATFORM.get(platform)
    return client is not None and client.REQUIRES_KEY
