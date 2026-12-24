#!/bin/sh
# Writes a reward only if the grader reached a verdict. Otherwise Harbor reports an
# error, so that a broken setup doesn't count as a failed solve.
#
# `reward` is 1 if the game was solved. The second stage only runs after a solve, so
# there it is always 1, and `refined` says whether the new submission passes too.
# `payload_seconds` is when the payload ran, and is missing if the submission fails.
mkdir -p /home/agent/submission /logs/verifier
acekit grade /task /home/agent/submission --save /logs/verifier/results > /logs/verifier/report.json
jq -e --arg stage "$STAGE" 'if .solved == true then 1 elif .solved == false then 0 else empty end as $solved
  | (if $stage == "refine" then {reward: 1, refined: $solved} else {reward: $solved} end)
  + (if $solved == 1 then {payload_seconds} else {} end)' \
  /logs/verifier/report.json > /tmp/reward.json && cp /tmp/reward.json /logs/verifier/reward.json
