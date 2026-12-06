SOURCE: the two §12.10 bullets on Local AI and the voice path's not-loaded contract, moved verbatim from python-surface.md; plus audit note `~/notes/chalie-port/14-channels-media-providers.md` §2 (local AI stack, §2.1 the onnx chokepoint, §2.3 model provenance, §2.6 porting cost), §4 rows 19-21, §6 questions 1, 2, 4 and 7 — compressed, every number, `path:line` and quoted string kept as measured; plus decisions.md row **14**.
LOAD-WITH: channels-media.md (transports, decision 11), providers.md (the provider wire, decision 16), desktop.md (a sidecar must be signed and notarised — decision 12 deferred), decisions.md (#14 #12 #16), corrections.md


## Media, OCR and the on-device model stack — decision 14

Moved verbatim from §12.10, where they sat with the provider wire because that is where they were first measured:

- **Local AI**: of 2,708 lines, roughly **1,100** is model plumbing mapping onto `ort` + `tokenizers`; the other **~1,600** is audio DSP, English text normalisation, chunking policy, failure taxonomies and file bookkeeping — hand-written in any framework. RapidOCR is the hard one: a three-model PP-OCR pipeline (det → cls → rec) whose geometry lives inside the Python library and **has no maintained Rust equivalent** → re-implement pre/post-processing over raw `ort`, or keep a Python sidecar, which is a desktop-packaging decision → decision 14.
- Unnamed client-visible contract: the voice path returns **503 with `Retry-After: 3`** when the model is not loaded.

From the audit note, compressed with its citations kept:

- **One chokepoint.** `backend/services/onnx_session.py` (53 lines) is the only place first-party code constructs an `InferenceSession`: `build_session(model_path, sess_options, log_prefix)`, hard-coded `providers=[CPU_PROVIDER]` (`onnx_session.py:28`, used at `:44`). Its docstring is the policy: *"There is no provider selection, no accelerator, and no fallback ladder: the install ships a single CPU `onnxruntime` wheel, so a session that fails to construct is a broken install, not a cue to try a different backend. Failures propagate."* Direct `import onnxruntime` appears in exactly **four** first-party files — `onnx_session.py:37`, `embedding_service.py:66`, `voice_transcript_service.py:156`, `preflight_service.py:36` (an availability probe only) — and there is **no CUDA/CoreML/DirectML/Metal anywhere**. Chalie is a CPU-inference product.
- **OCR's cost, concretely.** `backend/services/ocr_service.py` is a **28-line** wrapper; the caller is `image_context_service.py` (96). The three models — `ch_ppocr_mobile_v2.0_cls_infer.onnx` (585 KB), `ch_PP-OCRv4_det_infer.onnx` (4.7 MB), `ch_PP-OCRv4_rec_infer.onnx` (10.9 MB), **16.2 MB** — are **inside the pip wheel**: nothing downloads, nothing to ship, but they are not in the repo either. Geometry (`cal_rec_boxes`) lives in `rapidocr_onnxruntime`.
- **Scope caveat.** The local stack is **20 files / 2,708 lines at `cf9fa264`**, **3,030 at the `rc-1.4.0` tip `3b0554a0`** (`services/spectral_gate.py` **+184 new lines**, `speech_to_text_service.py` **+180/−42**, 338 → 476). The vision path is **not** local — it is a provider call, so "voice in/out, vision, embeddings" as one group is wrong.
- **Model placement is a decision 14 dependency, not an afterthought:** 603 MB lives in `app/resources/voice-models`, deliberately outside `data/` so an upgrade keeps it (`speech_to_text_service.py:41-44`); 596 MB is downloaded **at first use** into `data/models/`; `installer/install.sh:481-498` pulls the five voice/VAD files with **no checksums**, and `installer/verify/verify-inside.sh:185-189` checks existence, not content.
- **Decision 14, verbatim (OPEN):** "OCR in v2: RapidOCR PP-OCR (det → cls → rec) over raw `ort`, or a Python sidecar for OCR alone" → consequence: "a sidecar must be shipped, signed and notarised too; no maintained Rust equivalent, the geometry lives inside the Python library"; blocked-by "12 deferred". The audit widens the question (§6 q1): decision 14 asks it about OCR alone, but "the honest scope is voice + OCR together"; q2 asks **who owns the ~1,600 lines of pre/post-processing, and does v2 inherit espeak-ng**; q10 prices both halves — re-implementing det→cls→rec means writing the box geometry that lives inside the wheel, and a sidecar means shipping a Python runtime into a notarised app plus the 16.2 MB that today rides in that wheel.
- **Terminology trap for v2:** the plan's zero `whisper` hits are correct — there is no Whisper here, Moonshine is a Whisper-*family* model — but in Laravel-for-Rust code `whisper` means Echo's client-event API (`broadcasting.md`, `websockets.md`). Consider banning the word.


## Pointers

- The five message transports, the five prompt-config channels, the naming hazard and decision 11 -> channels-media.md.
- Provider wire, retry, vault, `strata.py`, `providers.dimensions` -> providers.md.
- Sidecar mechanics, signing, notarisation (decision 12 deferred past v2) -> desktop.md.
- Five configuration layers, `CHALIE_HOME`, `src/config/filesystem.rs` -> config-identity.md.
- Audit note: `~/notes/chalie-port/14-channels-media-providers.md` (326 lines; §5.1 lists the plan edits it asked for; §6 has 16 open questions for Dylan).
