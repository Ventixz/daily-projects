"""A document scanner built from scratch on numpy: edges, outline, perspective warp, threshold."""

from .scanner import scan, find_document, ScanResult

__all__ = ["scan", "find_document", "ScanResult"]
