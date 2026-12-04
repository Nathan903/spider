#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# Probes the gateway's Ollama backend every 60 s for up to 265 s; prints "up" as soon as it answers.
end=$((SECONDS+265))
while :; do
    out=$(curl -sS -m 40 "$ANTHROPIC_BASE_URL/v1/messages" -H "Authorization: Bearer $ANTHROPIC_AUTH_TOKEN" -H "anthropic-version: 2023-06-01" -H "content-type: application/json" -d '{"model":"minimax-m3:cloud","max_tokens":8,"messages":[{"role":"user","content":"say ok"}]}')
    if grep -q '"type":"message"' <<<"$out"; then echo "$(date -u +%T) up"; exit 0; fi
    [ $SECONDS -ge $((end-60)) ] && { echo "$(date -u +%T) down: $(head -c 90 <<<"$out")"; exit 0; }
    sleep 60
done
