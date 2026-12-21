import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

root = Path(__file__).resolve().parents[1]
with TemporaryDirectory() as directory:
    project = Path(directory)
    command = [sys.executable, str(root / "scripts/install-skills.py")]
    for tool, folder in (("codex", ".agents"), ("claude", ".claude")):
        subprocess.run(command + [tool], cwd=project, check=True)
        base = project / folder / "skills"
        assert len(list(base.glob("*/SKILL.md"))) == 1
        assert (base / "prediq/references/README.md").read_bytes() == (root / "README.md").read_bytes()
    both = command + ["both", "--internal"]
    for _ in range(2):
        subprocess.run(both, cwd=project, check=True)
    assert len(list(project.glob("*/skills/*/SKILL.md"))) == 10
    local = base / "prediq/SKILL.md"
    local.write_text("local changes")
    assert subprocess.run(both, cwd=project, capture_output=True).returncode != 0
    assert local.read_text() == "local changes"
    print("PASS skill discovery paths, offline guides, repeated install and conflict protection")
