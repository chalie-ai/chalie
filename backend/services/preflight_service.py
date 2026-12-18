from services.database import Database


def run_preflight() -> dict[str, dict[str, object]]:
    components: dict[str, dict[str, object]] = {}

    try:
        conn = Database.conn()
        conn.execute('SELECT 1')
        components['database'] = {'status': 'ok', 'connected': True}
    except Exception as e:
        components['database'] = {'status': 'error', 'connected': False, 'message': str(e)}

    try:
        from services.memory_client import MemoryClientService
        MemoryClientService.create_connection().ping()
        components['memory_store'] = {'status': 'ok'}
    except Exception as e:
        components['memory_store'] = {'status': 'error', 'message': str(e)}

    try:
        import onnxruntime  # noqa: F401
        from services import embedding_service
        if embedding_service._session is not None:
            components['embeddings'] = {'status': 'ok'}
        else:
            components['embeddings'] = {'status': 'loading'}
    except Exception:
        components['embeddings'] = {
            'status': 'error',
            'message': 'The embedding runtime is unavailable. Reinstall Chalie to restore it.',
        }

    return components
