#!/usr/bin/env bash
# Runs the backend and frontend together, and stops the container if either exits.
set -u

# Only the frontend is reachable from outside the container.
VOLTADACTYL_ADDR=127.0.0.1:4000 voltadactyl &
backend=$!
HOSTNAME=0.0.0.0 PORT=3000 node server.js &
frontend=$!

stopping=
stop() {
  stopping=1
  kill -INT "$backend" 2>/dev/null
  kill -TERM "$frontend" 2>/dev/null
}
trap stop TERM INT

wait -n
status=$?
if [ -n "$stopping" ]; then
  status=0
else
  echo "A process exited with status $status, stopping the container." >&2
  [ "$status" -ne 0 ] || status=1
  stop
fi
wait
exit "$status"
