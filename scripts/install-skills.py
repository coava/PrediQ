"""Install project-local PrediQ skills for Claude Code and Codex."""
import argparse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def install(project, tool, internal):
    destinations = {"claude": ".claude", "codex": ".agents"}
    plan = {}
    for key, directory in destinations.items():
        if tool not in ("both", key):
            continue
        for name in ["prediq"] + (["prediq-development", "prediq-review",
                                  "prediq-testing", "prediq-release"] if internal else []):
            dest = project / directory / "skills" / name
            for file in ("SKILL.md", "agents/openai.yaml"):
                plan[dest / file] = ROOT / "skills" / name / file
            if name == "prediq":
                for file in ("README.md", "docs/native-interop.md"):
                    plan[dest / "references" / Path(file).name] = ROOT / file
    pending = {}
    for path, source in plan.items():
        data = source.read_bytes()
        if path.resolve() != path or path.is_symlink():
            raise SystemExit(f"Refusing redirected destination {path}")
        if path.exists():
            if not path.is_file() or path.read_bytes() != data:
                raise SystemExit(f"Existing file differs. Review or move it before installing: {path}")
        else:
            pending[path] = data
    for path, data in pending.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as out:
            out.write(data)
    print(f"Installed {len(pending)} files in {project}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tool", choices=["codex", "claude", "both"])
    parser.add_argument("--project", type=Path, default=Path.cwd())
    parser.add_argument("--internal", action="store_true", help="Include four maintainer skills")
    args = parser.parse_args()
    install(args.project.resolve(), args.tool, args.internal)
