#!/bin/bash
# Tries the finished app on a Mac against a stand-in for Hearthstone, and saves pictures of the
# screen. Meant for the runners of GitHub: it needs a Mac without Hearthstone and without the
# overlay, because it writes where both keep their files.
# Usage: tests/mac/run.sh <Beneduce Overlay.app> <probe> <folder for pictures>
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
app=$1 probe=$2 shots=$3
game=/Applications/Hearthstone
data="$HOME/Library/Application Support/BeneduceOverlay"
preferences="$HOME/Library/Preferences/Blizzard"
for place in "$game" "$data" "$preferences"; do
    if [ -e "$place" ]; then
        echo "$place exists, so this is not a Mac for tests" >&2
        exit 2
    fi
done
failures=0
check() { # what, command...
    local what=$1
    shift
    if "$@"; then echo "ok: $what"; else echo "FAILED: $what"; failures=$((failures + 1)); fi
}
# Runs a command for at most this many seconds.
limit() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }
mkdir -p "$shots" "$data" "$game"
build=$(mktemp -d)
trap 'kill -9 $(jobs -p) 2>/dev/null; pkill -9 -x Hearthstone' EXIT
# Shows what a test is waiting for, if one does.
(
    number=0
    while sleep 15; do
        number=$((number + 1))
        screencapture -x "$shots/watch-$(printf %02d $number).png"
    done
) &

both=(-arch arm64 -arch x86_64 -mmacosx-version-min=12.0)
inside="$game/Hearthstone.app/Contents"
mkdir -p "$inside/MacOS" "$inside/Frameworks"
clang "${both[@]}" -O2 -dynamiclib "$here/mono.c" -o "$inside/Frameworks/libmonobdwgc-2.0.dylib" \
    -install_name @executable_path/../Frameworks/libmonobdwgc-2.0.dylib || exit 1
clang "${both[@]}" -fobjc-arc -framework Cocoa "$here/game.m" "$inside/Frameworks/libmonobdwgc-2.0.dylib" \
    -o "$inside/MacOS/Hearthstone" || exit 1
clang -fobjc-arc -framework Cocoa -framework Carbon "$here/input.m" -o "$build/input" || exit 1
input() { limit 10 "$build/input" "$@"; }
plutil -create xml1 "$inside/Info.plist"
plutil -insert CFBundleIdentifier -string "unity.Blizzard Entertainment.Hearthstone" "$inside/Info.plist"
plutil -insert CFBundleExecutable -string Hearthstone "$inside/Info.plist"
plutil -insert NSHighResolutionCapable -bool true "$inside/Info.plist"
# Protected like a program from the internet.
printf '<plist version="1.0"><dict><key>com.apple.security.cs.disable-library-validation</key><true/></dict></plist>' > "$build/game.entitlements"
codesign --force -s - "$inside/Frameworks/libmonobdwgc-2.0.dylib"
codesign --force -s - -o runtime --entitlements "$build/game.entitlements" "$game/Hearthstone.app"
codesign --force -s - --entitlements "$here/../../packaging/mac/overlay.entitlements" "$probe"

echo "--- memory"
DevToolsSecurity -status
security authorizationdb read system.privilege.taskport 2>/dev/null | grep -A1 -E "<key>(class|rule|group|allow-root|shared|timeout|authenticate-user)" | grep -v "^--"
for processor in arm64 x86_64; do
    if ! arch "-$processor" /usr/bin/true 2>/dev/null; then
        echo "skipped: this Mac cannot run $processor"
        continue
    fi
    arch "-$processor" "$inside/MacOS/Hearthstone" > "$build/$processor.txt" &
    pid=$!
    sleep 4
    found=$(limit 20 "$probe" 2>&1)
    echo "$found"
    check "reads the lobby of a game for $processor" grep -qF "Ok(Some([15, 24, 18, 20, 14]))" <<< "$found"
    kill $pid
    wait $pid 2>/dev/null
