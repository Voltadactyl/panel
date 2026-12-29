# Replaces the list of servers, and leaves the rest of the settings alone.
file=/server/velocity.toml
[ -f "$file" ] || cat > "$file" <<'END'
config-version = "2.7"
bind = "0.0.0.0:25565"
motd = "A Minecraft network"
show-max-players = 500
online-mode = true
player-info-forwarding-mode = "legacy"
forwarding-secret-file = "forwarding.secret"

[servers]

[forced-hosts]
END
awk -v list="$SERVERS" '
  /^\[/ {
    skip = /^\[servers\]/
    if (skip) {
      print
      count = split(list, names, /[ ,]+/)
      for (i = 1; i <= count; i++) printf "\"%s\" = \"%s:25565\"\n", names[i], names[i]
      printf "try = [\"%s\"]\n\n", names[1]
    }
  }
  !skip
' "$file" > "$file.new" && mv "$file.new" "$file"

# Commands for the console go in here.
[ -p /tmp/console ] || mkfifo /tmp/console
exec 3<> /tmp/console
exec /usr/bin/run-bungeecord.sh <&3
