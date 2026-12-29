# Opens the new app once the old one has ended, and brings the old one back when the new one does not open. The app writes
# this file when it updates itself, with what it has to know at the top, and ends right after that.
rest() { sleep 0.2; }

# As it was: in sight, or without its window and behind whatever is in front.
start() {
  tries=0
  # The system can still take an app for open that has just ended.
  until if [ "$in_sight" = yes ]; then "$open" "$app"; else "$open" -g "$app" --args "$out_of_sight"; fi; do
    tries=$((tries + 1))
    [ "$tries" -lt 5 ] || return 0
    sleep 1
  done
}

running() { "$pgrep" -f "$programs"; }

# The one that is in place goes aside, and away only when the other one is there.
put_back() {
  [ -d "$before" ] || return 0
  rm -rf "$home/bad"
  if [ -e "$app" ]; then mv "$app" "$home/bad" || return 0; fi
  if mv "$before" "$app"; then rm -rf "$home/bad"; return 0; fi
  if [ -d "$home/bad" ]; then rm -rf "$app"; mv "$home/bad" "$app"; fi
}

look=0
while kill -0 "$old"; do
  look=$((look + 1))
  # Everything it had to write is on the disk by now.
  [ "$look" -lt "$looks" ] || kill -9 "$old"
  rest
done

if [ ! -e "$home/done" ]; then
  put_back
  start
  exit
fi

start
look=0
until [ "$(cat "$home/opened" 2> /dev/null)" = "$version" ]; do
  look=$((look + 1))
  if [ "$look" -ge "$looks" ]; then
    echo "$version does not open"
    # First, so that the old one knows it when it opens.
    echo "$version" > "$fell_back"
    for process in $(running); do kill "$process"; done
    for _ in 1 2 3 4 5 6 7 8 9 10; do running || break; rest; done
    for process in $(running); do kill -9 "$process"; done
    put_back
    start
    rm -rf "$home/new" "$home"/*.zip
    exit
  fi
  # A sixth of the time without any sign of it: the system did not even try.
  if [ "$look" -eq $((looks / 6)) ] && ! running; then start; fi
  rest
done
rm -rf "$home/before" "$home/new" "$home"/*.zip "$home/done" "$home/opened" "$home/helper.sh"
