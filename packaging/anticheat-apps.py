#!/usr/bin/env python3
"""Rebuild src/library/data/anticheat-steam-apps.json.

Usage: anticheat-apps.py games.json LICENSE COMMIT

The inputs are files of https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet at
COMMIT. Only Steam app ids and the names of the anti-cheat systems are kept.
"""

import json
import sys
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / "src/library/data/anticheat-steam-apps.json"


def main():
    games, license_file, commit = sys.argv[1:]
    apps = {}
    for game in json.loads(Path(games).read_text(encoding="utf-8")):
        app = game["storeIds"].get("steam")
        if app and game["anticheats"]:
            apps.setdefault(int(app), set()).update(game["anticheats"])
    head = {
        "source": "https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet",
        "commit": commit,
        "license": Path(license_file).read_text(encoding="utf-8").strip(),
    }
    lines = [f"  {json.dumps(key)}: {json.dumps(value, ensure_ascii=False)}," for key, value in head.items()]
    rows = [f"    \"{app}\": {json.dumps(sorted(names), ensure_ascii=False)}" for app, names in sorted(apps.items())]
    TARGET.write_text("{\n" + "\n".join(lines) + "\n  \"apps\": {\n" + ",\n".join(rows) + "\n  }\n}\n", encoding="utf-8")
    print(f"{len(apps)} Steam-Spiele übernommen.")


if __name__ == "__main__":
    main()
