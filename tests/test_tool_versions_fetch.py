"""Exercise bounded official metadata and checksum archive transport without network."""

from __future__ import annotations

import contextlib
import io
import json
import os
import unittest
from email.message import Message
from unittest.mock import patch
from urllib.error import HTTPError
from urllib.request import Request

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
import support
from support.tool_versions import Response, release

import tool_versions
from sourcefield_tools import binaryen


class BinaryenTransportTests(unittest.TestCase):
    """Keep HTTPS origins, redirects and body bounds explicit at the shared download boundary."""

    def test_metadata_token_is_bound_to_the_initial_api_request(self) -> None:
        """Use an explicit read-only workflow credential for the official endpoint."""
        # Arrange
        with (
            patch.dict(os.environ, {"SOURCEFIELD_BINARYEN_TOKEN": "fixture-only"}),
            patch.object(binaryen, "build_opener") as factory,
        ):
            # Act
            binaryen.open_response(binaryen.API + "/latest", asset=False)

        # Assert
        request = factory.return_value.open.call_args.args[0]
        self.assertEqual(request.unredirected_hdrs.get("Authorization"), "Bearer fixture-only")
        self.assertNotIn("Authorization", request.headers)

    def test_release_archive_stays_unauthenticated(self) -> None:
        """A credential intended for GitHub API calls must never reach an asset."""
        # Arrange
        with (
            patch.dict(os.environ, {"SOURCEFIELD_BINARYEN_TOKEN": "fixture-only"}),
            patch.object(binaryen, "build_opener") as factory,
        ):
            # Act
            binaryen.open_response(binaryen.DOWNLOAD + "/version_134.a/archive", asset=True)

        # Assert
        request = factory.return_value.open.call_args.args[0]
        self.assertIsNone(request.get_header("Authorization"))

    def test_malformed_credential_is_rejected_without_echoing_it(self) -> None:
        """A bad credential cannot insert headers or leak into an exception."""
        # Arrange
        with (
            patch.dict(os.environ, {"SOURCEFIELD_BINARYEN_TOKEN": "fixture-only\r\nexample"}),
            patch.object(binaryen, "build_opener") as factory,
            self.assertRaisesRegex(ValueError, "^invalid Binaryen metadata credential$"),
        ):
            # Act
            binaryen.open_response(binaryen.API + "/latest", asset=False)

        # Assert
        factory.assert_not_called()

    def test_token_cannot_reach_another_repository(self) -> None:
        """The origin check alone cannot authorize an arbitrary API route."""
        # Arrange
        with (
            patch.dict(os.environ, {"SOURCEFIELD_BINARYEN_TOKEN": "fixture-only"}),
            patch.object(binaryen, "build_opener") as factory,
            self.assertRaisesRegex(ValueError, "fixed official"),
        ):
            # Act
            binaryen.open_response("https://api.github.com/repos/other/repo/releases/latest", asset=False)

        # Assert
        factory.assert_not_called()

    def test_unknown_tag_syntax_fails_before_network(self) -> None:
        """The tag endpoint admits only the same tag grammar as the manifest."""
        # Arrange
        with (
            patch.object(binaryen, "open_response") as opened,
            self.assertRaisesRegex(ValueError, "canonical"),
        ):
            # Act
            binaryen.fetch_json(binaryen.API + "/tags/version_134.a?token=other")

        # Assert
        opened.assert_not_called()

    def test_workflow_scopes_credential_to_freshness_step(self) -> None:
        """Keep the repository token out of job-wide and checkout environments."""
        # Arrange
        path = support.ROOT / ".github/workflows/tool-freshness.yml"

        # Act
        workflow = path.read_text(encoding="ascii")

        # Assert
        self.assertEqual(workflow.count("github.token"), 1)
        self.assertIn(
            "        env:\n          SOURCEFIELD_BINARYEN_TOKEN: ${{ github.token }}\n"
            "        run: python3 scripts/tool_versions.py --check",
            workflow,
        )

    def test_api_exhaustion_is_a_distinct_error(self) -> None:
        """The scheduled job must distinguish quota exhaustion from a malformed release."""
        # Arrange
        headers = Message()
        headers["X-RateLimit-Remaining"] = "0"
        url = binaryen.API + "/latest"
        response = Response(b"{}")
        failure = HTTPError(url, 403, "Forbidden", headers, response)

        with patch.object(binaryen, "build_opener") as factory:
            factory.return_value.open.side_effect = failure

            # Act
            with self.assertRaisesRegex(ValueError, "API rate limit exceeded"):
                binaryen.fetch_json(url)

        # Assert
        self.assertTrue(response.closed)

    def test_http_forbidden_is_not_always_rate_limit_exhaustion(self) -> None:
        """Do not hide access errors behind a misleading quota diagnostic."""
        # Arrange
        url = binaryen.API + "/latest"
        response = Response(b"{}")
        failure = HTTPError(url, 403, "Forbidden", Message(), response)

        with patch.object(binaryen, "build_opener") as factory:
            factory.return_value.open.side_effect = failure

            # Act
            with self.assertRaisesRegex(HTTPError, "Forbidden"):
                binaryen.fetch_json(url)

        # Assert
        self.assertTrue(response.closed)

    def test_metadata_uses_fixed_endpoint_and_bounded_read(self):
        body = json.dumps(release()).encode("ascii")
        response = Response(body)
        with patch.object(binaryen, "open_response", return_value=response) as opened:
            document = binaryen.fetch_json(binaryen.API + "/latest")

        self.assertEqual(document["tag_name"], "version_133")
        opened.assert_called_once_with(binaryen.API + "/latest", asset=False)
        self.assertEqual(response.read_sizes, [1024 * 1024 + 1])

    def test_non_object_metadata_is_rejected(self) -> None:
        """A syntactically valid array cannot represent GitHub release metadata."""
        # Arrange
        response = Response(b'["unexpected payload"]')

        # Act
        with (
            patch.object(binaryen, "open_response", return_value=response),
            self.assertRaises(TypeError) as failure,
        ):
            binaryen.fetch_json(binaryen.API + "/latest")

        # Assert
        self.assertEqual(str(failure.exception), "release metadata must be a JSON object")
        self.assertTrue(response.closed)

    def assert_cli_rejection(self, payload: object, diagnostic: str) -> None:
        """Verify the real transport decoder and CLI report a sanitized, single-line error."""
        # Arrange
        response = Response(json.dumps(payload).encode("ascii"))
        stderr = io.StringIO()

        # Act
        with patch.object(binaryen, "open_response", return_value=response), contextlib.redirect_stderr(stderr):
            status = tool_versions.main(["--check"])

        # Assert
        self.assertEqual(status, 1)
        self.assertEqual(stderr.getvalue(), f"Tool version check failed: {diagnostic}\n")

    def test_cli_handles_non_object_metadata(self) -> None:
        """Prevent malformed top-level data from reaching the release inventory."""
        self.assert_cli_rejection(["unexpected payload"], "release metadata must be a JSON object")

    def test_cli_handles_malformed_release_assets(self) -> None:
        """Reject invalid nested metadata through the same command error path."""
        document = release()
        document["assets"][0] = "unexpected payload"

        self.assert_cli_rejection(document, "Binaryen release assets must be named objects")

    def test_arbitrary_metadata_endpoint_is_rejected(self) -> None:
        """Reject foreign repositories before opening a connection."""
        # Arrange
        endpoint = "https://api.github.com/repos/attacker/binaryen/releases/latest"

        # Act
        with patch.object(binaryen, "open_response") as opened, self.assertRaisesRegex(ValueError, "fixed official"):
            binaryen.fetch_json(endpoint)

        # Assert
        opened.assert_not_called()

    def test_oversized_metadata_is_rejected(self) -> None:
        """Limit unannounced response bodies before decoding any JSON."""
        # Arrange
        response = Response(b" " * (1024 * 1024 + 1))

        # Act
        with (
            patch.object(binaryen, "open_response", return_value=response),
            self.assertRaisesRegex(ValueError, "exceeds 1 MiB"),
        ):
            binaryen.fetch_json(binaryen.API + "/latest")

        # Assert
        self.assertEqual(response.read_sizes, [1024 * 1024 + 1])

    def assert_response_rejected(self, response: Response, message: str) -> None:
        """Reject one response's metadata before reading its body."""
        # Arrange
        endpoint = binaryen.API + "/latest"

        # Act
        with (
            patch.object(binaryen, "open_response", return_value=response),
            self.assertRaisesRegex(ValueError, message),
        ):
            binaryen.fetch_json(endpoint)

        # Assert
        self.assertEqual(response.read_sizes, [])

    def test_wrong_response_host_is_rejected(self):
        self.assert_response_rejected(Response(b"{}", url="https://attacker.invalid/"), "approved origin")

    def test_changed_api_path_is_rejected(self):
        self.assert_response_rejected(Response(b"{}", url=binaryen.API + "/other"), "endpoint changed")

    def test_http_error_is_rejected(self):
        self.assert_response_rejected(Response(b"{}", status=500), "status 200")

    def test_oversized_content_length_is_rejected(self):
        self.assert_response_rejected(Response(b"{}", **{"Content-Length": "1048577"}), "admitted size")

    def test_nondecimal_content_length_is_rejected(self):
        self.assert_response_rejected(Response(b"{}", **{"Content-Length": "-1"}), "bounded decimal")

    def test_transport_has_no_ambient_proxy_and_uses_timeout(self):
        with patch.object(binaryen, "build_opener") as factory:
            binaryen.open_response(binaryen.API + "/latest", asset=False)

        handlers = factory.call_args.args
        self.assertEqual(handlers[0].proxies, {})
        self.assertIsInstance(handlers[1], binaryen.AssetRedirects)
        self.assertEqual(factory.return_value.open.call_args.kwargs, {"timeout": 30})

    def test_release_cdn_redirect_is_admitted_without_credentials(self):
        handler = binaryen.AssetRedirects(True)
        request = Request(
            "https://github.com/archive", headers={"Authorization": "private", "Proxy-Authorization": "private"}
        )

        redirect = handler.redirect_request(
            request, None, 302, "Found", {}, "https://release-assets.githubusercontent.com/file?sig=abc"
        )

        self.assertEqual(redirect.full_url, "https://release-assets.githubusercontent.com/file?sig=abc")
        self.assertIsNone(redirect.get_header("Authorization"))
        self.assertIsNone(redirect.get_header("Proxy-authorization"))

    def assert_redirect_rejected(self, destination, *, asset=True):
        """Submit one unsafe redirect to the actual pre-request origin guard."""
        handler = binaryen.AssetRedirects(asset)
        request = Request("https://github.com/archive")

        with self.assertRaises(ValueError):
            handler.redirect_request(request, None, 302, "Found", {}, destination)

    def test_metadata_redirect_is_rejected(self):
        self.assert_redirect_rejected(binaryen.API + "/latest", asset=False)

    def test_foreign_redirect_is_rejected(self):
        self.assert_redirect_rejected("https://attacker.invalid/file")

    def test_https_downgrade_is_rejected(self):
        self.assert_redirect_rejected("http://release-assets.githubusercontent.com/file")

    def test_credential_bearing_redirect_is_rejected(self):
        self.assert_redirect_rejected("https://private@release-assets.githubusercontent.com/file")

    def test_nonstandard_port_is_rejected(self):
        self.assert_redirect_rejected("https://release-assets.githubusercontent.com:444/file")

    def test_redirect_loop_is_bounded(self):
        handler = binaryen.AssetRedirects(True)
        handler.count = 4

        with self.assertRaisesRegex(ValueError, "redirects"):
            handler.redirect_request(
                Request("https://github.com/archive"), None, 302, "Found", {}, "https://github.com/archive"
            )


if __name__ == "__main__":
    unittest.main()
