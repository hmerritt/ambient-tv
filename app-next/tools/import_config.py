"""Import only recognized string literals. Never execute the existing JS config."""
import json
import pathlib
import re

root = pathlib.Path(__file__).resolve().parents[1]
old = (root.parent / "app/env.js").read_text(encoding="utf-8")
values = dict(re.findall(r'^\s*(\w+):\s*("(?:[^"\\]|\\.)*"|\d+)', old, re.M))
values = {k: json.loads(v) for k, v in values.items()}
config = json.loads((root / "config/example.json").read_text())
server = values.get("FETCH_METHOD", "") in ("appserver", "appServer", "app-server")
config.update(server=values.get("APP_SERVER_URL", "") if server else "",
              rss="" if server else values.get("RSS_URL", ""),
              title=values.get("TITLE", "Ambient TV"),
              interval=values.get("IMAGE_TIMER", 120),
              weather=[values.get(k, "") for k in ("OPENWEATHERMAP_KEY", "OPENWEATHERMAP_KEY_ALT")])
if not (config["server"] or config["rss"]):
    raise SystemExit("Supply a feed in config/local.json")
with (root / "config/local.json").open("x", encoding="utf-8") as f:
    json.dump(config, f, indent=2)
