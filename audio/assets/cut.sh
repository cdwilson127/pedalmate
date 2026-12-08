#!/usr/bin/env bash
# Cuts the CC0 / public-domain recordings into the engine's clips.
#   cut.sh <downloads> <assets>
# <downloads>/dl/N/ holds original N of MANIFEST.md, as fetched from its URL.
# Needs ffmpeg (with libvorbis) and python on the PATH.
# Each line below: name, original, start (s), length (s), high-pass (Hz),
# mode, channel, rate, and any extra filter.
#   mode peak = calls, normalised to -3 dBFS peak (room for the codec)
#   mode rms  = loops, normalised to -20 dBFS mean (peak at most -3 dBFS)
#   channel m = mixed to mono, l / r = that channel alone, b = both averaged
set -euo pipefail
S="$1"
OUT="$2"
mkdir -p "$OUT"

src() {
  case "$1" in
    1) echo "$S/dl/1/404114_felix-blume_toucans-singing-in-the-amazonian-rainforest-brazil.ogg" ;;
    2) echo "$S/dl/2/Chickens_demanding_food.ogg" ;;
    3) echo "$S/dl/3/Corner_of_a_sheep_field_in_summer.ogg" ;;
    4) echo "$S/dl/4/Cow_in_Vezo.ogg" ;;
    6) echo "$S/dl/6/Gull_1.ogg" ;;
    7) echo "$S/dl/7/Gull_2.ogg" ;;
    8) echo "$S/dl/8/Medium_rooster_crowing.ogg" ;;
    9) echo "$S/dl/9/Restaurant_ambience.ogg" ;;
    10) echo "$S/dl/10/Sheep_bleat.ogg" ;;
    11) echo "$S/dl/11/Sheep_bleating.ogg" ;;
    13) echo "$S/dl/13/Spring_Peeper_Frogs_%28Pseudacris_crucifer%29_singing_on_night_of_April_21_of_2019_in_North_Pittston_PA.ogg" ;;
    14) echo "$S/dl/14/XC707075_-_European_Herring_Gull_-_Larus_argentatus.mp3" ;;
  esac
}

# name src start dur hp mode chan rate [extra]
cut() {
  local name=$1 n=$2 ss=$3 t=$4 hp=$5 mode=$6 chan=$7 rate=$8 extra=${9:-}
  local f
  f=$(src "$n")
  local pan="pan=mono|c0=0.5*c0+0.5*c1"
  case "$chan" in
    m) pan="aformat=channel_layouts=mono" ;;
    l) pan="pan=mono|c0=c0" ;;
    r) pan="pan=mono|c0=c1" ;;
  esac
  local fade_out
  fade_out=$(python -c "import sys; print(max(0.0, float(sys.argv[1]) - 0.03))" "$t")
  local chain="$pan,highpass=f=$hp:poles=2${extra:+,$extra},afade=t=in:d=0.015,afade=t=out:st=$fade_out:d=0.03"
  local stats
  stats=$(ffmpeg -v info -nostats -ss "$ss" -t "$t" -i "$f" -af "$chain,volumedetect" -f null - 2>&1)
  local peak mean gain
  peak=$(echo "$stats" | sed -n 's/.*max_volume: \(-\?[0-9.]*\) dB.*/\1/p')
  mean=$(echo "$stats" | sed -n 's/.*mean_volume: \(-\?[0-9.]*\) dB.*/\1/p')
  if [ "$mode" = peak ]; then
    gain=$(python -c "import sys; print(-3.0 - float(sys.argv[1]))" "$peak")
  else
    gain=$(python -c "import sys; p,m=float(sys.argv[1]),float(sys.argv[2]); print(min(-20.0 - m, -3.0 - p))" "$peak" "$mean")
  fi
  local ar=()
  [ "$rate" != keep ] && ar=(-ar "$rate")
  # Vorbis can overshoot the peak by a few dB: check what decodes (in
  # floats, so above full scale shows) and go quieter until it stays
  # under -1 dBFS, or the 16-bit decode in the app would clip.
  local out=() k
  for k in 1 2 3 4 5; do
    ffmpeg -v error -y -ss "$ss" -t "$t" -i "$f" -af "$chain,volume=${gain}dB" "${ar[@]}" -c:a libvorbis -q:a 3 "$OUT/$name.ogg"
    out=$(ffmpeg -v info -nostats -i "$OUT/$name.ogg" -af "aformat=sample_fmts=flt,astats=measure_overall=Peak_level:measure_perchannel=none" -f null - 2>&1 | sed -n 's/.*Peak level dB: \(-\?[0-9.]*\).*/\1/p' | head -1)
    if python -c "import sys; sys.exit(0 if float(sys.argv[1]) <= -1.0 else 1)" "$out"; then
      break
    fi
    gain=$(python -c "import sys; print(float(sys.argv[1]) - float(sys.argv[2]) - 1.5)" "$gain" "$out")
  done
  printf '%-14s src %-2s %7.2f +%5.2fs hp %4s  peak %6s mean %6s gain %6.2f dB  out %6s\n' "$name" "$n" "$ss" "$t" "$hp" "$peak" "$mean" "$gain" "$out"
}

# Cows: one zebu moo, as recorded and a third lower for a bigger beast.
cut cow-1 4 0.17 1.05 90 peak m keep
cut cow-2 4 0.17 1.05 70 peak m keep "asetrate=44100*0.78,aresample=44100"
# Sheep: five bleats from a quiet field, two from a closer flock, one more.
cut sheep-1 3 0.00 1.05 150 peak m keep
cut sheep-2 3 4.85 1.15 150 peak m keep
cut sheep-3 3 10.15 1.35 150 peak m keep
cut sheep-4 3 19.10 1.25 150 peak m keep
cut sheep-5 3 24.25 1.45 150 peak m keep
cut sheep-6 11 0.45 1.25 160 peak m keep
cut sheep-7 11 5.50 1.70 160 peak m keep
cut sheep-8 10 0.00 0.48 150 peak m keep
# Gulls.
cut gull-1 6 0.00 3.30 300 peak m keep
cut gull-2 6 6.55 2.55 300 peak m keep
cut gull-3 6 10.80 2.75 300 peak m keep
cut gull-4 7 0.00 5.70 300 peak m keep
cut gull-5 14 0.20 4.30 400 peak m keep
cut gull-6 14 5.30 5.10 400 peak m keep
# The farmyard.
cut rooster-1 8 2.80 2.80 250 peak m keep
cut hens-1 2 0.00 5.60 250 peak m keep
cut hens-2 2 5.50 5.60 250 peak m keep
# Loops: cafe murmur, a frog chorus, toucans calling.
cut cafe-1 9 8.00 40.0 110 rms m 32000
cut frogs-1 13 3.00 30.0 1400 rms m 32000
cut tropical-1 1 25.0 8.0 250 peak b 32000
cut tropical-2 1 55.0 8.0 250 peak b 32000
cut tropical-3 1 150.0 8.0 250 peak b 32000
cut tropical-4 1 345.0 8.0 250 peak b 32000
# The rainforest bed: each ear its own channel of the same recording.
cut rainforest-l 1 200.0 60.0 150 rms l 32000
cut rainforest-r 1 200.0 60.0 150 rms r 32000
ls -l "$OUT"
du -ch "$OUT"/*.ogg | tail -1
