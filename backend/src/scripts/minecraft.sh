# Lets the server accept players from a proxy, or only directly.
file=/data/spigot.yml
trust=false
[ "$ONLINE_MODE" = FALSE ] && trust=true
if [ -f "$file" ]; then
  sed -i "s/^\( *bungeecord:\).*/\1 $trust/" "$file"
elif [ "$trust" = true ]; then
  printf 'settings:\n  bungeecord: true\n' > "$file"
  chown 1000:1000 "$file"
fi
exec /image/scripts/start
