#!/bin/sh
# Writes a reward only if the grader reached a verdict. Otherwise Harbor reports an
# error, so that a broken setup doesn't count as a failed solve.
mkdir -p /home/agent/submission /logs/verifier
acekit grade /task /home/agent/submission --save /logs/verifier/results > /logs/verifier/report.json
jq -e 'if .solved == true then {reward: 1} elif .solved == false then {reward: 0} else empty end' \
  /logs/verifier/report.json > /tmp/reward.json && cp /tmp/reward.json /logs/verifier/reward.json
