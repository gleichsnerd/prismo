#!/bin/bash
# Clicks about at random in the real app, sound and all, and says whether it's still there at the end.
#
#   cargo build && tools/wander.sh SECONDS [SEED]
#
# Needs what tools/walk.sh does.
set -u
cd "$(dirname "$0")/.."
secs=${1:-60}; RANDOM=${2:-1}; at=:$((80 + ${2:-1} % 100))
home=$(mktemp -d); mkdir -p "$home/prismo"
printf 'pcm.!default { type null }\nctl.!default { type null }\n' > "$home/asound.conf"
export DISPLAY=$at ICED_BACKEND=wgpu WGPU_BACKEND=vulkan XDG_DATA_HOME=$home HOME=$home
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/usr/share/vulkan/icd.d/lvp_icd.json}
export ALSA_CONFIG_PATH=/usr/share/alsa/alsa.conf:$home/asound.conf
Xvfb $at -screen 0 1480x940x24 +extension GLX >/dev/null 2>&1 & screen=$!
sleep 1
target/debug/prismo --write-demo "$home/song.prismo"
RUST_BACKTRACE=1 target/debug/prismo "$home/song.prismo" >"$home/log.txt" 2>&1 & app=$!
sleep 8
xdotool mousemove 354 23 click 1
trail=(); end=$((SECONDS + secs)); n=0
while [ $SECONDS -lt $end ] && kill -0 $app 2>/dev/null; do
  x=$((RANDOM % 1480)); y=$((RANDOM % 940)); n=$((n + 1))
  case $((RANDOM % 8)) in
    0) what="drag $x,$y"; xdotool mousemove $x $y mousedown 1 mousemove_relative -- $((RANDOM % 300 - 150)) $((RANDOM % 100 - 50)) mouseup 1 ;;
    1) what="right $x,$y"; xdotool mousemove $x $y click 3 ;;
    2) what="double $x,$y"; xdotool mousemove $x $y click --repeat 2 --delay 60 1 ;;
    3) what="play"; xdotool mousemove 354 23 click 1 ;;
    *) what="click $x,$y"; xdotool mousemove $x $y click 1 ;;
  esac
  trail+=("$what"); sleep 0.08
done
sleep 2
if kill -0 $app 2>/dev/null; then echo "still there after $n"; [ -n "${SHOT:-}" ] && import -window root "$SHOT"; status=0
else echo "gone after $n:"; printf '  %s\n' "${trail[@]: -8}"; status=1; fi
grep -v "ALSA" "$home/log.txt" | tail -40
kill $app $screen 2>/dev/null; wait 2>/dev/null
rm -rf "$home"; exit $status