done

echo "--- overlay"
printf 'read_memory = true\nread_rating = false\n' > "$data/settings.toml"
session="$game/Logs/Hearthstone_$(date +%Y_%m_%d_%H_%M_%S)"
mkdir -p "$session"
"$app/Contents/MacOS/beneduce-overlay" 2> "$build/overlay.txt" &
overlay=$!
sleep 3
screencapture -x "$shots/1-message.png"
check "switches the log on" grep -q "FilePrinting=true" "$preferences/Hearthstone/log.config"
"$app/Contents/MacOS/beneduce-overlay" & second=$!
sleep 2
screencapture -x "$shots/2-second-start.png"
kill $second; wait $second 2>/dev/null

"$inside/MacOS/Hearthstone" > "$build/game.txt" &
sleep 2
power="$session/Power.log"
at() { echo "D $(date +%H:%M:%S).0000000 $1" >> "$power"; }
at "GameState.DebugPrintPower() - CREATE_GAME"
at "GameState.DebugPrintPower() -     GameEntity EntityID=1"
at "GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS"
for source in GameState PowerTaskList; do
    at "$source.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1 "
done
sleep 9
screencapture -x "$shots/3-shop.png"
input windows
frame=$(input windows | sed -n 's/^Hearthstone layer 0: \([-0-9.]*\) \([-0-9.]*\) .*/\1 \2/p' | head -1)
read -r x y <<< "$frame"
# The buttons are 50 of 1080 lines below the top of the game, which starts below its title bar.
button=$(input windows | awk -v y="$y" '/^(Beneduce Overlay|beneduce-overlay) layer 25/ {
    split($0, part, ": "); split(part[2], n, " "); split(n[3], s, "x")
    if (n[2] - y >= 55 && n[2] - y <= 72 && n[1] > 800) print n[1] + 14, n[2] + s[2] / 2 }' | head -1)
echo "game at $frame, first button at $button"
check "shows the buttons beside the game" test -n "$button"
input click $button
sleep 4
screencapture -x "$shots/4-tier.png"
check "a click on a panel does not reach the game" sh -c "! grep -q click '$build/game.txt'"
input click $((${x%.*} + 500)) $((${y%.*} + 400))
sleep 0.5
check "a click beside the panels reaches the game" grep -q "game click" "$build/game.txt"
input key 3 control
sleep 1
for key in 2 15 0 5 31 45 45 51; do input key $key; done
sleep 4
screencapture -x "$shots/5-search.png"
check "what is searched for does not reach the game" sh -c "! grep -q key '$build/game.txt'"
input key 36
sleep 0.5
input key 7
sleep 0.5
check "the game gets its keys back" grep -q "game key x" "$build/game.txt"
cat "$build/game.txt"

grep -v "tag=STATE value=COMPLETE" "$here/../../crates/vendor/bg-sim-core/tests/corpus/leeroy-late-board.log" >> "$power"
sleep 4
screencapture -x "$shots/6-fight.png"
pkill -x Hearthstone
sleep 1
"$inside/MacOS/Hearthstone" full > /dev/null &
sleep 5
screencapture -x "$shots/7-full-screen.png"
input windows | grep -iE "hearthstone|beneduce|layer 24"
check "still runs" kill -0 $overlay
ps -o rss=,%cpu= -p $overlay
pkill -x Hearthstone
kill $overlay
cat "$build/overlay.txt"

echo "--- history window"
cp -R "$app" "$build/"
helper="$build/$(basename "$app")/Contents/Helpers/Beneduce Companion.app"
open "$helper"
sleep 6
screencapture -x "$shots/8-history.png"
open "$helper"
sleep 2
check "opens only once" test "$(pgrep -x beneduce-companion | wc -l | tr -d ' ')" = 1
pkill -x beneduce-companion
echo "$failures failures"
exit $((failures > 0))
