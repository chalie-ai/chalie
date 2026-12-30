
import concurrent.futures
import hashlib
import json
import logging
import os
import queue
import threading
from pathlib import Path
from typing import TYPE_CHECKING, List, Optional, cast

import numpy as np

from services.onnx_session import build_session

if TYPE_CHECKING:
    from services.memory_store import MemoryStore

logger = logging.getLogger(__name__)

_MODEL_ID = "Alibaba-NLP/gte-modernbert-base"
_MODEL_SUBDIR = "gte-modernbert-base"
_ONNX_FILENAME = "onnx/model.onnx"

_MODEL_MAX_TOKENS = 8192

_session = None
_tokenizer = None
_output_names: List[str] = []
_input_names: List[str] = []
_model_lock = threading.Lock()

_CACHE_TTL = 3600
_CACHE_PREFIX = 'emb:'


def _model_dir() -> Path:
    from services.file_mapper_service import FileMapperService
    base = FileMapperService.get_models_path(_MODEL_SUBDIR)
    base.mkdir(parents=True, exist_ok=True)
    return base


def _resolve_thread_count() -> int:
    override = os.environ.get("CHALIE_ORT_INTRA_THREADS")
    if override:
        try:
            n = int(override)
            if n >= 1:
                return n
        except ValueError:
            logger.warning(f"[EMBEDDING] Ignoring non-integer CHALIE_ORT_INTRA_THREADS={override!r}")
    cpu = os.cpu_count() or 2
    return min(4, max(2, cpu // 2))


def _build_session() -> tuple[object, Path]:
    import onnxruntime as ort
    from huggingface_hub import hf_hub_download

    model_dir = _model_dir()
    onnx_path = model_dir / "onnx" / "model.onnx"
    ort_ver = ort.__version__.replace(".", "_")
    optimized_path = model_dir / "onnx" / f"model.optimized.{ort_ver}.onnx"

    if not onnx_path.exists():
        logger.info("[EMBEDDING] Downloading gte-modernbert-base (~300MB, first run)...")
        try:
            hf_hub_download(repo_id=_MODEL_ID, filename=_ONNX_FILENAME, local_dir=str(model_dir))
            logger.info(f"[EMBEDDING] Model saved to {onnx_path}")
        except Exception as e:
            logger.exception(f"[EMBEDDING] Failed to download model: {e}")
            raise

    opts = ort.SessionOptions()
    opts.intra_op_num_threads = _resolve_thread_count()
    opts.inter_op_num_threads = 1
    opts.enable_mem_pattern = True
    opts.enable_cpu_mem_arena = False

    if optimized_path.exists():
        load_path = optimized_path
        opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_DISABLE_ALL
        logger.info(f"[EMBEDDING] Loading pre-optimized model (ORT {ort.__version__})")
    else:
        load_path = onnx_path
        opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_EXTENDED
        opts.optimized_model_filepath = str(optimized_path)

    session = build_session(
        load_path, sess_options=opts, log_prefix="[EMBEDDING]"
    )
    return session, onnx_path


def _tokenizer_path() -> str:
    from huggingface_hub import hf_hub_download  # noqa: PLC0415

    try:
        tokenizer_path = hf_hub_download(_MODEL_ID, "tokenizer.json", local_files_only=True)
        logger.info("[EMBEDDING] Tokenizer loaded from cache")
    except Exception:
        logger.info("[EMBEDDING] Downloading tokenizer...")
        tokenizer_path = hf_hub_download(_MODEL_ID, "tokenizer.json")
    return tokenizer_path


def _get_session_and_tokenizer() -> tuple[object, object]:
    global _session, _tokenizer, _output_names, _input_names

    if _session is not None and _tokenizer is not None:
        return _session, _tokenizer

    with _model_lock:
        if _session is not None and _tokenizer is not None:
            return _session, _tokenizer

        from tokenizers import Tokenizer  # noqa: PLC0415

        session, onnx_path = _build_session()

        from onnxruntime import InferenceSession as _IS  # noqa: PLC0415
        _output_names = [o.name for o in cast(_IS, session).get_outputs()]
        _input_names = [i.name for i in cast(_IS, session).get_inputs()]
        logger.debug(f"[EMBEDDING] Inputs: {_input_names}, outputs: {_output_names}")

        tokenizer_path = _tokenizer_path()
        tokenizer = Tokenizer.from_file(tokenizer_path)
        pad_id = tokenizer.token_to_id("[PAD]")
        if pad_id is None:
            raise RuntimeError(f"[EMBEDDING] tokenizer.json for {_MODEL_ID} has no [PAD] token")
        tokenizer.enable_truncation(_MODEL_MAX_TOKENS)
        tokenizer.enable_padding(pad_id=pad_id, pad_token="[PAD]")

        _session = session
        _tokenizer = tokenizer

        size_mb = onnx_path.stat().st_size / (1024 * 1024)
        logger.info(f"[EMBEDDING] gte-modernbert-base ready ({size_mb:.0f}MB, ONNX)")
        return _session, _tokenizer


def _mean_pool(last_hidden_state: np.ndarray, attention_mask: np.ndarray) -> np.ndarray:
    mask = attention_mask[..., np.newaxis].astype(np.float32)
    sum_emb = (last_hidden_state * mask).sum(axis=1)
    sum_mask = mask.sum(axis=1).clip(min=1e-9)
    return cast(np.ndarray, sum_emb / sum_mask)


def _l2_normalize(embeddings: np.ndarray) -> np.ndarray:
    norms = np.linalg.norm(embeddings, axis=-1, keepdims=True).clip(min=1e-9)
    return cast(np.ndarray, embeddings / norms)


def _encode_batch(texts: List[str]) -> np.ndarray:
    from onnxruntime import InferenceSession as _IS  # noqa: PLC0415
    from tokenizers import Tokenizer as _Tok  # noqa: PLC0415
    session, tokenizer = _get_session_and_tokenizer()

    encoded = cast(_Tok, tokenizer).encode_batch(texts)
    input_ids = np.asarray([e.ids for e in encoded], dtype=np.int64)
    attention_mask = np.asarray([e.attention_mask for e in encoded], dtype=np.int64)

    feed = {"input_ids": input_ids, "attention_mask": attention_mask}
    if "token_type_ids" in _input_names:
        feed["token_type_ids"] = np.zeros_like(input_ids)

    outputs = cast(_IS, session).run(None, feed)

    if "sentence_embedding" in _output_names:
        pooled = outputs[_output_names.index("sentence_embedding")]
    else:
        last_hidden = outputs[_output_names.index("last_hidden_state")]
        pooled = _mean_pool(last_hidden, attention_mask)

    return _l2_normalize(pooled).astype(np.float32)


def _cache_key(text: str) -> str:
    return _CACHE_PREFIX + hashlib.sha256(text.encode('utf-8')).hexdigest()[:16]


def _get_store() -> object:
    from services.memory_client import MemoryClientService
    return MemoryClientService.create_connection()


_embedding_queue: queue.Queue[tuple[List[str], concurrent.futures.Future[np.ndarray]]] = queue.Queue()
_embedding_worker_started = threading.Lock()
_embedding_worker_running = False


def _run_embedding_worker() -> None:
    while True:
        texts, future = _embedding_queue.get()
        try:
            result = _encode_batch(texts)
            future.set_result(result)
        except Exception as exc:
            future.set_exception(exc)


def _ensure_worker_started() -> None:
    global _embedding_worker_running
    if _embedding_worker_running:
        return
    with _embedding_worker_started:
        if _embedding_worker_running:
            return
        t = threading.Thread(target=_run_embedding_worker, name="embedding-worker", daemon=True)
        t.start()
        _embedding_worker_running = True


def _submit_for_inference(texts: List[str], mp: object = None) -> np.ndarray:
    _ensure_worker_started()
    future: concurrent.futures.Future[np.ndarray] = concurrent.futures.Future()
    _embedding_queue.put((texts, future))
    metrics = getattr(mp, '_metrics', None) if mp is not None else None
    if metrics is None:
        return future.result()
    with metrics.stage('embedding_wait'):
        return future.result()


_embedding_service_instance = None


def get_embedding_service() -> 'EmbeddingService':
    global _embedding_service_instance
    if _embedding_service_instance is None:
        _embedding_service_instance = EmbeddingService()
    return _embedding_service_instance


class EmbeddingService:

    def _cache_get(self, text: str) -> Optional[list[float]]:
        try:
            store = _get_store()
            raw = cast("MemoryStore", store).get(_cache_key(text))
            if raw is not None:
                return cast(list[float], json.loads(raw))
        except Exception:
            pass
        return None

    def _cache_put(self, text: str, embedding: list[float]) -> None:
        try:
            store = _get_store()
            cast("MemoryStore", store).set(_cache_key(text), json.dumps(embedding), ex=_CACHE_TTL)
        except Exception:
            pass

    def generate_embedding(self, text: str, mp: object = None) -> list[float]:
        cached = self._cache_get(text)
        if cached is not None:
            return cached

        try:
            embedding = cast(list[float], _submit_for_inference([text], mp)[0].tolist())
            self._cache_put(text, embedding)
            return embedding
        except Exception as e:
            logger.exception(f"[EMBEDDING] Generation failed: {e}")
            raise

    def generate_embedding_np(self, text: str, mp: object = None) -> np.ndarray:
        cached = self._cache_get(text)
        if cached is not None:
            return np.array(cached, dtype=np.float32)

        try:
            embedding = cast(np.ndarray, _submit_for_inference([text], mp)[0])
            self._cache_put(text, embedding.tolist())
            return embedding
        except Exception as e:
            logger.exception(f"[EMBEDDING] Generation failed: {e}")
            raise
