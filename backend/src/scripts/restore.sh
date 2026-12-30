# Replaces what's in every folder in /data. Unpacks everything first, so that a broken file or a
# full disk doesn't cost anyone their data.
set -e
cd /data
clean() {
  for folder in *; do rm -rf "/data/$folder/.voltadactyl-restore"; done
}
trap clean EXIT
clean
for folder in *; do
  mkdir "$folder/.voltadactyl-restore"
  tar --extract --file "/backups/$FILE" --gzip --numeric-owner --preserve-permissions \
    --directory "$folder/.voltadactyl-restore" --strip-components 1 -- "$folder"
done
for folder in *; do
  find "$folder" -mindepth 1 -maxdepth 1 ! -name .voltadactyl-restore -exec rm -rf {} +
  find "$folder/.voltadactyl-restore" -mindepth 1 -maxdepth 1 -exec mv -t "$folder" {} +
done
