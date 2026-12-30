# Looks for $TEXT in the names and contents of what's in the folder $FOLDER.
cd "$FOLDER" || exit 1
timeout 15 find . -mindepth 1 -printf '%y %P\n' | grep -iF -- "$TEXT" | TEXT="$TEXT" awk '
  BEGIN { text = tolower(ENVIRON["TEXT"]) }
  { name = $0; sub(/.*\//, "", name); if (name == $0) name = substr($0, 3) }
  index(tolower(name), text)' | head -n 100
echo "/"
# Larger files are rarely something people wrote.
timeout 20 find . -type f -size -8M -print0 | timeout 20 xargs -0 -r grep -IinHZF -m 5 -- "$TEXT" 2> /dev/null \
  | cut -c 1-1000 | head -n 200
exit 0
