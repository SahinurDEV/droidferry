#!/bin/bash
# Uses /Applications/DroidFerry.app with a simulated USB phone and the real mouse.
# For a throwaway Mac only (GitHub Actions): it needs root, and System Integrity
# Protection must be off. Screenshots and logs go to the folder in $1.
set -u
out=$(mkdir -p "$1" && cd "$1" && pwd); cd "$(dirname "$0")"; w=/tmp/usb-phone; fails=0
mkdir -p $w/phone/{DCIM/Camera,Documents,Download} $w/received $w/send/{Trip,Big}; opened=$(getconf DARWIN_USER_TEMP_DIR)DroidFerry-opened
cp ../../src-tauri/demo/*.jpg $w/phone/DCIM/Camera/
cp ../../src-tauri/demo/river-morning.jpg $w/send/photo.jpg
head -c 40000000 /dev/urandom > $w/send/Trip/video.bin; head -c 1024 /dev/urandom > $w/send/Trip/exactly-1024.bin; echo hi > $w/send/Trip/note.txt
head -c 200000000 /dev/urandom > $w/send/Big/huge.bin; echo small > $w/send/Big/a-small.txt
for t in usb_phone mouse ptpcamerad; do
  clang -fobjc-arc -framework Foundation -framework ApplicationServices -framework IOUSBHost -framework IOKit $t.m -o $w/$t || exit 1
done
shot() { screencapture -x "$out/$1.png"; }
check() { if "${@:2}"; then echo "PASS $1"; else echo "FAIL $1"; fails=$((fails + 1)); shot "FAIL-$fails"; fi; }
wait_for() { for _ in $(seq ${tries:-60}); do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done; return 1; }
long_wait() { tries=360 wait_for "$@"; }
ops() { grep -cE "op=($1)" "$out/phone.log"; } # how often the Mac asked the phone for this
owner() { ioreg -c IOUSBHostInterface -r -l -w0 | grep -A40 'MTP@0' | grep -q "UsbExclusiveOwner.*$1"; }
key() { osascript -e "tell application \"System Events\" to $*"; }
# Points in the window, which is always put at 380,40 with size 640x600. The sidebar is 168 wide
# and the toolbar 52 high; icons are in four columns of 107.5 with 6 between them.
dcim="614 146"; download="841 146"; fourth="954 146"; empty="800 420"; storage="464 165"; help="700 613"; new_folder="860 437"; delete="761 393"; import="464 618"; first_row="700 160"; title="700 66"

echo unplugged > $w/state
sudo $w/usb_phone $w/state $w/phone $w/received > "$out/phone.log" 2>&1 &
sleep 1; open /Applications/DroidFerry.app; sleep 4
osascript -e 'tell application "System Events" to tell process "droidferry" to set position of window 1 to {380, 40}' -e 'tell application "System Events" to tell process "droidferry" to set size of window 1 to {640, 600}'
sleep 1; shot 1-no-phone
echo charging > $w/state; sleep 4; shot 2-charging-only
$w/mouse click $help; sleep 1; key "key code 49"; sleep 1; shot 2b-help # the Copy button has the keyboard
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
key "key code 49" # the button has the keyboard
check "DroidFerry took the phone back" wait_for owner droidferry
sleep 2; shot 4-connected

# The menu under the pointer: a new folder, a new name for it, and away with it.
$w/mouse right $empty; sleep 1; shot 4a-menu
$w/mouse click $new_folder; sleep 1; shot 4b-new-folder
key 'keystroke "Holiday"'; key "key code 36"
check "a new folder was made from the menu" wait_for test -d $w/received/Holiday
sleep 1; $w/mouse click $fourth; sleep 0.5; key "key code 36"; sleep 0.5; key 'keystroke "Trips"'; shot 4c-renaming; key "key code 36"
check "Return gave the folder a new name" wait_for grep -q "phone renamed Holiday to Trips" "$out/phone.log"
sleep 1; before=$(ops 100b); key "key code 51 using command down"; sleep 1; shot 4d-delete-asks
$w/mouse click $delete
check "the folder was deleted after asking" wait_for test "$(ops 100b)" -gt "$before"
sleep 1; shot 4e-deleted

# One click brings the photos that this Mac does not have yet, and a second one brings nothing more.
imported() { for f in $w/phone/DCIM/Camera/*; do cmp "$f" ~/Pictures/DroidFerry/*/DCIM/Camera/"$(basename "$f")" || return 1; done; }
$w/mouse click $import
check "Import New Photos copied the camera folder to Pictures" wait_for imported
sleep 1; shot 4f-imported; sleep 9 # the list of copies leaves by itself, and the button is back in its place
before=$(ops "1009|101b|95c1")
$w/mouse click $import; sleep 4; shot 4g-nothing-new
check "a second import copies nothing again" test "$before" = "$(ops "1009|101b|95c1")"
sleep 8

