#!/usr/bin/env python3
"""Regression tests for the privacy architecture guard."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.check_privacy import (
    ALLOWED_PRE_RENDERED_AUDIO_ROOT,
    SOURCE_PATTERNS,
    WEB_CODE_PATTERNS,
    approved_network_reference,
    pre_rendered_audio_files,
    sensitive_log_field,
    validate_csp,
)


VALID_POLICY = (
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; "
    "object-src 'none'; base-uri 'none'; form-action 'none'; style-src 'self'; img-src 'self' data:"
)


class ContentSecurityPolicyTests(unittest.TestCase):
    def test_accepts_exact_required_directives(self) -> None:
        self.assertEqual(validate_csp(VALID_POLICY, Path("site/index.html")), [])

    def test_accepts_stricter_static_page_connection_policy(self) -> None:
        policy = VALID_POLICY.replace("connect-src 'self'", "connect-src 'none'")
        self.assertEqual(validate_csp(policy, Path("site/privacy.html")), [])

    def test_rejects_an_additional_connect_source(self) -> None:
        policy = VALID_POLICY.replace("connect-src 'self'", "connect-src 'self' https://example.com")
        errors = validate_csp(policy, Path("site/index.html"))
        self.assertTrue(any("must be exactly" in error for error in errors))

    def test_rejects_duplicate_directives(self) -> None:
        policy = "connect-src https://example.com; " + VALID_POLICY
        errors = validate_csp(policy, Path("site/index.html"))
        self.assertTrue(any("duplicate `connect-src`" in error for error in errors))

    def test_reports_a_missing_required_directive(self) -> None:
        policy = VALID_POLICY.replace("form-action 'none'", "")
        errors = validate_csp(policy, Path("site/index.html"))
        self.assertTrue(any("CSP is missing `form-action 'none'`" in error for error in errors))


    def test_rejects_looser_script_style_and_image_sources(self) -> None:
        for current, looser in (
            ("script-src 'self'", "script-src 'self' 'unsafe-inline'"),
            ("style-src 'self'", "style-src 'self' https://example.com"),
            ("img-src 'self' data:", "img-src *"),
            ("; img-src 'self' data:", ""),
        ):
            policy = VALID_POLICY.replace(current, looser)
            self.assertNotEqual(validate_csp(policy, Path("site/index.html")), [], looser)


class SensitiveLoggingTests(unittest.TestCase):
    def test_rejects_a_field_captured_by_the_format_string(self) -> None:
        self.assertEqual(sensitive_log_field('info!("captured {text}");'), "text")
        self.assertEqual(sensitive_log_field('info!("captured {word:?} now");'), "word")

    def test_allows_the_same_word_as_prose_or_escaped_braces(self) -> None:
        self.assertIsNone(sensitive_log_field('info!("no text for {count} edits");'))
        self.assertIsNone(sensitive_log_field('info!("literal {{text}}");'))

    def test_rejects_exact_physical_key_fields(self) -> None:
        self.assertEqual(sensitive_log_field('debug!(?key, "playback failed");'), "key")
        self.assertEqual(
            sensitive_log_field('warn!(keycode = ?event.keycode, "listener failed");'),
            "keycode",
        )

    def test_allows_privacy_preserving_key_categories(self) -> None:
        self.assertIsNone(sensitive_log_field('debug!(?cue, "keyboard sound unavailable");'))


class BundledAudioTests(unittest.TestCase):
    def test_detects_pre_rendered_audio_case_insensitively(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            wav = root / "event.WAV"
            wav.write_bytes(b"RIFF")
            (root / "notes.txt").write_text("generated locally", encoding="utf-8")

            self.assertEqual(pre_rendered_audio_files((root,)), [wav])

    def test_accepts_missing_asset_roots(self) -> None:
        with TemporaryDirectory() as directory:
            missing = Path(directory) / "missing"
            self.assertEqual(pre_rendered_audio_files((missing,)), [])

    def test_exempts_the_documented_anime_event_cue_exception(self) -> None:
        self.assertEqual(
            pre_rendered_audio_files((ALLOWED_PRE_RENDERED_AUDIO_ROOT,)), []
        )

    def test_still_detects_pre_rendered_audio_outside_the_exception(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            wav = root / "sounds" / "anime" / "event.wav"
            wav.parent.mkdir(parents=True)
            wav.write_bytes(b"RIFF")

            self.assertEqual(pre_rendered_audio_files((root,)), [wav])


class BrowserPrivacyApiTests(unittest.TestCase):
    def test_rejects_microphone_capture_apis(self) -> None:
        pattern = WEB_CODE_PATTERNS["microphone capture API"]
        self.assertIsNotNone(pattern.search("navigator.mediaDevices.getUserMedia({ audio: true })"))
        self.assertIsNotNone(pattern.search("new MediaRecorder(stream)"))

    def test_rejects_webrtc_even_with_connect_src_none(self) -> None:
        pattern = WEB_CODE_PATTERNS["WebRTC API"]
        self.assertIsNotNone(pattern.search("new RTCPeerConnection()"))


    def test_rejects_requests_made_through_resources_and_imports(self) -> None:
        for label, code in (
            ("image request", 'new Image().src = "/pixel"'),
            ("external module import", 'await import("https://example.com/a.js")'),
            ("external module import", "import x from '//example.com/a.js'"),
            ("external resource assignment", "element.src = `https://example.com/a`"),
        ):
            self.assertIsNotNone(WEB_CODE_PATTERNS[label].search(code), code)
        self.assertIsNone(WEB_CODE_PATTERNS["external module import"].search(
            'import init from "./wasm/upyr_wasm.js"'))


class NativeNetworkTests(unittest.TestCase):
    def test_rejects_system_network_apis_and_commands(self) -> None:
        for label, code in (
            ("system network API", "NSURLSession::sharedSession()"),
            ("system network API", "WinHttpOpen(ptr)"),
            ("network command", 'Command::new("curl")'),
            ("network command", 'Command::new( "/usr/bin/curl" )'),
            ("network command", 'Command::new("powershell.exe")'),
        ):
            self.assertIsNotNone(SOURCE_PATTERNS[label].search(code), code)
        self.assertIsNone(SOURCE_PATTERNS["network command"].search('Command::new("setxkbmap")'))


class ManualUpdateExceptionTests(unittest.TestCase):
    def test_ureq_is_allowed_only_in_the_manual_update_module(self) -> None:
        self.assertTrue(approved_network_reference(
            Path("src/settings/updates.rs"), "HTTP client API", "ureq::"))
        for path in ("src/app.rs", "src/settings.rs", "crates/upyr-core/src/lib.rs",
                     "crates/upyr-wasm/src/lib.rs", "other/src/settings/updates.rs"):
            self.assertFalse(approved_network_reference(Path(path), "HTTP client API", "ureq::"))

    def test_exception_does_not_allow_other_clients_sockets_or_telemetry(self) -> None:
        for label, symbol in (("HTTP client API", "reqwest::"),
                              ("native socket API", "TcpStream"),
                              ("telemetry SDK API", "sentry::")):
            self.assertFalse(approved_network_reference(
                Path("src/settings/updates.rs"), label, symbol))


if __name__ == "__main__":
    unittest.main()
