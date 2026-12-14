"""Exercise the shipped stdio launchers from the directory bundles on this host."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from queue import Queue
import shutil
import stat
import subprocess
import tempfile
from threading import Thread
from zipfile import ZipFile


def snapshot(workspace):
    return {file.relative_to(workspace): file.read_bytes() for file in workspace.rglob("*") if file.is_file()}


def validate_wire(server, version):
    responses = Queue()

    def receive():
        for line in server.stdout:
            responses.put(json.loads(line))
        responses.put(None)

    Thread(target=receive, daemon=True).start()
    last_id = 0

    def rpc(method, params=None, notification=False):
        nonlocal last_id
        request = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            request["params"] = params
        if not notification:
            last_id += 1
            request["id"] = last_id
        server.stdin.write(json.dumps(request) + "\n")
        server.stdin.flush()
        if notification:
            return None
        reply = responses.get(timeout=10)
        assert reply and reply.get("id") == last_id, reply
        assert "error" not in reply, reply
        return reply["result"]

    init = rpc("initialize", {
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": {"name": "lingva-directory-smoke", "version": "1"},
    })
    assert (init["serverInfo"]["name"], init["serverInfo"]["version"]) == ("lingva", version), init
    rpc("notifications/initialized", notification=True)
    tools = rpc("tools/list", {})["tools"]
    assert len(tools) == 1 and tools[0]["name"] == "check_localization", tools
    assert tools[0]["annotations"]["readOnlyHint"] is True, tools

    def check(locale="ru", **focus):
        return rpc("tools/call", {"name": "check_localization", "arguments": {"locale": locale, **focus}})

    def findings(result):
        assert not result.get("isError"), result
        return {
            item["key"]: (
                item["status"],
                item.get("sourceLocale"),
                [(location["file"], location["line"]) for location in item["locations"]],
            )
            for item in result["structuredContent"]["entries"]
        }

    assert findings(check(keys=["home"])) == {"home": ("resolved", "ru", [])}
    assert findings(check(keys=["checkout.pay"])) == {"checkout.pay": ("fallback", "en", [])}
    assert findings(check(keys=["checkout.refund"])) == {"checkout.refund": ("missing", None, [])}
    assert findings(check(sourceFiles=["src/checkout.js"])) == {
        "checkout.pay": ("fallback", "en", [("src/checkout.js", 1)]),
        "checkout.refund": ("missing", None, [("src/checkout.js", 2)]),
        "home": ("resolved", "ru", [("src/checkout.js", 3)]),
    }
    assert findings(check(locale="en", keys=["checkout.pay"])) == {
        "checkout.pay": ("resolved", "en", []),
    }
    invalid_locale = check(locale="zz", keys=["home"])
    assert invalid_locale.get("isError") and "Unknown locale" in invalid_locale["content"][0]["text"], invalid_locale
    outside = check(sourceFiles=["../outside.js"])
    assert outside.get("isError"), outside
    print("Resolved, fallback and missing keys match the example. Invalid locale and outside paths are rejected.")


def smoke(bundle, folder, node, claude):
    package_root = folder / ("Claude package" if claude else "OpenAI package")
    with ZipFile(bundle) as archive:
        for member in archive.infolist():
            relative = Path(member.filename)
            mode = member.external_attr >> 16
            assert not relative.is_absolute() and ".." not in relative.parts, member
            assert stat.S_ISREG(mode), member
            file = Path(archive.extract(member, package_root))
            if os.name != "nt":
                file.chmod(stat.S_IMODE(mode))
    manifest = ".claude-plugin/plugin.json" if claude else "plugin.json"
    metadata = json.loads((package_root / manifest).read_text(encoding="utf-8"))
    if not claude:
        presentation = metadata["extensions"]["com.openai"]["interface"]
        for field in ("displayName", "shortDescription"):
            assert 0 < len(presentation[field]) <= 30, field
    version = metadata["version"]
    workspace = folder / ("Claude example checkout" if claude else "Codex example checkout")
    shutil.copytree(package_root / "example", workspace)
    (folder / "outside.js").write_text("t('outside.key');\n")
    before = snapshot(workspace)
    filename = ".mcp.json" if claude else "mcp.json"
    config = json.loads((package_root / filename).read_text(encoding="utf-8"))["mcpServers"]["lingva"]
    assert config["command"] == "node", config
    placeholder = "${CLAUDE_PLUGIN_ROOT}" if claude else "${PLUGIN_ROOT}"
    args = [arg.replace(placeholder, str(package_root)) for arg in config["args"]]
    env = dict(os.environ, PATH=str(node.parent))
    # Exercise Claude's explicit project context and Codex's working-directory context.
    env["CLAUDE_PROJECT_DIR"] = str(workspace if claude else package_root)
    assert not shutil.which("lingva", path=env["PATH"])
    with subprocess.Popen(
        [node, *args],
        cwd=package_root if claude else workspace,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as server:
        try:
            validate_wire(server, version)
        finally:
            server.stdin.close()
            try:
                exit_code = server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
                raise
    assert exit_code == 0, exit_code
    assert snapshot(workspace) == before, "The workspace changed while running the read-only tool."
    print(f"{bundle.name} passed without a separate Lingva CLI on PATH.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path, help="Output of prepare-plugin-packages.py")
    args = parser.parse_args()
    node = shutil.which("node")
    if not node:
        parser.error("Node.js is required on PATH.")
    # Use the outputs from our builder and verify their recorded checksums.
    checksums = {}
    for line in (args.packages / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        checksum, filename = line.split("  ", maxsplit=1)
        checksums[filename] = checksum
    with tempfile.TemporaryDirectory(prefix="lingva-directory-smoke-") as tmp:
        for platform, claude in (("openai", False), ("claude", True)):
            bundle, = args.packages.glob(f"lingva-{platform}-*.zip")
            assert sha256(bundle.read_bytes()).hexdigest() == checksums[bundle.name]
            smoke(bundle.resolve(), Path(tmp).resolve(), Path(node).resolve(), claude)


if __name__ == "__main__":
    main()