# Real drags from Finder. A drag first goes to the right, and Finder opens folders that
# files are dragged over, so no folder has anything to its left.
osascript <<S
tell application "Finder"
  activate
  open POSIX file "$w/send"
  delay 1
  set w to front window
  set current view of w to icon view
  set toolbar visible of w to false
  set bounds of w to {10, 60, 370, 400}
  set position of item "photo.jpg" of w to {250, 90}
  set position of item "Trip" of w to {90, 230}
  set position of item "Big" of w to {90, 90}
end tell
S
sleep 1; shot 5-finder
$w/mouse drag 260 180 $download "screencapture -x -C '$out/6-holding-over-download.png'"
check "photo dragged from Finder arrived in Download" wait_for cmp $w/send/photo.jpg $w/received/Download/photo.jpg
sleep 1; shot 7-photo-copied
$w/mouse drag 100 320 $empty "screencapture -x -C '$out/8-holding-over-empty-space.png'"
# Holding the photo over Download opened that folder, so this lands in it.
check "folder dragged onto empty space arrived whole" wait_for diff -r $w/send/Trip $w/received/Download/Trip
sleep 1; shot 9-folder-copied

# Sending the same folder again sends nothing: it is all there.
before=$(ops 100c)
$w/mouse drag 100 320 $empty; sleep 4; shot 9a-same-folder-again
check "a folder that is already on the phone is not sent again" test "$before" = "$(ops 100c)"

# Pull the cable in the middle of a big copy. It goes on by itself afterwards.
$w/mouse drag 100 180 $empty
for _ in $(seq 150); do [ "$(ops 100c)" -ge $((before + 3)) ] && break; sleep 0.1; done # the folder, the small file, the big file
screencapture -x "$out/9b-copying.png" & echo unplugged > $w/state; sleep 5; shot 9b-cable-pulled
check "the small file arrived before the cable was pulled" cmp $w/send/Big/a-small.txt $w/received/Download/Big/a-small.txt
check "the big file had not arrived when the cable was pulled" test ! -e $w/received/Download/Big/huge.bin
before=$(ops 100c)
echo files > $w/state
for _ in $(seq 300); do [ "$(ops 100c)" -gt "$before" ] && break; sleep 0.1; done
sleep 0.5; shot 9c-going-on
check "the copy went on by itself after plugging in again" long_wait diff -r $w/send/Big $w/received/Download/Big
sleep 1; shot 9d-all-there
check "what had arrived was not sent twice" test "$(grep -c "phone received Download/Big/a-small.txt" "$out/phone.log")" = 1

# Another picture under a name that the phone folder has: DroidFerry asks, and Replace replaces.
cp ../../src-tauri/demo/green-hills.jpg $w/send/photo.jpg; sleep 1
# The phone was plugged in again, so the window shows the top folders.
$w/mouse drag 260 180 $download; sleep 2; shot 9e-same-name-asks
check "the file on the phone is still the old one while DroidFerry asks" cmp ../../src-tauri/demo/river-morning.jpg $w/received/Download/photo.jpg
$w/mouse click $title; sleep 0.5; key 'keystroke "r" using command down'
check "Replace put the new file in place of the old one" wait_for cmp $w/send/photo.jpg $w/received/Download/photo.jpg
sleep 1; shot 9f-replaced
check "and left no second file" test ! -e "$w/received/Download/photo (1).jpg"

# And back: from the phone to a Finder window, and to the desktop.
mkdir -p $w/inbox
osascript <<S
tell application "Finder"
  activate
  close every window
  open POSIX file "$w/inbox"
  delay 1
  set w to front window
  set current view of w to icon view
  set toolbar visible of w to false
  set bounds of w to {10, 60, 370, 400}
