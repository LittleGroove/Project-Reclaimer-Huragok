"""Write the Rust db crate's fixture: the Python exporter's database (huragok/updates/rustdb.py) of a made-up install
(tests/testkit/forrust.py: fake players, a fake bot token, fake stats keys), to
HURAGOK/crates/db/tests/fixtures/python-export.db, which crates/db/tests/python_export.rs opens with the Rust code.
Write it again after changing the exporter, or when HURAGOK/crates/db/src/schema_1.sql changes (copy that to
huragok/updates/rust_schema_1.sql first: tests/updates/test_forrust.py holds the two to each other):

    python tools/rust_fixture.py
"""
import sys
import tempfile
from pathlib import Path

ENGINE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ENGINE))
sys.path.insert(0, str(ENGINE / "tests"))

from huragok.core.settings import load  # noqa: E402
from huragok.updates import rustdb  # noqa: E402
from testkit.forrust import NOW, made_up_install  # noqa: E402

FIXTURE = ENGINE.parents[1] / "HURAGOK" / "crates" / "db" / "tests" / "fixtures" / "python-export.db"


def main() -> int:
    if not FIXTURE.parents[2].is_dir():
        print(f"{FIXTURE.parents[2]} isn't there: HURAGOK/ goes beside the supervisor repository")
        return 1
    FIXTURE.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="huragok-rust-fixture-") as work:
        settings = load(str(made_up_install(Path(work) / "install")))
        done = rustdb.export(settings, FIXTURE, now=NOW, say=lambda line: print(f"  {line}"))
    print(f"Written: {FIXTURE} ({sum(done.rows.values())} rows)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
