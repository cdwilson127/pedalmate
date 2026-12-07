#!/bin/sh
# rig.sh <job.json>: copy the scripts and a job to SimRig, render it there
# (one Blender process), and bring the picture and its stats back.
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${RIDER_OUT:-/c/dev/_scratch/veloforge/_plan/build/rider/renders}
job=$1
name=$(basename "$job" .json)
B='\'
W="C:${B}pedalmate-art${B}rider"
mkdir -p "$out"
scp -q "$here/blender/rider.py" "$here/simrig/run.bat" simrig-render:C:/pedalmate-art/rider/tools/ 2>/dev/null
scp -q "$job" "simrig-render:C:/pedalmate-art/rider/jobs/$name.json" 2>/dev/null
ssh simrig-render "${W}${B}tools${B}run.bat ${name} rider.py --job ${W}${B}jobs${B}${name}.json" 2>/dev/null || true
code=$(ssh simrig-render "type ${W}${B}logs${B}${name}.done" 2>/dev/null | tr -d ' \r\n')
if [ "$code" != "0" ]; then
  echo "FAILED $name ($code)"
  ssh simrig-render "powershell -NoProfile -Command \"Get-Content ${W}${B}logs${B}${name}.log -Tail 25\"" 2>/dev/null
  exit 1
fi
scp -q "simrig-render:C:/pedalmate-art/rider/out/$name.png" "simrig-render:C:/pedalmate-art/rider/out/$name.json" "$out/" 2>/dev/null
echo "ok $name $(tr -d '\n ' < "$out/$name.json" | cut -c1-600)"