end tell
S
sleep 1; $w/mouse click $empty; $w/mouse click $storage; sleep 1
osascript -e 'tell application "Finder" to activate'; sleep 1 # the drag must also work from a window behind
$w/mouse drag $download 200 250 "screencapture -x -C '$out/10-phone-folder-over-finder.png'"
check "phone folder dragged into a Finder window arrived whole" long_wait diff -r $w/received/Download $w/inbox/Download
sleep 1; shot 11-phone-folder-arrived
before=$(ops "1009|101b|95c1")
$w/mouse click $empty; sleep 0.5; $w/mouse drag $download 300 330; sleep 5; shot 11a-same-folder-to-finder-again
check "a phone folder that is already on the Mac is not copied again" test "$(ls $w/inbox) $before" = "Download $(ops "1009|101b|95c1")"
$w/mouse click $empty; sleep 0.5; $w/mouse double $dcim; sleep 1; $w/mouse double $dcim; sleep 2; shot 11b-camera
key 'keystroke "a" using command down'; sleep 0.5
$w/mouse drag $dcim 200 560 "screencapture -x -C '$out/11c-four-photos-over-desktop.png'"
four_photos() { for f in $w/phone/DCIM/Camera/*; do cmp "$f" ~/Desktop/"$(basename "$f")" || return 1; done; }
check "four photos dragged onto the desktop arrived" wait_for four_photos
sleep 1; shot 11d-photos-on-desktop
echo mine > ~/Desktop/green-hills.jpg
$w/mouse click $empty; sleep 0.5; $w/mouse drag $dcim 260 600; sleep 4; shot 11e-same-name-again; ls -la ~/Desktop | tee "$out/desktop.txt"
check "a file with the same name was not overwritten" grep -qx mine ~/Desktop/green-hills.jpg
before=$(grep -c "op=100c" "$out/phone.log")
$w/mouse click $empty; sleep 0.5; $w/mouse drag $dcim $empty; sleep 2; shot 11f-dropped-on-itself
check "a phone file dropped in its own window changes nothing" test "$before" = "$(grep -c "op=100c" "$out/phone.log")"

# A file is opened straight from the phone: in its app, and in Quick Look.
$w/mouse click $empty; sleep 0.5; $w/mouse double $dcim
fetched() { f=$(ls "$opened"/*/*.jpg) && cmp "$f" "$w/phone/DCIM/Camera/$(basename "$f")"; }
check "a double click fetched the photo from the phone" wait_for fetched
check "and opened it in Preview" wait_for pgrep -x Preview
sleep 2; shot 11g-opened-in-preview; pkill -x Preview; sleep 1
windows() { key 'tell process "droidferry" to count windows'; }
$w/mouse click $empty; $w/mouse click $dcim; sleep 0.5; before=$(windows); key "key code 49"
looking() { test "$(windows)" -gt "$before"; }
check "Space shows it in Quick Look" wait_for looking
sleep 2; shot 11h-quick-look; key 'tell process "droidferry" to get {name, subrole} of every window' > "$out/windows.txt" 2>&1
key "key code 53"; sleep 1
check "Escape closes Quick Look" test "$(windows)" = "$before"
echo unplugged > $w/state; sleep 5; shot 12-unplugged
echo files > $w/state
check "the next time it takes the phone back by itself" wait_for owner droidferry
sleep 2; shot 13-connected-again
# A search of the whole phone finds a photo that is two folders down.
$w/mouse click $empty; sleep 0.5; before=$(ops 1007)
key 'keystroke "f" using command down'; sleep 0.5; key 'keystroke "sunset"'; key "key code 36"
searched() { test "$(ops 1007)" -ge $((before + 4)); }
check "Return in the search box searched the folders of the whole phone" wait_for searched
sleep 2; shot 13a-search
$w/mouse double $first_row
check "a double click on what was found opened it in Preview" wait_for pgrep -x Preview
sleep 1; pkill -x Preview; $w/mouse click $empty; sleep 0.5
key 'keystroke "f" using command down'; sleep 0.3; key 'keystroke "a" using command down'; key "key code 51"; sleep 1; $w/mouse click $empty; sleep 7
osascript -e 'tell application "Finder" to close every window'; $w/mouse click $empty; sleep 0.5
$w/mouse double $dcim; sleep 1; $w/mouse double $dcim; sleep 2; $w/mouse click $dcim; sleep 0.5; shot 14-camera
touch $w/stop; pkill -x ptpcamerad
echo "$fails failed"; exit $fails
