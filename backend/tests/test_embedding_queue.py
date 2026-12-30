import threading
import time
import uuid

import pytest

from services.embedding_service import get_embedding_service, EmbeddingService


def _model_available() -> bool:
    from services.embedding_service import _model_dir
    return (_model_dir() / "onnx" / "model.onnx").exists()


_SKIP = pytest.mark.skipif(
    not _model_available(),
    reason="gte-modernbert-base not cached — skip to avoid 300MB download in CI.",
)


@pytest.fixture(scope="module")
def emb_svc() -> EmbeddingService:
    svc = get_embedding_service()
    svc.generate_embedding("warmup")
    return svc


@_SKIP
@pytest.mark.integration
class TestConcurrentCallsSerializeViaQueue:
    # Bug reported on 2026-04-29: concurrent embedding calls ran inference in parallel and ran out of memory
    def test_concurrent_callers_all_succeed_and_execution_is_serialized(self, emb_svc: EmbeddingService) -> None:
        N = 8
        texts = [f"concurrent-serialization-probe-{uuid.uuid4()}" for _ in range(N)]

        baseline_times = []
        for _ in range(3):
            bt = f"baseline-{uuid.uuid4()}"
            t0 = time.perf_counter()
            emb_svc.generate_embedding(bt)
            baseline_times.append(time.perf_counter() - t0)
        baseline_times.sort()
        single_call_time = baseline_times[1]

        results: list[object] = [None] * N
        errors: list[Exception] = []

        def worker(i: int) -> None:
            try:
                results[i] = emb_svc.generate_embedding(texts[i])
            except Exception as exc:
                errors.append(exc)

        threads = [threading.Thread(target=worker, args=(i,)) for i in range(N)]

        wall_start = time.perf_counter()
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=120)
        wall_clock = time.perf_counter() - wall_start

        assert not errors, f"Worker raised: {errors}"

        for i, vec in enumerate(results):
            assert vec is not None, f"Thread {i} returned None"
            assert isinstance(vec, list), f"Thread {i}: expected list, got {type(vec)}"
            assert len(vec) == 768, f"Thread {i}: expected 768 dims, got {len(vec)}"

        threshold = 2.5 * single_call_time
        assert wall_clock >= threshold, (
            f"Wall-clock {wall_clock:.2f}s < threshold {threshold:.2f}s "
            f"(median single={single_call_time:.3f}s × 2.5). "
            f"Inference appears parallel — queue serialization may be broken."
        )
