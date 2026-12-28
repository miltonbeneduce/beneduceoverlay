"""Temporary: puts a text file, or a small picture, into a check of the commit: post.py <name> <file>"""
import base64, json, os, subprocess, sys, urllib.request
name, file = sys.argv[1:]
if file.endswith(".png"):
    small = "/tmp/small.jpg"
    subprocess.run(["sips", "-s", "format", "jpeg", "-s", "formatOptions", "45", "-Z", "1300", file, "--out", small], capture_output=True)
    text = base64.b64encode(open(small, "rb").read()).decode()
else:
    text = open(file, errors="replace").read()[-60000:] or "empty"
body = {"name": name, "head_sha": os.environ["GITHUB_SHA"], "status": "completed", "conclusion": "neutral",
        "output": {"title": name, "summary": "result", "text": text[:65000]}}
request = urllib.request.Request(f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}/check-runs",
    json.dumps(body).encode(), {"Authorization": "Bearer " + os.environ["GH_TOKEN"], "Accept": "application/vnd.github+json"})
print(name, urllib.request.urlopen(request, timeout=20).status, len(text))
