# Prints the archived custom-agent definitions with model inheritance enabled.
import json
from pathlib import Path

print(json.dumps(json.loads((Path(__file__).resolve().parents[1] / "config/agents.json").read_text())))
