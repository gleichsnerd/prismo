#!/bin/bash
# Walks through the real app on a Linux machine with no screen and no sound card: clicks where it's
# told to and takes pictures. A sound card that throws everything away stands in for a real one (it
# takes sound as fast as it comes, so time runs quicker than it should).
#
#   cargo build && tools/walk.sh OUT-FOLDER 400,330 shot 354,23 '60,100>60,300' shot
#
# Needs Xvfb, xdotool, ImageMagick and a software Vulkan (lavapipe).
set -u
cd "$(dirname "$0")/.."
out=$1; shift; mkdir -p "$out"
home=$(mktemp -d); mkdir -p "$home/prismo"
printf 'pcm.!default { type null }\nctl.!default { type null }\n' > "$home/asound.conf"
# (LOOK=paper for light)
[ -n "${LOOK:-}" ] && echo "$LOOK" > "$home/prismo/look"
export DISPLAY=:78 PRISMO_SMOOTH=1 ICED_BACKEND=wgpu WGPU_BACKEND=vulkan XDG_DATA_HOME=$home
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/usr/share/vulkan/icd.d/lvp_icd.json}
export ALSA_CONFIG_PATH=/usr/share/alsa/alsa.conf:$home/asound.conf
Xvfb :78 -screen 0 1480x940x24 +extension GLX >/dev/null 2>&1 & screen=$!
sleep 1
# (a desktop for what needs one, full screen say: DESKTOP=openbox)
[ -n "${DESKTOP:-}" ] && { $DESKTOP >/dev/null 2>&1 & desk=$!; sleep 1; }
target/debug/prismo ${SONG:-} >"$out/log.txt" 2>&1 & app=$!
sleep 8
# (the window's size, if it's to be another: SIZE="1100 700")
[ -n "${SIZE:-}" ] && xdotool search --name . windowsize $SIZE 2>/dev/null && sleep 2
n=0
for c in "$@"; do
  case $c in
    *'>'*) # from one place to another, held
      xdotool mousemove "${c%%,*}" "$(echo "${c%%>*}" | cut -d, -f2)"; sleep 0.25; xdotool mousedown 1; sleep 0.15
      a=${c%%>*}; b=${c##*>}
      for i in 1 2 3 4 5 6 7 8; do
        xdotool mousemove $((${a%,*} + (${b%,*} - ${a%,*}) * i / 8)) $((${a#*,} + (${b#*,} - ${a#*,}) * i / 8)); sleep 0.06
      done
      xdotool mouseup 1; sleep "${WAIT:-0.6}" ;;
    again) # (ended, as in a crash if it's still going, and opened again)
      kill -9 $app 2>/dev/null; wait $app 2>/dev/null; target/debug/prismo >>"$out/log.txt" 2>&1 & app=$!; sleep 8 ;;
    shot) n=$((n + 1)); sleep 1.5; import -window root "$out/$n.png" ;;
    2:*) c="${c#2:}"; xdotool mousemove "${c%,*}" "${c#*,}"; sleep 0.25; xdotool click --repeat 2 --delay 90 1; sleep "${WAIT:-0.6}" ;;
    at:*) c="${c#at:}"; xdotool mousemove "${c%,*}" "${c#*,}"; sleep 0.3 ;;
    zoom:*) c="${c#zoom:}"; xdotool mousemove "${c%,*}" "${c#*,}"; sleep 0.25; xdotool keydown ctrl; for i in 1 2 3 4 5; do xdotool click 4; sleep 0.05; done; xdotool keyup ctrl; sleep "${WAIT:-0.6}" ;;
    r:*) c="${c#r:}"; xdotool mousemove "${c%,*}" "${c#*,}"; sleep 0.25; xdotool click 3; sleep "${WAIT:-0.6}" ;;
    key:*) xdotool windowfocus "$(xdotool search --name "[Pp]rismo" | tail -1)"; xdotool key "${c#key:}"; sleep "${WAIT:-0.6}" ;;
    say:*) # (nothing gives a window the keys where there is no desktop)
      xdotool windowfocus "$(xdotool search --name "[Pp]rismo" | tail -1)"; sleep 0.2; xdotool type --delay 60 "${c#say:}"; sleep "${WAIT:-0.6}" ;;
    *) xdotool mousemove "${c%,*}" "${c#*,}"; sleep 0.25; xdotool click 1; sleep "${WAIT:-0.6}" ;;
  esac
done
kill $app ${desk:-} $screen; wait 2>/dev/null
rm -rf "$home"
