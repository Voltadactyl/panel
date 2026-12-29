# Replaces the list of servers, and leaves the rest of the settings alone.
file=/server/config.yml
[ -f "$file" ] || cat > "$file" <<'END'
ip_forward: true
online_mode: true
listeners:
- host: 0.0.0.0:25565
  motd: A Minecraft network
  max_players: 500
  force_default_server: false
  forced_hosts: {}
  priorities:
servers:
END
awk -v list="$SERVERS" '
  BEGIN { count = split(list, names, /[ ,]+/) }
  /^servers:/ {
    print "servers:"
    for (i = 1; i <= count; i++)
      printf "  \047%s\047:\n    address: %s:25565\n    motd: %s\n    restricted: false\n", names[i], names[i], names[i]
    in_servers = 1
    next
  }
  in_servers && /^[ \t]/ { next }
  { in_servers = 0 }
  /^ +priorities:/ {
    indent = match($0, /p/) - 1
    print substr($0, 1, indent) "priorities:"
    print substr($0, 1, indent) "- \047" names[1] "\047"
    in_priorities = 1
    next
  }
  in_priorities && /^ *- / && match($0, /-/) > indent { next }
  { in_priorities = 0; print }
' "$file" > "$file.new" && mv "$file.new" "$file"

# Commands for the console go in here.
[ -p /tmp/console ] || mkfifo /tmp/console
exec 3<> /tmp/console
exec /usr/bin/run-bungeecord.sh <&3
