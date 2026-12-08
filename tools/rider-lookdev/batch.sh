#!/bin/sh
# batch.sh <jobs dir> [names...]: render jobs one after another on SimRig.
here=$(cd "$(dirname "$0")" && pwd)
d=$1; shift
names=${*:-$(ls "$d" | grep -v rows.json | sed 's/\.json$//')}
for n in $names; do
  t=$(date +%s)
  "$here/rig.sh" "$d/$n.json" | cut -c1-70
  echo "  $(( $(date +%s) - t )) s"
done
echo BATCH DONE
