import logging
import mimetypes

logger = logging.getLogger(__name__)


def extract_text(file_path: str, mime_type: str | None = None) -> str:
    if not mime_type:
        mime_type = detect_mime_type(file_path)

    if mime_type.startswith('image/'):
        raise ValueError(
            f"extract_text cannot read '{mime_type}': images are described, not extracted. "
            "Route images to services.image_description.ImageDescription()."
        )

    extractors = {
        'application/pdf': _extract_pdf,
        'application/vnd.openxmlformats-officedocument.wordprocessingml.document': _extract_docx,
        'application/vnd.openxmlformats-officedocument.presentationml.presentation': _extract_pptx,
        'text/plain': _extract_plain,
        'text/markdown': _extract_plain,
    }

    extractor = extractors.get(mime_type)
    if extractor:
        return extractor(file_path)

    if mime_type.startswith('text/'):
        return _extract_plain(file_path)

    logger.warning(f"[TEXT EXTRACTOR] Unsupported mime type '{mime_type}' — attempting plain read")
    return _extract_plain(file_path)


def extract_html(html: str, url: str | None = None) -> str:
    if not html or not html.strip():
        return ''

    try:
        import trafilatura
        content = trafilatura.extract(html, url=url, include_comments=False, include_links=True)
        if content and content.strip():
            return content.strip()
    except Exception as e:
        logger.debug(f'[TEXT EXTRACTOR] trafilatura failed: {e}')

    return ''


def detect_mime_type(file_path: str) -> str:
    mime_type, _ = mimetypes.guess_type(file_path)
    return mime_type or 'text/plain'


def _extract_pdf(path: str) -> str:
    try:
        import pdfplumber
    except ImportError:
        logger.exception('[TEXT EXTRACTOR] pdfplumber not installed — cannot extract PDF')
        return ''

    try:
        pages = []
        with pdfplumber.open(path) as pdf:
            for i, page in enumerate(pdf.pages):
                page_text = page.extract_text() or ''

                tables = page.extract_tables()
                if tables:
                    for table in tables:
                        rows = []
                        for row in table:
                            cells = [str(cell or '').strip() for cell in row]
                            rows.append(' | '.join(cells))
                        page_text += '\n' + '\n'.join(rows)

                if page_text.strip():
                    pages.append(f"[Page {i + 1}]\n{page_text.strip()}")

        return '\n\n'.join(pages)

    except Exception as e:
        logger.exception(f'[TEXT EXTRACTOR] PDF extraction failed: {e}')
        return ''


def _extract_docx(path: str) -> str:
    try:
        from docx import Document
    except ImportError:
        logger.exception('[TEXT EXTRACTOR] python-docx not installed — cannot extract DOCX')
        return ''

    try:
        doc = Document(path)
        parts = []

        for element in doc.element.body:
            tag = element.tag.split('}')[-1] if '}' in element.tag else element.tag
            if tag == 'p':
                for para in doc.paragraphs:
                    if para._element == element:
                        text = para.text.strip()
                        if text:
                            if para.style and para.style.name.startswith('Heading'):
                                level = para.style.name.replace('Heading ', '').replace('Heading', '1')
                                try:
                                    level = int(level)
                                except ValueError:
                                    level = 1
                                parts.append(f"{'#' * level} {text}")
                            else:
                                parts.append(text)
                        break
            elif tag == 'tbl':
                for table in doc.tables:
                    if table._element == element:
                        rows = []
                        for row in table.rows:
                            cells = [cell.text.strip() for cell in row.cells]
                            rows.append(' | '.join(cells))
                        parts.append('\n'.join(rows))
                        break

        return '\n\n'.join(parts)

    except Exception as e:
        logger.exception(f'[TEXT EXTRACTOR] DOCX extraction failed: {e}')
        return ''


def _extract_pptx(path: str) -> str:
    try:
        from pptx import Presentation
    except ImportError:
        logger.exception('[TEXT EXTRACTOR] python-pptx not installed — cannot extract PPTX')
        return ''

    try:
        prs = Presentation(path)
        slides = []

        for i, slide in enumerate(prs.slides):
            texts = []
            for shape in slide.shapes:
                if shape.has_text_frame:
                    for para in shape.text_frame.paragraphs:
                        text = para.text.strip()
                        if text:
                            texts.append(text)
            if texts:
                slides.append(f"[Slide {i + 1}]\n" + '\n'.join(texts))

        return '\n\n'.join(slides)

    except Exception as e:
        logger.exception(f'[TEXT EXTRACTOR] PPTX extraction failed: {e}')
        return ''


def _extract_plain(path: str) -> str:
    try:
        with open(path, 'r', encoding='utf-8', errors='replace') as f:
            return f.read()
    except Exception as e:
        logger.exception(f'[TEXT EXTRACTOR] Plain text read failed: {e}')
        return ''
