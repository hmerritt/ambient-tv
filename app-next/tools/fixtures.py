"""Local test feed for adb reverse. Generates media with ffmpeg on first use."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import time
import re

root = Path(__file__).resolve().parents[1] / ".work/fixtures"
root.mkdir(parents=True, exist_ok=True)
port = int(os.environ.get("AMBIENT_FIXTURE_PORT", "8765"))
mode = root / ("mode" if port == 8765 else f"mode-{port}")
url = f"http://127.0.0.1:{port}/"
if not mode.exists():
    mode.write_text("video")

def media(name, pattern, *args):
    path = root / name
    if not path.exists():
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", pattern,
                        *args, str(path)], check=True)

media("clip.mp4", "testsrc2=s=960x540:r=24:d=5", "-c:v", "libx264",
      "-pix_fmt", "yuv420p", "-movflags", "+faststart")
media("other.mp4", "testsrc=s=640x360:r=30:d=4", "-c:v", "libx264", "-pix_fmt", "yuv420p")
media("still.jpg", "smptebars=s=1920x1080", "-frames:v", "1")
media("large.jpg", "testsrc2=s=6144x4096", "-frames:v", "1")


def startup_clip():
    # Leave the MP4 index at EOF, well outside the opening 4 MiB.
    media("startup.mp4", "testsrc2=s=960x540:r=25:d=10", "-c:v", "libx264",
          "-preset", "ultrafast", "-b:v", "8M", "-pix_fmt", "yuv420p")
    if (root / "startup.mp4").stat().st_size <= 5 * 1024 * 1024:
        raise RuntimeError("Expected a video larger than the prefetch budget")


feeds = {"fade": ["still.jpg", "clip.mp4"], "skip": ["clip.mp4", "still.jpg"],
         "photos": ["still.jpg?a", "still.jpg?b"],
         "videos": ["startup.mp4?a", "startup.mp4?b"],
         "dual": ["clip.mp4", "other.mp4"], "freeze": ["clip.mp4", "other.mp4"],
         "mixed": ["clip.mp4", "still.jpg", "other.mp4", "clip.mp4?v=3"],
         "clips": ["clip.mp4", "other.mp4"], "photo": ["still.jpg"],
         "large": ["large.jpg"], "video": ["clip.mp4"], "broken": ["bad.mp4", "still.jpg"]}

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0].lstrip("/")
        scenario = getattr(self.server, "scenario", None) or mode.read_text(encoding="utf-8-sig").strip()
        if path.endswith("/assets") and port == 8766:
            scenario, path = path.split("/", 1)
        if scenario == "offline":
            return self.send_error(503)
        if scenario == "slow":
            time.sleep(22)
        if path == "assets":
            items = [{"link": url + name, "description": "a view across the valley",
                      "attribution": "ambient tv"} for name in feeds.get(scenario, ["clip.mp4"])]
            data = json.dumps(items).encode()
            mime = "application/json"
        elif path == "rss":
            data = (f"<rss><channel><item><link>{url}still.jpg</link><description>test image</description>"
                    "<author>local</author></item></channel></rss>").encode()
            mime = "application/rss+xml"
        elif path in ("clip.mp4", "other.mp4", "startup.mp4", "still.jpg", "large.jpg"):
            if path == "startup.mp4" and not (root / path).exists():
                startup_clip()
            data = (root / path).read_bytes()
            mime = "video/mp4" if path.endswith("mp4") else "image/jpeg"
        else:
            return self.send_error(404)
        r = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        start, end = (int(r[1]), min(len(data), int(r[2])+1 if r[2] else len(data))) if r else (0, len(data))
        if start >= end:
            return self.send_error(416)
        if hasattr(self.server, "requests"):
            self.server.requests.append((time.monotonic(), self.path, start, end))
        time.sleep(getattr(self.server, "delay", 0))
        self.send_response(206 if r else 200)
        if r:
            self.send_header("Content-Range", f"bytes {start}-{end-1}/{len(data)}")
        self.send_header("Content-Length", str(end-start))
        self.send_header("Content-Type", mime)
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()
        try:
            self.wfile.write(data[start:end])
        except (ConnectionError, TimeoutError):
            pass

if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
