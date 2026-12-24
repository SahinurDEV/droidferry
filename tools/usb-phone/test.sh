#!/bin/bash
# Uses /Applications/DroidFerry.app with a simulated USB phone and the real mouse.
# For a throwaway Mac only (GitHub Actions): it needs root, and System Integrity
# Protection must be off. Screenshots and logs go to the folder in $1.
set -u
out=$(mkdir -p "$1" && cd "$1" && pwd); cd "$(dirname "$0")"; w=/tmp/usb-phone; fails=0
mkdir -p $w/phone/{DCIM/Camera,Documents,Download} $w/received $w/send/Trip
cp ../../src-tauri/demo/*.jpg $w/phone/DCIM/Camera/
cp ../../src-tauri/demo/river-morning.jpg $w/send/photo.jpg
head -c 40000000 /dev/urandom > $w/send/Trip/video.bin; head -c 1024 /dev/urandom > $w/send/Trip/exactly-1024.bin; echo hi > $w/send/Trip/note.txt
for t in usb_phone mouse ptpcamerad; do
  clang -fobjc-arc -framework Foundation -framework ApplicationServices -framework IOUSBHost -framework IOKit $t.m -o $w/$t || exit 1
done
shot() { screencapture -x "$out/$1.png"; }
check() { if "${@:2}"; then echo "PASS $1"; else echo "FAIL $1"; fails=$((fails + 1)); shot "FAIL-$fails"; fi; }
wait_for() { for _ in $(seq 60); do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done; return 1; }
owner() { ioreg -c IOUSBHostInterface -r -l -w0 | grep -A40 'MTP@0' | grep -q "UsbExclusiveOwner.*$1"; }
# Points in the window, which is always put at 380,40 with size 640x600.
stop_button=${STOP_BUTTON:-"581 544"}; dcim="466 277"; download="728 277"; empty="700 500"; copy_button="930 602"; storage="529 153"; help="700 544"; copy_report="850 545"

echo unplugged > $w/state
sudo $w/usb_phone $w/state $w/phone $w/received > "$out/phone.log" 2>&1 &
sleep 1; open /Applications/DroidFerry.app; sleep 4
osascript -e 'tell application "System Events" to tell process "droidferry" to set position of window 1 to {380, 40}' -e 'tell application "System Events" to tell process "droidferry" to set size of window 1 to {640, 600}'
sleep 1; shot 1-no-phone
echo charging > $w/state; sleep 4; shot 2-charging-only
$w/mouse click $help; sleep 1; $w/mouse click $copy_report; sleep 1; shot 2b-help
check "the USB report names the phone" grep -q "Simulated Pixel" <(pbpaste)
osascript -e 'tell application "System Events" to key code 53' # Escape
echo locked > $w/state; sleep 5; shot 2c-locked
echo files > $w/state
check "DroidFerry connects by itself after unlocking" wait_for grep -q "op=1007" "$out/phone.log"
echo unplugged > $w/state; sleep 5

# The camera service has the phone; the button takes it back.
(while [ ! -e $w/stop ]; do $w/ptpcamerad; sleep 0.7; done) > "$out/camera.log" 2>&1 &
echo files > $w/state; wait_for owner ptpcamerad; sleep 3; shot 3-camera-service-has-it
check "the camera service took the phone" owner ptpcamerad
$w/mouse click $stop_button
check "DroidFerry took the phone back" wait_for owner droidferry
sleep 2; shot 4-connected

# Real drags from Finder. Trip is out of the way: Finder opens folders that files are dragged over.
osascript <<S
tell application "Finder"
  activate
  open POSIX file "$w/send"
  delay 1
  set w to front window
  set current view of w to icon view
  set toolbar visible of w to false
  set bounds of w to {10, 60, 370, 400}
  set position of item "photo.jpg" of w to {90, 90}
  set position of item "Trip" of w to {90, 230}
end tell
S
sleep 1; shot 5-finder
$w/mouse drag 100 180 $download "screencapture -x -C '$out/6-holding-over-download.png'"
check "photo dragged from Finder arrived in Download" wait_for cmp $w/send/photo.jpg $w/received/Download/photo.jpg
sleep 1; shot 7-photo-copied
$w/mouse drag 100 320 $empty "screencapture -x -C '$out/8-holding-over-empty-space.png'"
# Holding the photo over Download opened that folder, so this lands in it.
check "folder dragged onto empty space arrived whole" wait_for diff -r $w/send/Trip $w/received/Download/Trip
sleep 1; shot 9-folder-copied

# And back. The first click only brings the window to the front.
$w/mouse click $storage; sleep 1; $w/mouse click $storage; sleep 1
$w/mouse click $dcim; sleep 1; shot 10-selected
$w/mouse click $copy_button
check "phone folder copied to the Mac" wait_for diff -r $w/phone/DCIM ~/Downloads/DCIM
sleep 1; shot 11-copied-back
echo unplugged > $w/state; sleep 5; shot 12-unplugged
echo files > $w/state
check "the next time it takes the phone back by itself" wait_for owner droidferry
sleep 2; shot 13-connected-again
touch $w/stop; pkill -x ptpcamerad
echo "$fails failed"; exit $fails
