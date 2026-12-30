# Zips things in the folder $FOLDER to $TO. The arguments are their names.
set -e
cd "$FOLDER"
[ ! -e "$TO" ] || { echo "Something with this name already exists."; exit 1; }
part=".voltadactyl-$$.zip"
trap 'rm -f "$part"' EXIT
timeout 3600 zip -q -r -y "$part" -- "$@" -x "$part" "./$part" 2>&1 || {
  code=$?
  # 18 means that a few files couldn't be read.
  [ "$code" = 124 ] && echo "It took more than an hour, so it was stopped."
  [ "$code" = 18 ] && echo "The service itself isn't allowed to read some of these files."
  exit 1
}
mv -n -- "$part" "$TO"
